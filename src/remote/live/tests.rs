use super::*;
use crate::stream::{CommandInfo, Event, Tool};

#[test]
fn a_watched_terminal_shares_only_the_outline_of_a_step() {
    let chat = Chat::new(crate::model::Provider::Codex, None).unwrap();
    let mut now = Current::default();
    now.metrics
        .refresh(&crate::hud::Hud::new(&chat, &Default::default()));
    now.event(&Event::Tool(Tool {
        id: "a".into(),
        kind: "commandExecution".into(),
        detail: "cargo test".into(),
        status: "Reddedildi".into(),
        patch: "YAMA".into(),
        input: "GİRDİ".into(),
        output: "ÇIKTI".into(),
        reason: "NEDEN".into(),
        ..Default::default()
    }));
    now.event(&Event::Commands(vec![CommandInfo {
        name: "KOMUT".into(),
        ..Default::default()
    }]));
    let text = now.encode();
    assert!(text.contains("cargo test") && text.contains("Reddedildi"));
    for local in ["YAMA", "GİRDİ", "ÇIKTI", "NEDEN", "KOMUT"] {
        assert!(!text.contains(local), "{local}: {text}");
    }
}

#[cfg(unix)]
#[test]
fn a_new_chat_and_a_helper_after_the_answer_work_in_their_folder() {
    let dir = Folder::new();
    let place = dir.0.canonicalize().unwrap();
    let mut chat = Chat::new(crate::model::Provider::Codex, None).unwrap();
    chat.cwd = place.clone();
    let terminal = Monitor::at(&dir.0).unwrap();
    let works = || at_work(&dir.0, &place.join("a"));
    assert!(!works());
    // Nobody knows yet how its assistant names the chat.
    terminal.begin(&chat, "dene");
    assert!(works());
    assert!(!at_work(&dir.0, &std::env::temp_dir().join("other")));
    chat.id = Some("s".into());
    terminal.finish(&chat, true);
    assert!(!works());
    let helper = |status: &str| {
        let row = format!(r#"{{"number":1,"ms":1,"status":"{status}"}}"#);
        crate::agents::Agent::decode(&json::parse(row.as_bytes()).unwrap()).unwrap()
    };
    terminal.agents(&[helper("Çalışıyor")]);
    assert!(works());
    terminal.agents(&[helper(crate::agents::Status::Complete.label())]);
    assert!(!works());
}

/// A folder for the channels of one test, with a short name: a socket has no room for a
/// long one.
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let name = format!("ol-{}", &crate::remote::random_code().unwrap()[..8]);
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn tag(&self) -> String {
        let all = open(&self.0);
        assert_eq!(all.len(), 1, "one terminal, however many channels");
        all[0].1.tag.clone()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[cfg(unix)]
#[test]
fn a_migrated_long_home_uses_only_its_own_shorter_redirect() {
    let dir = Folder::new();
    let home = dir.0.join("a".repeat(90));
    let base = home.join(".huddlemux");
    let alias = home.join(".ortak");
    fs::create_dir_all(&base).unwrap();
    assert_eq!(socket_dir(&base), base.join("live"));
    std::os::unix::fs::symlink("unrelated", &alias).unwrap();
    assert_eq!(socket_dir(&base), base.join("live"));
    fs::remove_file(&alias).unwrap();
    std::os::unix::fs::symlink(".huddlemux", &alias).unwrap();
    assert_eq!(socket_dir(&base), alias.join("live"));
}
fn chat() -> Chat {
    let mut chat = Chat::new(crate::model::Provider::Codex, None).unwrap();
    chat.cwd = std::env::temp_dir();
    chat.id = Some("oturum".into());
    chat
}
fn tool(id: &str, output: &str) -> Event {
    Event::Tool(Tool {
        id: id.into(),
        kind: "Bash".into(),
        input: format!("make {id} --token=abc"),
        output: output.into(),
        ..Default::default()
    })
}
/// What a window knows, and what it is told next.
#[derive(Default)]
struct Window {
    turn: u64,
    offset: usize,
    seen: u64,
    over: bool,
}
/// Text, steps with their output, and how the turn stands.
type News = (String, Vec<String>, u64, bool);
impl Window {
    fn asks(&self, dir: &Path, tag: &str, steps: Option<Steps>) -> String {
        let ask = format!(
            r#"{{"terminal":"{tag}","turn":{},"offset":{},"over":{}}}"#,
            self.turn, self.offset, self.over
        );
        let v = json::parse(ask.as_bytes()).unwrap();
        look(dir, &chat(), &v, steps.map(|steps| (self.seen, steps))).unwrap()
    }
    fn hears(&mut self, dir: &Path, tag: &str) -> News {
        let mut answer = String::new();
        // On a busy computer the terminal may need longer than a question waits.
        for _ in 0..50 {
            answer = self.asks(dir, tag, Some(Steps::Full));
            if answer.contains("\"now\"") {
                break;
            }
        }
        let v = json::parse(answer.as_bytes()).unwrap();
        let step = |e: &Value<'_>| {
            let (input, output) = (e["step"]["input"].text(), e["step"]["output"].text());
            format!("{input}|{output}")
        };
        self.turn = v["turn"].number().unwrap();
        self.offset = v["offset"].number().unwrap();
        self.seen = v["told"].number().unwrap();
        self.over = v["done"].yes() && !v["left"].yes();
        let steps = v["entries"].items().iter().map(step).collect();
        (v["delta"].text().into(), steps, self.turn, v["done"].yes())
    }
}

#[test]
fn a_window_that_asks_sees_what_a_terminal_does() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    let (chat, plan) = (chat(), "Bekliyor · PASSWORD=$X ile bağlan");
    m.begin(&chat, "Derle");
    m.push("Bakıyorum.");
    m.event(&Event::Remark("Uzun not = bu.".into()));
    m.event(&Event::Plan(vec![plan.into()]));
    m.event(&tool("a", ""));
    let tag = dir.tag();
    let mut w = Window::default();
    // Without a question all is as it was, and so is the snapshot.
    let plain = w.asks(&dir.0, &tag, None);
    let snapshot = String::from_utf8(channel::read(&dir.0, &tag).unwrap()).unwrap();
    for text in [&plain, &snapshot] {
        assert!(text.contains("Bakıyorum.") && text.contains("Derle"));
        for word in ["abc", "PASSWORD", "Uzun not", "entries", "told", "\"at\":1"] {
            assert!(!text.contains(word), "{word}: {text}")
        }
    }
    let whole = w.asks(&dir.0, &tag, Some(Steps::Full));
    for word in [
        "make a --token=abc",
        "Uzun not = bu.",
        plan,
        r#""after":11"#,
    ] {
        assert!(whole.contains(word), "{word}: {whole}")
    }
    assert!(
        !w.asks(&dir.0, &tag, Some(Steps::Names))
            .contains("make a --token")
    );
    let (text, steps, turn, done) = w.hears(&dir.0, &tag);
    assert_eq!((text.as_str(), turn, done), ("Bakıyorum.", 1, false));
    assert_eq!(steps.last().unwrap(), "make a --token=abc|");
    assert!(w.hears(&dir.0, &tag).1.is_empty(), "nothing is told twice");
    // It has ended, and its last words are still told.
    m.event(&tool("a", "42 geçti"));
    m.push(" Bitti.");
    m.finish(&chat, true);
    let news = w.hears(&dir.0, &tag);
    let steps = vec!["make a --token=abc|42 geçti".to_owned()];
    assert_eq!(news, (" Bitti.".into(), steps, 1, true));
    drop(m);
    assert_eq!(w.asks(&dir.0, &tag, Some(Steps::Full)), CLOSED);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
}

