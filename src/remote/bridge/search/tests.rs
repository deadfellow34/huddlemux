use super::*;
use crate::{connection::Connection, json};
use std::{fs, path::Path};

/// A folder with these chats in it, the last used one first.
struct Place(std::path::PathBuf);
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Place {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ortak-search-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }
    fn row(&self, n: usize, lines: &[(bool, &str)]) -> Row {
        let path = self.0.join(format!("s{n}.jsonl"));
        let line = |(user, text): &(bool, &str)| {
            let who = if *user { "user" } else { "assistant" };
            format!(
                r#"{{"type":"{who}","timestamp":"2026-01-02T03:04:05Z","message":{{"role":"{who}","content":[{{"type":"text","text":{}}}]}}}}"#,
                quote(text)
            )
        };
        let text: Vec<_> = lines.iter().map(line).collect();
        fs::write(&path, text.join("\n") + "\n").unwrap();
        row(&self.0, n, path)
    }
}
fn row(dir: &Path, n: usize, path: std::path::PathBuf) -> Row {
    let mut chat = Chat::at(Connection::Claude, dir.to_owned(), None).unwrap();
    chat.id = Some(format!("s{n}"));
    chat.source = Some(path);
    Row {
        chat,
        project: "p".repeat(24),
        dir: dir.to_string_lossy().into_owned(),
        title: format!("Sohbet {n}"),
        last: 1000 - n as i64,
    }
}
fn ask(search: &mut Search, text: &str) -> Result<String, String> {
    let text = text.replace('\'', "\"");
    let v = json::parse(text.as_bytes()).unwrap();
    let root = Root {
        id: "p".repeat(24),
        dir: std::env::temp_dir().canonicalize().unwrap(),
    };
    // Whoever begins one here has no chats.
    let begins = !v["hunt"].exists();
    let roots = || Ok(if begins { vec![] } else { vec![root] });
    search.answer(&v, &mut Look::default(), roots)
}
/// Everything that is told until the end: the chats, the messages, and what was left out.
fn all(search: &mut Search, begun: &str) -> (Vec<(usize, bool, String)>, usize, usize) {
    let v = json::parse(begun.as_bytes()).unwrap();
    let question = format!("{{'hunt':'{}'}}", v["hunt"].text());
    let mut hits = Vec::new();
    loop {
        let text = ask(search, &question).unwrap();
        let v = json::parse(text.as_bytes()).unwrap();
        hits.extend(v["hits"].items().iter().map(|h| {
            let n = h["n"].number::<usize>().unwrap();
            assert_eq!(h["session"].text(), format!("s{n}"));
            assert_eq!(h["title"].text(), format!("Sohbet {n}"));
            (n, h["user"].yes(), h["text"].text().to_owned())
        }));
        if !v["more"].yes() {
            hits.sort();
            let count = |key: &str| v[key].number::<usize>().unwrap();
            return (hits, count("done"), count("failed"));
        }
        thread::sleep(Duration::from_millis(5))
    }
}

