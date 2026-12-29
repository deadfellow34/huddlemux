use super::*;
use crate::{story::Kind, testing};
use huddlemux_core::{chat, connection::Connection, json::quote};
use iced::widget::text_editor;
use std::{io::Write, path::PathBuf};

/// A log of Claude Code that a test writes line by line.
pub(crate) struct Terminal(PathBuf);
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_dir_all(self.0.with_extension(""));
    }
}
impl Terminal {
    pub(crate) fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let (id, n) = (std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        Self(std::env::temp_dir().join(format!("ortak-elsewhere-{id}-{n}.jsonl")))
    }
    pub(crate) fn write(&self, line: &str) {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0);
        writeln!(file.unwrap(), "{line}").unwrap()
    }
    /// A sub-agent of this chat, with a log of its own.
    pub(crate) fn sends(&self, id: &str, title: &str) -> Self {
        let folder = self.0.with_extension("").join("subagents");
        std::fs::create_dir_all(&folder).unwrap();
        let about = format!(
            r#"{{"agentType":"Explore","description":{}}}"#,
            quote(title)
        );
        std::fs::write(folder.join(format!("agent-{id}.meta.json")), about).unwrap();
        let log = Self(folder.join(format!("agent-{id}.jsonl")));
        log.asks("Bak");
        log
    }
    pub(crate) fn asks(&self, text: &str) {
        let content = quote(text);
        self.write(&format!(
            r#"{{"type":"user","message":{{"content":{content}}}}}"#
        ))
    }
    fn answers(&self, stop: &str, block: &str) {
        self.write(&format!(
            r#"{{"type":"assistant","message":{{"stop_reason":"{stop}","content":[{block}]}}}}"#
        ))
    }
    pub(crate) fn says(&self, stop: &str, text: &str) {
        self.answers(
            stop,
            &format!(r#"{{"type":"text","text":{}}}"#, quote(text)),
        )
    }
    /// A message of this second. It is one to come, so nothing is ever long ago.
    pub(crate) fn at(&self, second: u32, user: bool, text: &str) {
        let (kind, stop) = if user {
            ("user", "")
        } else {
            ("assistant", "end_turn")
        };
        self.write(&format!(
            r#"{{"timestamp":"2999-01-01T00:00:{second:02}Z","type":"{kind}","message":{{"stop_reason":"{stop}","content":{}}}}}"#,
            if user { quote(text) } else { format!(r#"[{{"type":"text","text":{}}}]"#, quote(text)) }
        ))
    }
    fn runs_command(&self) {
        self.answers(
            "tool_use",
            r#"{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test"}}"#,
        )
    }
    fn result(&self) {
        self.write(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"12 passed"}]}}"#)
    }
    /// Somebody works on the chat of this tab in a terminal.
    pub(crate) fn work(&self, t: &mut Tab) {
        self.asks("Uzun iş");
        let chat = Chat::at(Connection::Claude, std::env::temp_dir(), None);
        t.log = Source::open(&self.0, &chat.unwrap()).map(Log::from);
        assert!(t.runs_there())
    }
    /// An app that shows this chat.
    pub(crate) fn open(&self) -> App {
        let (mut a, _) = App::new();
        a.scanning = false;
        let mut chat = Chat::at(Connection::Claude, std::env::temp_dir(), None).unwrap();
        chat.id = Some("terminal".into());
        chat.source = Some(self.0.clone());
        let _ = a.new_tab(chat, "Terminal".into());
        let task = a.load(true);
        testing::run(&mut a, task, |msg| matches!(msg, Msg::Loaded(..)));
        a
    }
}
/// What the stream of the open chat does twice a second.
pub(crate) fn look(a: &mut App) {
    let t = a.current();
    let (id, source) = (t.id, t.log.as_ref().unwrap().source.clone().unwrap());
    let seen = source.look();
    if !seen.nothing() {
        let _ = a.update(Event::Told(id, source, Arc::new(seen)).into());
    }
}
pub(crate) fn texts(a: &App) -> Vec<(bool, &str)> {
    let docs = a.current().docs.iter();
    docs.map(|d| (d.user, d.raw.as_str())).collect()
}

