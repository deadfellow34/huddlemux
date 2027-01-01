//! The chats of all open folders at one look, so that a client can list them without
//! choosing one project after the other. The one who asks may have a key that is good for
//! this bridge only: a folder that is not open is not named, and no chat in it.
use super::{BAD, Root, live, search::Row};
use crate::{
    archive::working::Crew,
    chat::Chat,
    connection::Connection,
    index::{Filter, Index, Lively, Report, Session},
    json::{Value, quote},
    marks::{self, Change, Marks},
    remote::sessions::label,
    stands::{Board, Mood, Stand},
    storage, time,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// The name of the request, and what a host says about itself that knows it.
pub const FEATURE: &str = "chats";
/// So many of the newest go into one answer.
const ALL: usize = 500;
/// The list of a project has no more either, and a chat is opened from there.
const EACH: usize = 200;

/// Every chat, whatever its folder.
pub(in crate::remote) fn report(index: &Index) -> Report<'_> {
    let all = Filter {
        all: true,
        ..Default::default()
    };
    index.snapshot(&all, 0, time::now())
}
/// The chats that can be shown over SSH, the newest first, each with its folder.
pub(in crate::remote) fn shown<'a>(
    report: &'a Report<'a>,
) -> impl Iterator<Item = (PathBuf, Chat, &'a Session<'a>)> {
    let mut known: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
    report.sessions.iter().filter_map(move |s| {
        let chat = Chat::snapshot(s).ok()?;
        let lost = |file: &Path| !storage::there(file) || file.is_symlink();
        if chat.connection.api() || chat.source.as_deref().is_some_and(lost) {
            return None;
        }
        // Many chats share a folder, and the disk is asked once.
        let dir = known.entry(chat.cwd.clone());
        let dir = dir.or_insert_with(|| chat.cwd.canonicalize().ok().filter(|d| d.is_dir()));
        Some((dir.clone()?, chat, s))
    })
}