#[test]
fn the_end_of_a_turn_is_told_before_the_next_one() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    let chat = chat();
    m.begin(&chat, "Bir");
    m.event(&tool("a", ""));
    let (tag, mut w) = (dir.tag(), Window::default());
    w.hears(&dir.0, &tag);
    // Between two questions it ends, and the next message goes out.
    m.event(&tool("a", "tamam"));
    m.push("Oldu.");
    m.finish(&chat, true);
    m.begin(&chat, "İki");
    m.event(&tool("b", ""));
    let news = w.hears(&dir.0, &tag);
    let last = vec!["make a --token=abc|tamam".to_owned()];
    assert_eq!(news, ("Oldu.".into(), last, 1, true));
    let next = vec!["make b --token=abc|".to_owned()];
    assert_eq!(w.hears(&dir.0, &tag), (String::new(), next, 2, false));
    // Who comes only now hears of the turn that runs.
    assert_eq!(Window::default().hears(&dir.0, &tag).2, 2);
}

#[test]
fn many_steps_come_in_parts_and_the_end_with_the_last() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    m.begin(&chat(), "Çok");
    let long = "x".repeat(8000);
    for n in 0..200 {
        m.event(&tool(&n.to_string(), &long))
    }
    m.finish(&chat(), true);
    let (tag, mut w) = (dir.tag(), Window::default());
    let (mut all, mut parts) = (0, 0);
    while !w.over {
        all += w.hears(&dir.0, &tag).1.len();
        parts += 1
    }
    assert!(all == 200 && (2..9).contains(&parts), "{all} in {parts}");
}