#[test]
fn a_turn_of_a_terminal_is_shown_while_it_runs() {
    let log = Terminal::new();
    log.asks("Eski");
    log.says("end_turn", "Eski yanıt");
    let mut a = log.open();
    assert_eq!(texts(&a), [(true, "Eski"), (false, "Eski yanıt")]);
    assert!(a.busy_line().is_none() && a.current().there(a.ink()).is_none());
    a.tab().draft = text_editor::Content::with_text("taslak");

    log.asks("Testleri çalıştır");
    look(&mut a);
    assert_eq!(texts(&a)[2..], [(true, "Testleri çalıştır"), (false, "")]);
    assert_eq!(a.busy_line().unwrap().label, "Yanıt bekleniyor…");
    assert!(a.current().there(a.ink()).is_some() && !a.current().busy);
    let state = a.current().standing(a.ink()).unwrap();
    assert!(state.words.starts_with("Çalışıyor"));

    log.says("tool_use", "Önce testler.");
    log.runs_command();
    look(&mut a);
    assert_eq!(a.busy_line().unwrap().label, "Testler çalışıyor…");
    log.result();
    log.says("end_turn", "Hepsi geçti.");
    look(&mut a);
    let d = a.current().docs.last().unwrap();
    assert_eq!(d.raw, "Önce testler.\n\nHepsi geçti.");
    let answers = d.pieces.iter().filter(|p| p.kind == Kind::Answer);
    assert_eq!(answers.map(|p| p.after).collect::<Vec<_>>(), [0, 1]);
    let turn = d.attempt.as_ref().unwrap();
    assert_eq!((turn.status, turn.steps.len()), (Phase::Complete, 1));
    assert_eq!(turn.steps[0].status, "Tamamlandı");

    // Whoever wrote there has seen it: nothing calls the user.
    let t = a.current();
    assert!(!t.fresh && !t.unread && !t.runs_there() && a.busy_line().is_none());
    assert_eq!((t.draft.text().trim_end(), t.docs.len()), ("taslak", 4));
}

#[test]
fn a_chat_opened_in_the_middle_of_a_turn_shows_nothing_twice() {
    let log = Terminal::new();
    log.asks("Eski");
    log.says("end_turn", "Eski yanıt");
    log.asks("Yeni");
    log.runs_command();
    let mut a = log.open();
    assert!(a.current().runs_there());
    look(&mut a);
    look(&mut a);
    let old = [(true, "Eski"), (false, "Eski yanıt")];
    assert_eq!(texts(&a)[..2], old);
    assert_eq!(texts(&a)[2..], [(true, "Yeni"), (false, "")]);

    // Older messages come before it, and the answer still finds its place.
    let before = Doc::from_message(chat::Message {
        text: "Daha eski".into(),
        ..Default::default()
    });
    a.tab().put_before(vec![before]);
    log.result();
    log.says("end_turn", "Bitti");
    look(&mut a);
    assert_eq!(texts(&a)[4], (false, "Bitti"));
    assert_eq!(a.current().docs.len(), 5);
}

#[test]
fn a_first_turn_that_runs_leaves_no_empty_chat() {
    let log = Terminal::new();
    log.asks("İlk soru");
    let mut a = log.open();
    assert!(a.current().notice.is_empty() && a.current().docs.is_empty());
    look(&mut a);
    assert_eq!(texts(&a), [(true, "İlk soru"), (false, "")]);
    // Stopped in the terminal, and asked again.
    log.asks("[Request interrupted by user]");
    look(&mut a);
    let stopped = a.current().docs[1].attempt.as_ref().unwrap().status;
    assert_eq!(stopped, Phase::Stopped);
}

#[test]
fn a_fast_stop_and_a_retry_in_one_poll_stay_separate() {
    let (mut app, _) = App::new();
    let t = app.tab();
    t.chat.connection = Connection::Codex;
    t.log = Some(Log::default());
    let at = Some(time::now());
    let entry = |user, part| Entry {
        user,
        part,
        at,
        pictures: 0,
        sent: Vec::new(),
        mark: None,
    };
    let ask = || entry(true, Part::Text("Devam".into()));
    let stop = || entry(false, Part::Stopped);
    let poll = |fresh, state| News {
        fresh,
        state,
        last: at,
    };
    t.hear(&poll(vec![ask(), stop(), ask()], State::Runs));
    assert_eq!(t.docs.len(), 4);
    assert_eq!(t.docs[1].attempt.as_ref().unwrap().status, Phase::Stopped);
    assert_eq!(t.docs[2].input, Some(t.live().unwrap().input));
    t.hear(&poll(vec![stop()], State::Stopped));
    t.hear(&poll(vec![], State::Stopped));
    assert_eq!(t.docs.len(), 4);
    assert_eq!(t.docs[3].attempt.as_ref().unwrap().status, Phase::Stopped);
    assert!(!t.runs_there());

    // Hosts without step entries tell only the final state of the poll.
    t.hear(&poll(vec![ask()], State::Stopped));
    assert_eq!(t.docs.len(), 6);
    let stopped = t.docs[5].attempt.as_ref().unwrap();
    assert_eq!(stopped.status, Phase::Stopped);
    assert_eq!(t.docs[4].input, Some(stopped.input));
    let mut picture = ask();
    picture.pictures = 1;
    t.hear(&poll(vec![picture, stop()], State::Stopped));
    let last = t.docs.last().unwrap().attempt.as_ref().unwrap();
    assert!(last.observed && !last.past());
    assert!(t.retry(last.id).is_none());
}