#[test]
fn the_last_message_of_each_chat_with_the_words_is_told() {
    let p = Place::new("last");
    let rows = vec![
        p.row(
            0,
            &[
                (true, "Liman nerede?"),
                (false, "Eski **LİMAN** güneyde."),
                (true, "Sağ ol"),
            ],
        ),
        p.row(1, &[(true, "Başka bir şey")]),
        p.row(2, &[(false, "x"), (true, "Merhaba,\nlimanı çiz")]),
        row(&p.0, 3, p.0.join("yok.jsonl")),
    ];
    let mut search = Search::default();
    let begun = search.begin(Words::new("liman"), rows, LIMITS).unwrap();
    assert!(begun.contains(r#""total":4"#));
    let (hits, done, failed) = all(&mut search, &begun);
    let hit = |n, user, text: &str| (n, user, text.to_owned());
    assert_eq!(
        hits,
        [
            hit(0, false, "Eski LİMAN güneyde."),
            hit(2, true, "Merhaba,\nlimanı çiz")
        ]
    );
    assert_eq!((done, failed), (4, 1));
}
#[test]
fn a_long_message_is_cut_around_the_words() {
    let text = format!("{}liman{}", "ş".repeat(5000), "ö".repeat(5000));
    let m = Message {
        text,
        ..Default::default()
    };
    let (_, text) = excerpt(&m, &Words::new("LIMAN")).unwrap();
    let expected = format!("{}liman{}", "ş".repeat(BEFORE), "ö".repeat(AFTER));
    assert_eq!(text, expected);
    let m = |user, text: &str| Message {
        user,
        text: text.into(),
        ..Default::default()
    };
    assert_eq!(
        excerpt(&m(false, "`a_b` ve **c** d"), &Words::new("c d"))
            .unwrap()
            .1,
        "a_b ve c d"
    );
    assert_eq!(
        excerpt(&m(false, "a **b"), &Words::new("**b")).unwrap().1,
        "a **b"
    );
}
#[test]
fn nonsense_and_foreign_searches_are_refused() {
    let mut search = Search::default();
    for text in [
        "{}".to_owned(),
        "{'query':'a'}".into(),
        "{'query':'  a  '}".into(),
        "{'query':'a\\nb'}".into(),
        "{'query':7}".into(),
        format!("{{'query':'{}'}}", "a".repeat(81)),
        "{'hunt':'x'}".into(),
        "{'hunt':''}".into(),
    ] {
        assert!(ask(&mut search, &text).is_err(), "{text}")
    }
    let begun = ask(&mut search, "{'query':'liman'}").unwrap();
    assert_eq!(all(&mut search, &begun), (vec![], 0, 0));
}
#[test]
fn a_search_ends_when_it_is_stopped_or_another_begins_or_nobody_asks() {
    let p = Place::new("ends");
    let rows = |n: usize| {
        (0..n)
            .map(|i| p.row(i, &[(true, "liman")]))
            .collect::<Vec<_>>()
    };
    let mut search = Search::default();
    let begun = search.begin(Words::new("liman"), rows(3), LIMITS).unwrap();
    let key = json::parse(begun.as_bytes()).unwrap()["hunt"]
        .text()
        .to_owned();
    let first = search.0.as_ref().unwrap().job.clone();
    search.begin(Words::new("yok"), rows(1), LIMITS).unwrap();
    assert!(!first.wanted());
    assert!(ask(&mut search, &format!("{{'hunt':'{key}'}}")).is_err());
    let second = search.0.as_ref().unwrap().job.clone();
    let key = search.0.as_ref().unwrap().key.clone();
    ask(&mut search, &format!("{{'hunt':'{key}','stop':true}}")).unwrap();
    assert!(!second.wanted() && search.0.is_none());
    // Without a question for a while nothing is read any more.
    let idle = Limits {
        idle: Duration::ZERO,
        ..LIMITS
    };
    let begun = search.begin(Words::new("liman"), rows(3), idle).unwrap();
    assert_eq!(all(&mut search, &begun).0, []);
}
#[test]
fn a_folder_that_is_closed_for_ssh_ends_the_search() {
    let p = Place::new("shut");
    let mut search = Search::default();
    let rows = vec![p.row(0, &[(true, "liman")])];
    search.begin(Words::new("liman"), rows, LIMITS).unwrap();
    let run = search.0.as_ref().unwrap();
    let (job, question) = (run.job.clone(), format!(r#"{{"hunt":"{}"}}"#, run.key));
    let v = json::parse(question.as_bytes()).unwrap();
    let told = search.answer(&v, &mut Look::default(), || Ok(Vec::new()));
    assert_eq!(told, Err(DENIED.into()));
    assert!(!job.wanted() && search.0.is_none());
}
#[test]
fn a_chat_that_takes_too_long_is_counted_and_the_rest_goes_on() {
    let p = Place::new("late");
    let rows = vec![p.row(0, &[(true, "liman")]), p.row(1, &[(true, "liman")])];
    let limits = Limits {
        chat: Duration::ZERO,
        ..LIMITS
    };
    let mut search = Search::default();
    let begun = search.begin(Words::new("liman"), rows, limits).unwrap();
    assert_eq!(all(&mut search, &begun), (vec![], 2, 2));
}
#[test]
fn no_more_than_a_limit_of_chats_is_told() {
    let p = Place::new("many");
    let one = p.row(0, &[(true, "liman")]).chat.source.unwrap();
    let rows = (0..MOST + 200).map(|n| row(&p.0, n, one.clone())).collect();
    let mut search = Search::default();
    let begun = search.begin(Words::new("liman"), rows, LIMITS).unwrap();
    let found = all(&mut search, &begun).0.len();
    assert!((MOST..MOST + WORKERS).contains(&found), "{found}");
}
