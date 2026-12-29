//! Commands come only from explicit actions in Desktop. The executable
//! plan never leaves this process and cannot be replaced by a client.
use super::{BAD, Root, STALE, connection, random_code};
use crate::{
    actions::{Action, ResultView, Supervisor},
    chat::Chat,
    git::{
        nested::{self, Nested},
        status::NONE,
    },
    jobs::KNOWS,
    json::{Value, quote},
    stream::visible,
};
use std::{collections::HashMap, time::Instant};

/// What a host says about itself that lets Git be read while nothing may be written.
pub const LOOKS: &str = "looks";
/// What a host says that finds a commit by its id. Up to 0.13.0 the id was asked for under
/// the name that the number of the request has, so no commit was ever found.
pub const COMMITS: &str = "commits";
/// What a host says that can tell what a chat has done itself. It does when a look asks for
/// `mine`.
pub const MINE: &str = "mine";
/// What a host says that finds repositories below a project that is in none itself: `nested`
/// asks for them, and other requests say with `repo` which of them they are about.
pub const NESTED: &str = "nested";
/// Git is only read for it. Nothing is carried out, so it needs no leave to write. The
/// lines are the few that the Git page sends, and what a file name may follow.
pub fn looks(action: &str, line: &str) -> bool {
    match action {
        "jump" | "file" | "show" | "since" | NESTED => true,
        "command" => {
            let whole = ["/git", "/git --all", "/git status", "/git log", "/diff"];
            whole.contains(&line) || line.starts_with("/diff ")
        }
        _ => false,
    }
}