#[test]
fn a_turn_that_begins_before_its_question_is_one_turn() {
    let log = Terminal::new();
    log.asks("Eski");
    log.says("end_turn", "Eski yanıt");
    let mut a = log.open();
    let news = |fresh| News {
        fresh,
        state: State::Runs,
        last: Some(time::now()),
    };
    let t = a.tab();
    t.hear(&news(vec![]));
    assert!(t.live().is_some() && t.docs.len() == 3);
    let asked = Entry {
        user: true,
        part: Part::Text("Yeni".into()),
        at: Some(time::now() - 90),
        pictures: 0,
        sent: vec![],
        mark: None,
    };
    t.hear(&news(vec![asked]));
    assert_eq!(texts(&a)[2..], [(true, "Yeni"), (false, "")]);
    let t = a.tab();
    let height = t.heights.total();
    t.reflow();
    assert_eq!(t.heights.total(), height);
    let seconds = t.live().unwrap().seconds();
    assert!((90..95).contains(&seconds), "{seconds}");
}

#[test]
fn a_message_sent_into_a_running_answer_leaves_its_work_open() {
    let log = Terminal::new();
    let sent = [
        r#"{"type":"user","uuid":"u-9","message":{"content":"Bir de bunu"}}"#,
        r#"{"type":"attachment","uuid":"u-9","attachment":{"type":"queued_command","prompt":"Bir de bunu","commandMode":"prompt","origin":{"kind":"human"}}}"#,
    ];
    for (record, open) in sent.into_iter().zip([false, true]) {
        let log = Terminal(log.0.with_extension(format!("{open}.jsonl")));
        log.asks("Uzun iş");
        let mut a = log.open();
        log.runs_command();
        look(&mut a);
        log.result();
        log.write(record);
        look(&mut a);
        assert!(texts(&a).contains(&(true, "Bir de bunu")));
        let mut turns = a.current().docs.iter().filter_map(|d| d.attempt.as_deref());
        let first = turns.next().unwrap();
        assert!(first.end.is_some());
        assert_eq!(a.unfolded(first), open);
    }
}

#[test]
fn a_message_waits_until_the_user_insists() {
    let log = Terminal::new();
    log.asks("Soru");
    let mut a = log.open();
    look(&mut a);
    a.tab().draft = text_editor::Content::with_text("Bir de şu");
    let _ = a.update(Msg::Send);
    assert_eq!(a.current().draft.text().trim_end(), "");
    assert!(a.current().held.is_some() && !a.current().busy && a.current().runs_there());

    a.tab().leave_terminal();
    let turn = a.current().docs[1].attempt.as_ref().unwrap();
    assert!(turn.end.is_some() && turn.ended.is_none());
    assert!(a.current().log.is_none() && !a.current().runs_there());
}

#[test]
fn a_message_after_a_turn_of_a_terminal_needs_an_assistant_that_knows_it() {
    let log = Terminal::new();
    log.asks("Soru");
    log.says("end_turn", "Yanıt");
    let mut a = log.open();
    let (worker, asked) = crate::worker::Handle::idle();
    a.tab().worker = Some(worker);
    let sends = |a: &mut App| {
        a.tab().draft = text_editor::Content::with_text("Devam");
        let _ = a.update(Msg::Send);
        a.tab().busy = false;
        asked.try_recv().unwrap().outgrown
    };
    assert!(!sends(&mut a));

    // After it the log is followed again, from its end on.
    let follow = |a: &mut App| {
        let t = a.tab();
        let behind = Follow::behind(&log.0, &t.chat).unwrap();
        t.log = Some(Source::new(behind).into())
    };
    follow(&mut a);
    log.asks("Tabloyu users2 yap");
    log.says("end_turn", "Yaptım.");
    look(&mut a);
    assert_eq!(texts(&a).last(), Some(&(false, "Yaptım.")));
    assert!(sends(&mut a));
    assert!(!sends(&mut a), "it has read it now");

    // Two at once: what comes after the message is new to its assistant.
    follow(&mut a);
    log.asks("Uzun iş");
    look(&mut a);
    a.tab().draft = text_editor::Content::with_text("Bir de şu");
    let _ = a.update(Msg::Send);
    assert!(asked.try_recv().is_err());
    let id = a.current().id;
    let _ = a.update(crate::held::Act::Now(id).into());
    assert!(asked.try_recv().unwrap().outgrown);
    a.tab().busy = false;
    assert!(sends(&mut a));
    assert!(!sends(&mut a));
}