/// Steps that do not fit into one answer still stand before what was written after them.
#[test]
fn the_text_never_runs_ahead_of_the_steps() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    m.begin(&chat(), "Uzun");
    let (long, mut whole) = ("x".repeat(8000), String::new());
    for n in 0..150 {
        let part = format!("Metin {n}. ");
        m.push(&part);
        m.event(&tool(&n.to_string(), &long));
        whole += &part
    }
    m.push("Son.");
    m.finish(&chat(), true);
    let (tag, mut w, mut text) = (dir.tag(), Window::default(), String::new());
    let mut steps = 0;
    while !w.over {
        let answer = w.asks(&dir.0, &tag, Some(Steps::Full));
        let v = json::parse(answer.as_bytes()).unwrap();
        for row in v["entries"].items() {
            assert!(
                row["after"].number::<usize>() >= Some(text.len()),
                "{steps}"
            );
            steps += 1
        }
        text += v["delta"].text();
        w.offset = v["offset"].number().unwrap();
        (w.turn, w.seen) = (1, v["told"].number().unwrap());
        w.over = v["done"].yes() && !v["left"].yes();
        assert_eq!(text.len(), w.offset);
    }
    assert_eq!((steps, text), (150, whole + "Son."));
}

#[test]
fn who_asks_nonsense_or_nothing_holds_up_nobody() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    m.begin(&chat(), "Bir");
    let tag = dir.tag();
    let long = "9".repeat(QUESTION * 2) + "\n";
    let start = Instant::now();
    for ask in [
        "",
        "\n",
        "{\n",
        "[[[[\n",
        "{}\n",
        r#"{"steps":"full"}"#,
        "{\"steps\":\"full\",\"turn\":-1,\"offset\":0,\"seen\":0}\n",
        "{\"steps\":\"full\",\"turn\":1,\"offset\":99999,\"seen\":0}\n",
        &long,
    ] {
        let word = channel::ask(&dir.0, &tag, ask);
        let nothing = match &word {
            Word::None => false,
            Word::Silent => true,
            Word::Said(data) => data.is_empty(),
        };
        assert!(nothing, "{ask}")
    }
    assert!(start.elapsed() < 9 * (WAIT + PATIENCE));
    // Somebody asks for much and takes nothing of it. The terminal goes on at once.
    let long = "x".repeat(900 * 1024);
    m.push(&long);
    let stuck = channel::tests::stuck(&dir.0, &tag);
    let start = Instant::now();
    for n in 0..100 {
        m.event(&tool(&n.to_string(), "tamam"))
    }
    assert!(start.elapsed() < PATIENCE, "{:?}", start.elapsed());
    std::thread::sleep(PATIENCE * 2);
    assert_eq!(Window::default().hears(&dir.0, &tag).1.len(), 100);
    drop(stuck);
    let ask = r#"{"steps":"full","turn":0,"offset":0,"seen":18446744073709551615}"#;
    let word = channel::ask(&dir.0, &tag, &format!("{ask}\n"));
    assert!(matches!(word, Word::Said(data) if !data.is_empty()));
}