struct Pending {
    start: Instant,
    tab: u64,
    turn: u64,
    chat: Chat,
    action: Action,
    scope: (u64, u64),
}
#[derive(Default)]
pub(super) struct Workspace {
    work: Supervisor,
    pending: HashMap<String, Pending>,
}
impl Workspace {
    pub fn uses(&self, provider: crate::model::Provider) -> bool {
        self.work.uses(provider)
    }
    pub fn revoke(&mut self) {
        self.pending.clear()
    }
    pub fn round(
        &mut self,
        v: &Value<'_>,
        dir: &std::path::Path,
        source: Option<&Chat>,
    ) -> Result<String, String> {
        super::rounds::answer(&mut self.work, v, dir, source)
    }
    pub fn request(
        &mut self,
        v: &Value<'_>,
        root: &Root,
        source: Option<&Chat>,
        own: Option<&Chat>,
    ) -> Result<String, String> {
        let tab = v["tab"].number::<u64>().ok_or(BAD)?;
        let turn = v["turn"].number::<u64>().ok_or(BAD)?;
        let connection = connection(v["provider"].text())?;
        if v["action"].text() == NESTED {
            // Only a chat that has begun has worked somewhere.
            let new = || Chat::at(connection, root.dir.clone(), None);
            let mut chat = own.or(source).cloned().map_or_else(new, Ok)?;
            chat.cwd.clone_from(&root.dir);
            let rows = self.work.nested(&chat);
            let rows: Vec<_> = rows.iter().map(Nested::write).collect();
            return Ok(format!(
                r#"{{"type":"{NESTED}","rows":[{}]}}"#,
                rows.join(",")
            ));
        }
        let dir = match v["repo"].text() {
            "" => root.dir.clone(),
            name => nested::place(&root.dir, name).ok_or(NONE)?,
        };
        let chat = Chat::at(connection, dir.clone(), None)?;
        let mut chat = super::accounts::beside(chat, source);
        chat.last_diff = source.and_then(|s| s.last_diff.clone());
        let scope = (
            v["key"].number().unwrap_or_default(),
            v["revision"].number().unwrap_or_default(),
        );
        self.pending
            .retain(|_, p| p.start.elapsed().as_secs() < 120);
        let mut result = match v["action"].text() {
            "command" => {
                let line = v["line"].text();
                if line.split_whitespace().next() == Some("/worktree") {
                    return Err(
                        "Yeni çalışma ağacını uzak terminalde /worktree ile açıp ayrıca kaydet."
                            .into(),
                    );
                }
                if line.len() > 96 * 1024 || line.contains('\0') {
                    return Err(BAD.into());
                }
                if let Some(s) = source.filter(|_| line.split(' ').nth(2) == Some(KNOWS)) {
                    chat.id.clone_from(&s.id);
                    (chat.model, chat.effort) = (s.model.clone(), s.effort.clone())
                }
                self.work.command(&chat, line)?
            }
            "jump" => self.work.jump(
                &dir,
                v["scope"].text(),
                v["file"].text(),
                v["line"].number().ok_or(BAD)?,
                v["hunk"].number().ok_or(BAD)?,
            )?,
            "show" => self.work.show(&dir, v["commit"].text())?,
            "since" => self.work.since(&dir, v["commit"].text())?,
            "file" => self.work.file(&dir, v["path"].text())?,
            "refresh" => ResultView::Tasks(self.work.refresh()),
            "review-preview" => {
                let key = v["ticket"].text();
                let p = self.pending.get(key).ok_or(STALE)?;
                if (p.tab, p.turn, p.scope, p.chat.connection)
                    != (tab, turn, scope, chat.connection)
                {
                    return Err(STALE.into());
                }
                let Action::Opinion(saved) = &p.action else {
                    return Err(STALE.into());
                };
                let mut selection = saved.clone();
                let rows = v["notes"].items();
                if rows.is_empty() || rows.len() > 1024 {
                    return Err(BAD.into());
                }
                for row in rows {
                    let i = row["line"].number::<usize>().ok_or(BAD)?;
                    let note = row["note"].text();
                    if i >= selection.lines.len()
                        || note.len() > 512
                        || selection.notes.insert(i, note.into()).is_some()
                    {
                        return Err(BAD.into());
                    }
                }
                let detail = selection.verified(&chat)?;
                ResultView::Confirm(crate::actions::Approval {
                    title: selection.target(true),
                    detail,
                    action: Action::Opinion(selection),
                })
            }
            "resolve" => {
                let key = v["proposal"].text();
                let p = self.pending.get(key).ok_or(STALE)?;
                if p.tab != tab
                    || p.turn != turn
                    || p.scope != scope
                    || p.chat.connection != chat.connection
                    || matches!(&p.action,Action::Opinion(s) if s.notes.is_empty())
                {
                    return Err(STALE.into());
                }
                let p = self.pending.remove(key).ok_or(STALE)?;
                if !v["allow"].yes() {
                    ResultView::Notice("İzin verilmedi.".into())
                } else {
                    self.work.execute(&p.chat, p.action)?
                }
            }
            _ => return Err(BAD.into()),
        };
        // Clients up to 0.9.3 do not ask for it.
        if v["state"].yes() {
            let past = v["line"].text() == "/git log";
            let past = past.then(|| v["skip"].number().unwrap_or_default());
            if past.is_some()
                && v["filters"].items().len() == 5
                && let ResultView::Git(git) = &mut result
            {
                let filters = std::array::from_fn(|i| v["filters"].items()[i].text().to_owned());
                git.view = Some(Box::new(crate::git::wire::View::filtered(
                    &dir, past, &filters,
                )?));
            } else {
                self.work.view(&dir, &mut result, past);
            }
            if let Some(chat) = own {
                self.work.mine(chat, &dir, &mut result)
            }
        } else if let ResultView::Git(git) = &mut result {
            git.view = None
        }
        Ok(match result {
            ResultView::Confirm(a) => {
                let narrow = matches!(
                    &a.action,
                    Action::Opinion(_) | Action::Question(_) | Action::Review(..)
                );
                if self.pending.len() >= 12
                    || a.detail.is_empty()
                    || a.detail.len() > if narrow { 96 * 1024 } else { 8192 }
                {
                    return Err("Onay ayrıntısı 8 KiB sınırını aşıyor veya izin sırası dolu. İşlem yapılmadı.".into());
                }
                if matches!(&a.action, Action::Agent(_, true, _)) {
                    return Err("SSH arka plan görevlerinde API kapalı.".into());
                }
                let key = random_code()?;
                self.pending.retain(|_, p| p.tab != tab);
                self.pending.insert(
                    key.clone(),
                    Pending {
                        tab,
                        turn,
                        chat,
                        start: Instant::now(),
                        scope,
                        action: a.action,
                    },
                );
                format!(
                    r#"{{"type":"confirm","title":{},"detail":{},"proposal":{}}}"#,
                    quote(&a.title.replacen("Bu bilgisayar", "Uzak bilgisayar", 1)),
                    quote(
                        &a.detail
                            .strip_prefix("Bu bilgisayar · ")
                            .map(|d| format!("Uzak bilgisayar · {d}"))
                            .unwrap_or(a.detail)
                    ),
                    quote(&key)
                )
            }
            ResultView::Tasks(tasks) => {
                let rows = tasks
                    .rows
                    .iter()
                    .map(|(n, s, r)| format!(r#"[{n},{},{r}]"#, quote(&visible(s))))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(
                    r#"{{"type":"tasks","rows":[{rows}],"active":{},"revision":{},"output":{},"selected":{}}}"#,
                    tasks.active,
                    tasks.revision,
                    quote(&visible(&tasks.output)),
                    tasks.selected.unwrap_or_default()
                )
            }
            ResultView::Git(g) => {
                if let Some(selection) = g.selection {
                    if self.pending.len() >= 12 || selection.lines.len() > 2048 {
                        return Err("İnceleme için daha küçük bir fark seç.".into());
                    }
                    let key = random_code()?;
                    let lines = selection
                        .lines
                        .iter()
                        .map(|l| {
                            format!(
                                r#"{{"path":{},"side":"{}","number":{},"body":{}}}"#,
                                quote(&l.path),
                                l.side,
                                l.number,
                                quote(&l.body)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(",");
                    let (provider, skipped) = (selection.provider.bin(), selection.skipped);
                    self.pending.retain(|_, p| p.tab != tab);
                    self.pending.insert(
                        key.clone(),
                        Pending {
                            tab,
                            turn,
                            scope,
                            chat,
                            start: Instant::now(),
                            action: Action::Opinion(selection),
                        },
                    );
                    return Ok(format!(
                        r#"{{"type":"git","selection":{{"ticket":{},"provider":{},"lines":[{lines}],"skipped":{skipped}}}}}"#,
                        quote(&key),
                        quote(provider)
                    ));
                }
                let files = g
                    .files
                    .iter()
                    .map(|f| quote(f))
                    .collect::<Vec<_>>()
                    .join(",");
                let view = g.view.as_ref().map(|view| view.write());
                format!(
                    r#"{{"type":"git","status":{},"files":[{files}],"patch":{},"report":{},"file":{},"scope":{},"count":{},"hunk":{},"target":{},"auto":{},"commit":{},"cut":{},"state":{}}}"#,
                    quote(&g.status),
                    quote(&g.patch),
                    quote(&g.report),
                    quote(&g.file),
                    quote(&g.scope),
                    g.count,
                    g.hunk,
                    g.target.unwrap_or(0),
                    g.auto,
                    quote(&g.commit),
                    g.cut,
                    view.as_deref().unwrap_or("null")
                )
            }
            ResultView::Notice(s) => format!(r#"{{"type":"notice","notice":{}}}"#, quote(&s)),
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_what_reads_git_is_a_look() {
        use super::{NESTED, looks};
        for line in [
            "/git",
            "/git --all",
            "/git log",
            "/diff",
            "/diff --all a.txt",
        ] {
            assert!(looks("command", line), "{line}")
        }
        for line in [
            "/git commit",
            "/git --all x",
            "/run make",
            "/diffx",
            " /git",
            "/review claude",
            "/undo",
            "/agent x",
        ] {
            assert!(!looks("command", line), "{line}")
        }
        assert!(looks("file", "") && looks("since", "") && looks(NESTED, ""));
        for action in ["resolve", "refresh", "review-preview", ""] {
            assert!(!looks(action, "/git"), "{action}")
        }
    }
    use super::*;
    use crate::{
        git::{fixture::Repo, wire::View},
        json,
        model::Provider,
    };

    #[test]
    fn a_review_here_looks_at_what_was_chosen_there() {
        let r = Repo::new();
        r.write("a.txt", "bir\n");
        let root = Root {
            id: "a".repeat(24),
            dir: r.dir.clone(),
        };
        let line = r#"{"action":"command","line":"/review codex --focus=tests --all","tab":1,"turn":1,"provider":"codex"}"#;
        let v = json::parse(line.as_bytes()).unwrap();
        let told = Workspace::default().request(&v, &root, None, None).unwrap();
        let told = json::parse(told.as_bytes()).unwrap();
        let detail = told["detail"].text();
        assert!(detail.contains(r#""focus":"Test kapsamı""#), "{detail}");
    }
    #[test]
    fn a_question_that_knows_the_chat_is_about_the_one_that_is_open_there() {
        let r = Repo::new();
        let root = Root {
            id: "a".repeat(24),
            dir: r.dir.clone(),
        };
        let mut work = Workspace::default();
        let line = r#"{"action":"command","line":"/agent codex --chat Neden?","tab":1,"turn":1,"provider":"codex"}"#;
        let v = json::parse(line.as_bytes()).unwrap();
        // Nothing is asked about a chat that is not there.
        assert!(work.request(&v, &root, None, None).is_err());
        let mut chat = Chat::at(connection("codex").unwrap(), root.dir.clone(), None).unwrap();
        assert!(work.request(&v, &root, Some(&chat), Some(&chat)).is_err());
        chat.id = Some("old".into());
        chat.model = Some("big".into());
        let told = work.request(&v, &root, Some(&chat), Some(&chat)).unwrap();
        let told = json::parse(told.as_bytes()).unwrap();
        let detail = told["detail"].text();
        assert!(
            detail.contains("tamamı gider") && detail.ends_with("\nNeden?"),
            "{detail}"
        );
        let kept = &work.pending[told["proposal"].text()];
        assert_eq!(kept.chat.model.as_deref(), Some("big"));
        let Action::Aside(Provider::Codex, from, _) = &kept.action else {
            panic!("{:?}", kept.action)
        };
        assert_eq!(from.id, "old");
    }
    #[test]
    fn a_review_of_a_larger_difference_is_asked_for_as_well() {
        let r = Repo::new();
        let root = Root {
            id: "a".repeat(24),
            dir: r.dir.clone(),
        };
        let mut work = Workspace::default();
        let mut ask = |line: &str| {
            let line = quote(line);
            let line = format!(
                r#"{{"action":"command","line":{line},"tab":1,"turn":1,"provider":"codex"}}"#
            );
            let v = json::parse(line.as_bytes()).unwrap();
            work.request(&v, &root, None, None)
        };
        r.write("a.txt", &"uzun bir satır\n".repeat(5000));
        for who in ["codex", "claude"] {
            let told = ask(&format!("/review {who} --all")).unwrap();
            let told = json::parse(told.as_bytes()).unwrap();
            let detail = told["detail"].text();
            // Who says yes can read all of it.
            assert_eq!(detail.matches("\n+uzun bir satır").count(), 5000);
            assert!((64 * 1024..96 * 1024).contains(&detail.len()));
        }
        r.write("a.txt", &"uzun bir satır\n".repeat(6000));
        let long = ask("/review codex --all").unwrap_err();
        assert_eq!(long, "İnceleme 90 KiB sınırını aşıyor. Bir dosya seç.");
        // An action that can do more keeps to what is read at a glance.
        let task = ask(&format!("/agent codex {}", "a".repeat(9000)));
        assert!(task.unwrap_err().starts_with("Onay ayrıntısı 8 KiB"));
    }
    #[test]
    fn a_project_without_a_repository_tells_the_ones_below_it() {
        let r = Repo::new();
        let dir = r.beside("proje");
        std::fs::create_dir_all(&dir).unwrap();
        let place = dir.join("Işık");
        r.git(&["clone", "-q", "--template=", ".", place.to_str().unwrap()]);
        std::fs::write(place.join("a.txt"), "bir\nbaşka\n").unwrap();
        r.write("a.txt", "dışarıda\n");
        let root = Root {
            id: "a".repeat(24),
            dir,
        };
        let mut work = Workspace::default();
        let mut ask = |action: &str| {
            let line = format!(r#"{{{action},"state":true,"tab":1,"turn":1,"provider":"codex"}}"#);
            let v = json::parse(line.as_bytes()).unwrap();
            work.request(&v, &root, None, None)
        };
        let look = r#""action":"command","line":"/git --all""#;
        assert_eq!(ask(look).unwrap_err(), NONE);
        let told = ask(r#""action":"nested""#).unwrap();
        let told = json::parse(told.as_bytes()).unwrap();
        assert_eq!(told["type"].text(), "nested");
        let rows = told["rows"].items().iter().map(Nested::read);
        let rows: Vec<_> = rows.map(|one| one.unwrap().path).collect();
        assert_eq!(rows, ["Işık"]);
        for action in [look, r#""action":"file","path":"a.txt""#] {
            let told = ask(&format!(r#"{action},"repo":"Işık""#)).unwrap();
            let told = json::parse(told.as_bytes()).unwrap();
            assert!(told["patch"].text().contains("+başka"), "{action}");
            assert_eq!(View::parse(&told["state"]).unwrap().status.changes.len(), 1);
        }
        // A question before a review is about it as well.
        let told = ask(r#""action":"command","line":"/review codex --all","repo":"Işık""#);
        assert!(told.unwrap().contains("+başka"));
        for name in ["../depo", "yok", "/", "Işık/../../depo"] {
            let told = ask(&format!(r#"{look},"repo":"{name}""#));
            assert_eq!(told.unwrap_err(), NONE, "{name}");
        }
    }
    #[test]
    fn the_state_of_the_repository_goes_to_those_who_ask() {
        let r = Repo::new();
        r.write("a.txt", "bir\niki\nüç\ndört\n");
        r.commit("ikinci");
        r.write("a.txt", "bir\niki\nüç\ndört\nbeş\n");
        let root = Root {
            id: "a".repeat(24),
            dir: r.dir.clone(),
        };
        let mut work = Workspace::default();
        let mut ask = |action: &str| {
            let line = format!(r#"{{{action},"tab":1,"turn":1,"provider":"codex"}}"#);
            let v = json::parse(line.as_bytes()).unwrap();
            work.request(&v, &root, None, None)
        };
        let read = |told: &str| {
            let v = json::parse(told.as_bytes()).unwrap();
            (View::parse(&v["state"]), v["patch"].text().to_owned())
        };
        // A client up to 0.9.3 gets what it always got.
        let told = ask(r#""action":"command","line":"/git --all""#).unwrap();
        assert!(read(&told).0.is_none() && told.contains(r#""files":["a.txt"]"#));

        let told = ask(r#""action":"command","line":"/git --all","state":true"#).unwrap();
        let view = read(&told).0.unwrap();
        assert_eq!(view.status.changes[0].added, Some(1));
        assert!(view.past.is_empty(), "nobody asked for the commits");
        let told = ask(r#""action":"command","line":"/git log","state":true"#).unwrap();
        let view = read(&told).0.unwrap();
        let id = &view.past[0].id;
        let told = ask(&format!(r#""action":"show","commit":"{id}","state":true"#)).unwrap();
        let (view, patch) = read(&told);
        assert!(
            patch.contains("+dört") && !patch.contains("+beş"),
            "{patch}"
        );
        assert!(view.unwrap().past.is_empty(), "the list is there already");
        assert!(told.contains(&format!(r#""commit":"{id}""#)));
        let wrong = ask(r#""action":"show","commit":"--output=x","state":true"#);
        assert_eq!(wrong.unwrap_err(), "Commit bulunamadı. Listeyi yenile.");
        let told = ask(r#""action":"command","line":"/git log","skip":1,"state":true"#).unwrap();
        assert_eq!(read(&told).0.unwrap().past.len(), 1, "the older one");

        // Only who wants to know what a chat did itself is told.
        assert!(!told.contains(r#""mine""#));
        let line = r#"{"action":"command","line":"/git --all","state":true,"mine":true,"tab":1,"turn":1,"provider":"codex"}"#;
        let v = json::parse(line.as_bytes()).unwrap();
        let new = Chat::at(connection("codex").unwrap(), root.dir.clone(), None).unwrap();
        let mine = Workspace::default().request(&v, &root, Some(&new), Some(&new));
        let mine = read(&mine.unwrap()).0.unwrap().mine;
        assert_eq!(
            mine,
            Some(Ok(Default::default())),
            "it has done nothing yet"
        );

        let told = ask(r#""action":"file","path":"a.txt","state":true"#).unwrap();
        let (view, patch) = read(&told);
        assert!(patch.contains("+beş") && view.unwrap().status.changes.len() == 1);
        // Only what is in the list has lines to show.
        for path in ["alt/b.txt", "../gizli.txt", "/etc/hosts", "--output=x"] {
            let told = ask(&format!(r#""action":"file","path":"{path}","state":true"#)).unwrap();
            assert!(
                read(&told).1.is_empty() && told.contains("farkı yok"),
                "{path}"
            );
        }

        // A branch as a whole, without what is in no commit.
        r.git(&["switch", "-q", "-c", "iş"]);
        r.write("b.txt", "altı\n");
        r.git(&["add", "b.txt"]);
        r.git(&["commit", "-qm", "üçüncü"]);
        let told = ask(r#""action":"command","line":"/git log","state":true"#).unwrap();
        let whole = read(&told).0.unwrap().whole.unwrap();
        assert_eq!(whole.commits, 1);
        let base = &whole.base;
        let told = ask(&format!(
            r#""action":"since","commit":"{base}","state":true"#
        ))
        .unwrap();
        let patch = read(&told).1;
        assert!(
            patch.contains("+altı") && !patch.contains("+beş"),
            "{patch}"
        );
        assert!(ask(r#""action":"since","commit":"main..HEAD""#).is_err());
    }
}