/// Kept as long as the connection, so the next look reads only what has changed.
#[derive(Default)]
pub(super) struct Look(Option<Index>);
impl Look {
    fn index(&mut self) -> Result<&mut Index, String> {
        if self.0.is_none() {
            self.0 = Some(Index::new()?)
        }
        Ok(self.0.as_mut().expect("just made"))
    }
    /// Every chat of the open folders, however old, the last used one first.
    pub fn rows(&mut self, roots: Vec<Root>) -> Result<Vec<Row>, String> {
        let index = self.index()?;
        index.scan_with_activity(false);
        let roots: Vec<_> = roots.into_iter().filter(Root::valid).collect();
        Ok(rows(index, &roots))
    }
    pub fn list(&mut self, roots: Vec<Root>) -> Result<String, String> {
        let index = self.index()?;
        let lively = index.scan_with_activity(false);
        let roots: Vec<_> = roots.into_iter().filter(Root::valid).collect();
        Ok(encode(
            index,
            &roots,
            &live::everywhere(),
            &lively,
            &Board::open().map(|board| board.all()).unwrap_or_default(),
            &Marks::read(),
        ))
    }
}
fn rows(index: &Index, roots: &[Root]) -> Vec<Row> {
    let report = report(index);
    let row = |(dir, chat, s): (PathBuf, Chat, &Session<'_>)| {
        Some(Row {
            project: roots.iter().find(|r| r.dir == dir)?.id.clone(),
            dir: dir.to_string_lossy().into_owned(),
            title: label(&report, s, &chat),
            last: s.last,
            chat,
        })
    };
    shown(&report).filter_map(row).collect()
}
/// Lifts a chat to the top of the lists, or puts it away. Nothing else changes, so this needs
/// no leave to write.
pub(super) fn mark(v: &Value<'_>) -> Result<String, String> {
    let bin = v["provider"].text();
    let mut all = Connection::ALL.iter().filter(|c| !c.api());
    let connection = *all.find(|c| c.provider().bin() == bin).ok_or(BAD)?;
    let session = v["session"].text();
    if v["pin"].exists() {
        marks::set(connection, session, Change::Pin(v["pin"].yes()))?
    }
    if v["away"].exists() {
        let at = if v["away"].yes() { time::now() } else { 0 };
        marks::set(connection, session, Change::Away(at))?
    }
    if v["tint"].exists() || v["folder"].exists() {
        let tint = v["tint"].number::<u8>().unwrap_or(0).min(6);
        let folder = v["folder"].text().to_owned();
        marks::set(connection, session, Change::Label { tint, folder })?
    }
    Ok("{}".into())
}
/// What goes on in a chat, from its log, from its terminal and from the program that works on
/// it: each of them knows a part.
#[derive(Default)]
struct Now {
    runs: bool,
    answered: Option<i64>,
    waits: Option<Mood>,
    failed: Option<i64>,
    agents: usize,
    /// Commands that were left running and come to an end.
    jobs: usize,
    since: Option<i64>,
}
impl Now {
    fn of(
        chat: &Chat,
        last: i64,
        log: Option<&Lively>,
        terminal: Option<&live::Terminal>,
        stands: &[Stand],
    ) -> Self {
        let (end, mut crew) = log.map(|l| (l.end, l.crew)).unwrap_or_default();
        let bin = chat.connection.provider().bin();
        let own = |s: &&Stand| s.bin == bin && Some(&s.session) == chat.id.as_ref();
        let stand = stands.iter().find(own);
        // Whoever worked on it has let go of it, and nothing was written since. What the logs
        // look like does not count: they stop in the middle.
        // A log that was silent for long is not among the lively ones.
        let last = log.map_or(last, |l| l.last.max(last));
        let later = |s: &Stand| last > s.since + SLACK;
        let over = stand.filter(|s| s.over() && !later(s));
        let asks = stand.filter(|s| s.mood.waits() && !(s.over() && later(s)));
        if over.is_some() {
            crew = Crew::default()
        }
        let failed = over.filter(|s| s.mood == Mood::Failed);
        let agents = [
            crew.agents,
            stand.map_or(0, |s| s.agents),
            terminal.map_or(0, |t| t.agents),
        ];
        let agents = agents.into_iter().max().unwrap_or(0);
        let begun = stand.filter(|s| s.mood == Mood::Runs).map(|s| s.since);
        // After the last answer there may be only sub-agents, and they began before it.
        let writes = begun.is_some_and(|at| end.answered.is_none_or(|done| done < at));
        let runs = over.is_none() && (end.runs || writes);
        Self {
            runs,
            answered: end.answered,
            waits: asks.map(|s| s.mood),
            failed: failed.map(|s| s.since),
            agents,
            jobs: stand.map_or(0, |s| s.jobs),
            since: crew.since.or(begun).filter(|_| runs || agents > 0),
        }
    }
    /// Only what there is to say. An older window reads over it.
    fn more(&self) -> String {
        let mut text = String::new();
        if let Some(mood) = self.waits {
            text += &format!(r#","waits":"{}""#, mood.name())
        }
        for (name, at) in [("failed", self.failed), ("since", self.since)] {
            if let Some(at) = at {
                text += &format!(r#","{name}":{at}"#)
            }
        }
        for (name, n) in [("agents", self.agents), ("jobs", self.jobs)] {
            if n > 0 {
                text += &format!(r#","{name}":{n}"#)
            }
        }
        text
    }
}
/// A failure is written down a moment before its log is closed.
const SLACK: i64 = 5;
/// `lively` tells how the logs end that were written to lately: a chat is known to run,
/// or to have a new answer, before anybody opens it.
fn encode(
    index: &Index,
    roots: &[Root],
    terminals: &[(PathBuf, live::Terminal)],
    lively: &[Lively],
    stands: &[Stand],
    marks: &Marks,
) -> String {
    let report = report(index);
    let mut counts = vec![0; roots.len()];
    let mut rows = Vec::new();
    let mut more = false;
    for (dir, chat, s) in shown(&report) {
        let Some(i) = roots.iter().position(|r| r.dir == dir) else {
            continue;
        };
        let mark = marks.at(chat.connection, chat.id.as_deref(), s.last);
        // A pinned one is told however old it is, within reason.
        let full = rows.len() >= ALL || counts[i] >= EACH;
        if full && (!mark.pin || rows.len() >= 2 * ALL) {
            more = true;
            continue;
        }
        counts[i] += 1;
        let terminal = terminals
            .iter()
            .find(|(at, t)| *at == dir && t.matches(&chat))
            .map(|(_, t)| t);
        let log = lively
            .iter()
            .find(|l| Some(&l.path) == chat.source.as_ref());
        let now = Now::of(&chat, s.last, log, terminal, stands);
        let answered = now.answered.map_or("null".into(), |at| at.to_string());
        let tint_part = if mark.tint > 0 {
            format!(r#","tint":{}"#, mark.tint)
        } else {
            String::new()
        };
        let folder_part = if !mark.folder.is_empty() {
            format!(r#","folder":{}"#, quote(&mark.folder))
        } else {
            String::new()
        };
        rows.push(format!(
            r#"{{"project":{},"title":{},"provider":{},"session":{},"model":{},"last":{},"terminal":{},"runs":{},"answered":{answered}{}{}{}{}{}}}"#,
            quote(&roots[i].id),
            quote(&label(&report, s, &chat)),
            quote(chat.connection.provider().bin()),
            quote(chat.id.as_deref().unwrap_or_default()),
            quote(chat.model.as_deref().unwrap_or_default()),
            s.last,
            terminal.is_some(),
            now.runs,
            now.more(),
            if mark.pin { r#","pin":true"# } else { "" },
            if mark.away > 0 { r#","away":true"# } else { "" },
            tint_part,
            folder_part
        ))
    }
    let roots: Vec<_> = roots.iter().map(Root::encode).collect();
    format!(
        r#"{{"projects":[{}],"rows":[{}],"more":{more}}}"#,
        roots.join(","),
        rows.join(",")
    )
}

#[cfg(test)]
pub(in crate::remote) mod tests {
    use super::*;
    use crate::{
        archive::follow::End,
        connection::Source,
        json,
        model::{Log, Provider},
        remote::{Reply, sessions::Board},
    };
    use std::{fs, process};

    /// Folders with a log in each, that are gone afterwards.
    pub(in crate::remote) struct Place(pub PathBuf);
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Place {
        pub fn new(name: &str, dirs: &[&str]) -> Self {
            let dir = std::env::temp_dir().join(format!("ortak-{name}-{}", process::id()));
            let _ = fs::remove_dir_all(&dir);
            for name in dirs {
                fs::create_dir_all(dir.join(name)).unwrap();
                fs::write(dir.join(name).join("log.jsonl"), "{}").unwrap()
            }
            Self(dir.canonicalize().unwrap())
        }
        pub fn log(&self, dir: &str, id: &str, last: i64) -> Log {
            Log {
                source: Source::File(self.0.join(dir).join("log.jsonl")),
                id: id.into(),
                title: format!("Sohbet {id}"),
                cwd: self.0.join(dir),
                last,
                ..Log::empty(Provider::Claude)
            }
        }
        pub fn root(&self, dir: &str, id: char) -> Root {
            Root {
                id: id.to_string().repeat(24),
                dir: self.0.join(dir),
            }
        }
    }

    #[test]
    fn the_chats_of_the_open_folders_come_together_and_no_other_is_named() {
        let p = Place::new("chats", &["bir", "iki", "gizli"]);
        let index = Index::of(vec![
            p.log("bir", "a1", 10),
            p.log("gizli", "g1", 40),
            p.log("iki", "b1", 30),
            p.log("bir", "a2", 20),
        ]);
        let tag = live::Terminal {
            tag: String::new(),
            session: "a2".into(),
            bin: "claude".into(),
            title: String::new(),
            agents: 0,
        };
        let roots = [p.root("bir", 'a'), p.root("iki", 'b')];
        let text = encode(
            &index,
            &roots,
            &[(p.0.join("bir"), tag)],
            &[],
            &[],
            &Marks::default(),
        );
        assert!(!text.contains("gizli") && !text.contains("g1"), "{text}");
        let v = json::parse(text.as_bytes()).unwrap();
        let row = |v: &json::Value<'_>| {
            let words = ["session", "project", "title"].map(|k| v[k].text().to_owned());
            (words, v["last"].number::<i64>(), v["terminal"].yes())
        };
        let rows: Vec<_> = v["rows"].items().iter().map(row).collect();
        let [a, b] = roots.each_ref().map(|r| r.id.clone());
        assert_eq!(
            rows,
            [
                (["b1".into(), b, "Sohbet b1".into()], Some(30), false),
                (["a2".into(), a.clone(), "Sohbet a2".into()], Some(20), true),
                (["a1".into(), a, "Sohbet a1".into()], Some(10), false),
            ]
        );
        assert_eq!(v["projects"].items().len(), 2);
        // A search in the messages looks at the same ones.
        let found = super::rows(&index, &roots);
        let found: Vec<_> = found.iter().map(|r| r.chat.id.clone().unwrap()).collect();
        assert_eq!(found, ["b1", "a2", "a1"]);
        // Nobody has opened them yet, and still it is known what goes on in them.
        let ends = [("iki", true, None), ("bir", false, Some(20))];
        let ends = ends.map(|(dir, runs, answered)| Lively {
            path: p.0.join(dir).join("log.jsonl"),
            last: 30,
            end: End { runs, answered },
            crew: Default::default(),
        });
        let text = encode(&index, &roots, &[], &ends, &[], &Marks::default());
        let v = json::parse(text.as_bytes()).unwrap();
        let tells = |r: &json::Value<'_>| (r["runs"].yes(), r["answered"].number::<i64>());
        let tells: Vec<_> = v["rows"].items().iter().map(tells).collect();
        assert_eq!(tells[..2], [(true, None), (false, Some(20))]);
        assert!(!v["more"].yes());
        assert_eq!(
            encode(&index, &[], &[], &[], &[], &Marks::default())
                .matches("Sohbet")
                .count(),
            0
        );
    }
    #[test]
    fn a_chat_says_what_it_waits_for_and_who_still_works() {
        let mut chat = Chat::new(Provider::Claude, None).unwrap();
        chat.id = Some("a1".into());
        let log = |last, runs, answered, agents| Lively {
            path: PathBuf::new(),
            last,
            end: End { runs, answered },
            crew: Crew {
                agents,
                since: (agents > 0).then_some(40),
                heard: last,
            },
        };
        let stand = |mood, agents, since| Stand {
            bin: "claude".into(),
            session: "a1".into(),
            mood,
            agents,
            since,
            ..Default::default()
        };
        // As the index knows it, also when the log is not lively any more.
        let last = std::cell::Cell::new(0);
        let more = |log: Option<Lively>, stands: &[Stand]| {
            let now = Now::of(&chat, last.get(), log.as_ref(), None, stands);
            (now.runs, now.more())
        };
        assert_eq!(more(None, &[]), (false, String::new()));
        // The answer is there, and ten sub-agents go on.
        let both = (false, r#","since":40,"agents":10"#.to_owned());
        assert_eq!(more(Some(log(90, false, Some(80), 10)), &[]), both);
        let own = stand(Mood::Runs, 10, 40);
        assert_eq!(more(Some(log(90, false, Some(80), 0)), &[own]), both);
        // A new answer is written, and its log says nothing of it yet.
        let own = stand(Mood::Runs, 0, 100);
        assert!(more(Some(log(90, false, Some(80), 0)), &[own]).0);
        let own = stand(Mood::Permission, 0, 100);
        let waits = r#","waits":"permission""#.to_owned();
        assert_eq!(more(Some(log(100, true, None, 0)), &[own]), (true, waits));
        // It broke off in the middle. That is over as soon as somebody goes on with it.
        let own = [stand(Mood::Failed, 0, 100)];
        let failed = (false, r#","failed":100"#.to_owned());
        assert_eq!(more(Some(log(99, true, None, 0)), &own), failed);
        assert!(more(Some(log(200, true, None, 0)), &own).0);
        // It was stopped together with its sub-agents, which left no word of that.
        let own = [stand(Mood::Idle, 0, 100)];
        let silent = more(Some(log(99, true, None, 4)), &own);
        assert_eq!(silent, (false, String::new()));
        // Half an hour after somebody went on with it the old failure stays forgotten, and
        // so does a plan.
        let mut plan = stand(Mood::Plan, 0, 100);
        plan.rests = true;
        let own = [stand(Mood::Failed, 0, 100)];
        assert!(more(None, &own).1.contains("failed"));
        assert!(more(None, &[plan.clone()]).1.contains(r#""waits":"plan""#));
        last.set(200);
        assert_eq!(more(None, &own), (false, String::new()));
        assert_eq!(more(None, &[plan]), (false, String::new()));
        // The answer is there, and two commands go on. Nothing is written meanwhile.
        let mut left = stand(Mood::Idle, 0, 100);
        (left.tasks, left.jobs) = (3, 2);
        let jobs = (false, r#","jobs":2"#.to_owned());
        assert_eq!(more(Some(log(90, false, Some(80), 0)), &[left]), jobs);
        // What stands for another chat says nothing here.
        let other = Stand {
            session: "b1".into(),
            ..stand(Mood::Failed, 0, 100)
        };
        assert_eq!(more(None, &[other]), (false, String::new()));
    }
    #[test]
    fn one_answer_holds_the_newest_and_says_that_there_are_more() {
        let p = Place::new("many", &["bir", "iki", "üç", "dört"]);
        let dirs = ["bir", "iki", "üç", "dört"];
        let logs = (0..1000).map(|i| p.log(dirs[i % 4], &format!("s{i}"), i as i64));
        let index = Index::of(logs.collect());
        let count = |roots: &[Root]| {
            let text = encode(&index, roots, &[], &[], &[], &Marks::default());
            assert!(text.len() < super::super::MAX_FRAME / 4);
            let v = json::parse(text.as_bytes()).unwrap();
            let rows = v["rows"].items();
            let last = rows.last().map(|r| r["last"].number::<i64>());
            (rows.len(), last, v["more"].yes())
        };
        assert_eq!(count(&[p.root("bir", 'a')]), (200, Some(Some(200)), true));
        let all = [('a', "bir"), ('b', "iki"), ('c', "üç"), ('d', "dört")];
        let all = all.map(|(id, dir)| p.root(dir, id));
        assert_eq!(count(&all), (500, Some(Some(500)), true));
    }
    /// A chat is opened from the list of its project, so that one has to know it.
    #[test]
    fn the_list_of_a_project_has_every_chat_that_is_named() {
        let p = Place::new("same", &["bir"]);
        let log = |i: i64| p.log("bir", &format!("s{i}"), i);
        let key = |i: i64| Log {
            connection: Connection::Anthropic,
            ..log(i)
        };
        // Those over a key are the newest. They are not shown over SSH.
        let logs = (0..230).map(|i| if i < 210 { log(i) } else { key(i) });
        let index = Index::of(logs.collect());
        let text = encode(
            &index,
            &[p.root("bir", 'a')],
            &[],
            &[],
            &[],
            &Marks::default(),
        );
        let v = json::parse(text.as_bytes()).unwrap();
        let named = v["rows"].items().iter().map(|r| r["title"].text());
        let named: Vec<_> = named.map(str::to_owned).collect();
        let list = |board: Board| {
            let mut reply = Reply::default();
            board.fill(&index, "", &mut reply).unwrap();
            let titles = reply.sessions.into_iter().map(|s| s.title);
            titles.collect::<Vec<_>>()
        };
        let board = || Board::new(p.0.join("bir"), false, false, None).unwrap();
        assert_eq!(named.len(), 200);
        assert_eq!(list(board().keyless()), named);
        // Whoever shares the computer in the browser still sees them.
        assert_eq!(list(board())[0], "Sohbet s229");
    }
    #[test]
    fn a_window_marks_a_chat_and_the_list_tells_it() {
        let _home = marks::tests::Home::here("bridge");
        let p = Place::new("marks", &["bir"]);
        let index = Index::of(vec![p.log("bir", "a1", 10), p.log("bir", "a2", 20)]);
        let tell = |text: &str| {
            let text = text.replace('\'', "\"");
            mark(&json::parse(text.as_bytes()).unwrap())
        };
        tell("{'provider':'claude','session':'a1','pin':true}").unwrap();
        tell("{'provider':'claude','session':'a2','away':true}").unwrap();
        assert!(tell("{'provider':'yok','session':'a1','pin':true}").is_err());
        assert!(tell("{'provider':'claude','session':'','pin':true}").is_err());
        let text = encode(&index, &[p.root("bir", 'a')], &[], &[], &[], &Marks::read());
        let v = json::parse(text.as_bytes()).unwrap();
        let rows = v["rows"].items().iter();
        let rows: Vec<_> = rows
            .map(|r| (r["session"].text(), r["pin"].yes(), r["away"].yes()))
            .collect();
        assert_eq!(rows, [("a2", false, true), ("a1", true, false)]);
        tell("{'provider':'claude','session':'a2','away':false}").unwrap();
        let text = encode(&index, &[p.root("bir", 'a')], &[], &[], &[], &Marks::read());
        assert!(!text.contains("away"))
    }
}