#[test]
fn snapshot_after_early_disconnects_preserves_the_wire_bytes() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    m.begin(&chat(), "test");
    m.push("Türkçe {json} \"test\"\n");
    let tag = dir.tag();
    for _ in 0..5 {
        drop(channel::tests::look(&dir.0, &tag));
    }
    let expected = hold(&m.state).now.encode();
    assert_eq!(channel::read(&dir.0, &tag).unwrap(), expected.as_bytes());
}

#[test]
fn who_looks_at_a_terminal_and_does_not_read_holds_up_nobody() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    m.begin(&chat(), "Bir");
    m.push(&"x".repeat(300 * 1024));
    let tag = dir.tag();
    let seen = || record(&dir.0, &tag);
    for _ in 0..20 {
        drop(channel::tests::look(&dir.0, &tag))
    }
    let held = channel::tests::look(&dir.0, &tag);
    std::thread::sleep(PATIENCE * 2);
    assert!(seen().is_some());
    drop(held);
    assert!(seen().is_some());
}

/// On Windows a pipe has one place, and who asks waits for it.
#[cfg(unix)]
#[test]
fn a_terminal_that_does_not_answer_in_time_loses_nothing() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    m.begin(&chat(), "Bir");
    m.push("Metin");
    let (tag, mut w) = (dir.tag(), Window::default());
    w.hears(&dir.0, &tag);
    m.push(" sürüyor");
    m.finish(&chat(), true);
    // Others ask first, each without an end of the question.
    let held: Vec<_> = (0..4).map(|_| channel::tests::mute(&dir.0, &tag)).collect();
    let answer = w.asks(&dir.0, &tag, Some(Steps::Full));
    let v = json::parse(answer.as_bytes()).unwrap();
    assert!(v["delta"].text().is_empty() && !v["done"].yes() && v["left"].yes());
    assert_eq!(v["offset"].number::<usize>(), Some(w.offset));
    // The next turn has begun, and somebody else comes for the first time. Neither of them is
    // told of it out of order.
    m.begin(&chat(), "İki");
    let first = Window::default();
    for (w, turn) in [(&w, 1), (&first, 0)] {
        let held: Vec<_> = (0..4).map(|_| channel::tests::mute(&dir.0, &tag)).collect();
        let answer = w.asks(&dir.0, &tag, Some(Steps::Full));
        let v = json::parse(answer.as_bytes()).unwrap();
        assert_eq!(v["turn"].number::<u64>(), Some(turn), "{answer}");
        assert!(v["left"].yes() && !v["done"].yes() && v["prompt"].text().is_empty());
        drop(held)
    }
    drop(held);
    std::thread::sleep(PATIENCE * 2);
    let (text, _, turn, done) = w.hears(&dir.0, &tag);
    assert_eq!((text.as_str(), turn, done), (" sürüyor", 1, true));
    assert_eq!(w.hears(&dir.0, &tag).2, 2);
}

/// A terminal that was started before the update has only the first channel.
#[cfg(unix)]
#[test]
fn an_older_terminal_is_seen_as_before() {
    let dir = Folder::new();
    let m = Monitor::at(&dir.0).unwrap();
    m.begin(&chat(), "Bir");
    m.event(&tool("a", "ÇIKTI"));
    let tag = dir.tag();
    fs::remove_file(dir.0.join(&tag).with_extension("steps")).unwrap();
    let w = Window::default();
    let answer = w.asks(&dir.0, &tag, Some(Steps::Full));
    assert_eq!(answer, w.asks(&dir.0, &tag, None));
    assert!(answer.contains("Bir") && !answer.contains("ÇIKTI"));
}