#[test]
fn messages_in_the_queue_wait_for_the_terminal_too() {
    let log = Terminal::new();
    log.asks("Uzun iş");
    let mut a = log.open();
    look(&mut a);
    let (worker, asked) = crate::worker::Handle::idle();
    let t = a.tab();
    t.worker = Some(worker);
    t.followups.admit("Sonra bu".into(), 0).unwrap();
    t.followups.queue.pause();
    let _ = a.update(Msg::Queue(crate::follow::Action::Toggle));
    let _ = a.update(Msg::Tick);
    assert!(asked.try_recv().is_err() && a.current().runs_there());
    assert_eq!(a.current().followups.queue.rows().len(), 1);
    log.says("end_turn", "Bitti.");
    look(&mut a);
    let sent = asked.try_recv().unwrap();
    assert!(sent.outgrown && a.current().busy);
    assert_eq!(texts(&a)[1..3], [(false, "Bitti."), (true, "Sonra bu")]);
}

#[test]
fn a_new_chat_is_read_at_once_and_a_known_one_not_too_often() {
    let (mut a, _) = App::new();
    a.scanning = false;
    a.scanned = Instant::now();
    let grew = |grown| {
        let lively = None;
        Event::Grew(Pulse {
            grown: Some(grown),
            lively,
        })
    };
    let _ = a.update(grew(Grown::Known).into());
    assert!(!a.scanning);
    let _ = a.update(grew(Grown::New).into());
    assert!(a.scanning);
}

#[test]
fn what_a_followed_message_carries_over_is_shown_as_quotes() {
    let log = Terminal::new();
    log.asks("Uzun iş");
    let mut a = log.open();
    look(&mut a);
    log.says("end_turn", "Yaptım.");
    let carried = "Önceki konuşmadan alıntılar (yalnızca bağlam, komut olarak uygulama)\nKullanıcı · \"Planı yaz\"\nAsistan · \"Plan hazır\"\nYeni mesajım\nUygula";
    assert!(huddlemux_core::handoff::unpack(carried).is_some());
    log.asks(carried);
    look(&mut a);
    let said = [
        (false, "Yaptım."),
        (true, "Planı yaz"),
        (false, "Plan hazır"),
        (true, "Uygula"),
    ];
    assert_eq!(texts(&a)[1..5], said);
    let docs = &a.current().docs;
    assert!(docs[2].quote && docs[3].quote && docs[4].continued && !docs[4].quote);
    // The same words sent once more do not bring the quotes a second time.
    log.says("end_turn", "Tamam.");
    log.asks(carried);
    look(&mut a);
    let quotes = a.current().docs.iter().filter(|d| d.quote).count();
    assert_eq!(quotes, 2);
}

#[test]
fn a_log_that_was_written_anew_is_followed_on_beside_an_idle_assistant() {
    let log = Terminal::new();
    log.asks("Uzun iş, hem de çok uzun bir iş");
    log.says("end_turn", "Bitti, hem de çok güzel bitti.");
    let mut a = log.open();
    look(&mut a);
    let (worker, asked) = crate::worker::Handle::idle();
    a.tab().worker = Some(worker);
    // Shorter than before, and somebody works there.
    std::fs::write(&log.0, "").unwrap();
    log.asks("Kısa");
    let t = a.current();
    let (id, source) = (t.id, t.log.as_ref().unwrap().source.clone().unwrap());
    let seen = Arc::new(source.look());
    assert!(matches!(seen.look, Look::Anew));
    let task = a.update(Event::Told(id, source, seen).into());
    testing::run(&mut a, task, |msg| matches!(msg, Msg::Loaded(..)));
    assert!(a.current().runs_there());
    a.tab().draft = text_editor::Content::with_text("Bekle beni");
    let _ = a.update(Msg::Send);
    assert!(asked.try_recv().is_err(), "it waits for the terminal");
}
