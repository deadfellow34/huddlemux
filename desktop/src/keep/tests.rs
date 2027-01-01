//! What is kept, and when. Every test has a folder of its own. The tasks of
//! `update` are thrown away: they would write the settings of the user.
mod ask;
mod back;
mod over;

use super::{store::tests::Home, *};
use crate::{
    data::{Library, Row},
    ssh::Ui,
    testing::run,
    toast::Toast,
    worker::{Request, Snapshot, Wire},
};
use huddlemux_core::{
    chat::Chat,
    stream::{Ask, Question},
};
use iced::widget::text_editor::Content;

/// An Ortak that keeps its state in this folder.
pub(super) fn start(home: &Home) -> App {
    start_with(home, true)
}
fn start_with(home: &Home, resume: bool) -> App {
    let (mut a, _) = App::new();
    a.prefs.resume = resume;
    // No window is there to be asked.
    a.keep.sized = Some(Size::new(a.width, a.height));
    if !resume {
        store::forget(&home.0).unwrap()
    }
    let found = Some(Store::open(&home.0, time::now()).unwrap());
    let _ = a.keep_from(Start {
        found,
        ..Start::default()
    });
    a
}
/// The user makes a pause: what changed is written.
fn rest(a: &mut App) {
    let task = a.save_kept();
    run(a, task, |msg| matches!(msg, Msg::Keep(_)))
}
/// Ends this Ortak and starts the next one.
fn again(mut a: App, home: &Home) -> App {
    rest(&mut a);
    drop(a);
    start(home)
}
fn look(a: &mut App) {
    let _ = a.update(Msg::Release);
}
fn chat(connection: Connection, id: &str) -> Chat {
    let mut chat = Chat::at(connection, std::env::temp_dir(), None).unwrap();
    chat.id = Some(id.to_owned()).filter(|s| !s.is_empty());
    chat
}
/// Opens one more chat. Without a name it was never sent.
fn open(a: &mut App, connection: Connection, id: &str) -> u64 {
    a.serial += 1;
    let title = if id.is_empty() { TITLE } else { id };
    let tab = Tab::new(a.serial, chat(connection, id), title.into());
    a.tabs.push(tab);
    a.active = a.tabs.len() - 1;
    look(a);
    a.serial
}
fn write_in(a: &mut App, text: &str) {
    a.tab().draft = Content::with_text(text);
    look(a)
}
fn queue(a: &mut App, messages: &[&str]) {
    let f = &mut a.tab().followups;
    for m in messages {
        f.queue.admit((*m).into(), 1).unwrap()
    }
    look(a)
}
fn waiting(t: &Tab) -> Vec<&str> {
    let rows = t.followups.queue.rows().iter();
    rows.map(|e| e.text.as_str()).collect()
}
/// The last message, as long as no log has it.
fn said(a: &App) -> Option<&str> {
    unheard(a.current()).map(|d| d.raw.as_str())
}
fn texts(a: &App) -> Vec<String> {
    a.tabs.iter().map(|t| t.draft.text()).collect()
}
/// The file of the first window.
fn file(home: &Home) -> String {
    std::fs::read_to_string(home.0.join("desktop-keep.json")).unwrap_or_default()
}
/// The archive was read. Each of its chats has a record of its own.
fn archive(a: &mut App, chats: &[(&str, &str)]) {
    let rows = chats.iter().map(|(id, title)| {
        let mut chat = chat(Connection::Codex, id);
        chat.source = Some(std::env::temp_dir().join(id));
        Row {
            title: (*title).into(),
            query: String::new(),
            key: format!("codex:{id}"),
            chat,
            last: 100,
        }
    });
    let library = Library {
        rows: rows.collect(),
        ..Library::default()
    };
    let _ = a.update(Msg::Indexed(0, Ok(Arc::new(library))));
}
fn send(a: &mut App, text: &str) {
    let t = a.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(text.into(), None);
    look(a)
}
/// The assistant has the message of the chat in view.
fn reached(a: &mut App) {
    let phase = "Yanıt bekleniyor".into();
    tell(
        a,
        Output::Hud(Box::new(Snapshot {
            phase,
            ..Snapshot::default()
        })),
    )
}
/// The assistant ends its turn in the chat in view.
fn done(a: &mut App, id: &str, fine: bool) {
    let t = a.current();
    let end = if fine { Ok(()) } else { Err("Olmadı".into()) };
    let told = chat(t.chat.connection, id);
    tell(a, Output::Done(Box::new(told), end))
}
fn tell(a: &mut App, value: Output) {
    let t = a.current();
    let (id, turn) = (t.id, t.turn);
    let _ = a.update(Msg::Wire(Wire {
        #[cfg(feature = "visual-test")]
        arrived: Instant::now(),
        id,
        turn,
        value,
    }));
}

#[test]
fn what_was_open_comes_back_in_its_order() {
    let home = Home::new("order");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    write_in(&mut a, "yarım kalan");
    queue(&mut a, &["bir", "iki"]);
    open(&mut a, Connection::Claude, "");
    let t = a.tab();
    t.chat.model = Some("claude-opus-5-6".into());
    t.chat.effort = Some("high".into());
    t.agent_limit = std::num::NonZeroU8::new(11);
    t.hands = Some(huddlemux_core::hands::By::Codex);
    let size = huddlemux_core::context_size::Size::Tokens(600_000);
    t.size = crate::size::State::of(Some(size));
    write_in(&mut a, "hiç gönderilmedi\n");
    // Nobody touched this one.
    open(&mut a, Connection::Codex, "");
    open(&mut a, Connection::Codex, "rapor");
    a.active = 1;
    let a = again(a, &home);
    let names: Vec<_> = a.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(names, ["kargo", TITLE, "rapor"]);
    assert_eq!(texts(&a), ["yarım kalan", "hiç gönderilmedi\n", ""]);
    assert_eq!(a.active, 0);
    assert_eq!(waiting(&a.tabs[0]), ["bir", "iki"]);
    let new = &a.tabs[1].chat;
    assert_eq!(new.connection, Connection::Claude);
    assert_eq!(new.model.as_deref(), Some("claude-opus-5-6"));
    assert_eq!(new.effort.as_deref(), Some("high"));
    assert_eq!(a.tabs[1].agent_limit, std::num::NonZeroU8::new(11));
    assert_eq!(a.tabs[1].hands, Some(huddlemux_core::hands::By::Codex));
    assert_eq!(a.tabs[1].size.picked(), Some(size));
    assert_eq!(new.cwd, std::env::temp_dir());
    assert!(new.id.is_none());
}
#[test]
fn a_chat_with_excerpts_of_another_one_tells_that_they_are_gone() {
    let home = Home::new("carried");
    let mut a = start(&home);
    open(&mut a, Connection::Claude, "eski");
    a.tab()
        .add_doc(crate::app::Doc::new(true, "Nerede kaldık?".into()));
    let _ = a.update(Msg::Switch(Connection::Codex));
    let id = a.current().id;
    let _ = a.update(Msg::Transfer(id, crate::transfer::Act::Go(true)));
    assert!(a.current().carry.is_some() && a.current().draft.is_empty());
    let a = again(a, &home);
    let t = a.current();
    assert!(t.carry.is_none() && t.docs.is_empty() && t.title == TITLE);
    assert!(t.error.starts_with("Aktardığın geçmiş saklanmadı."));
}
#[test]
fn a_chat_whose_next_assistant_has_heard_nothing_comes_back_with_the_one_before() {
    let picked = |home: &Home| {
        let mut a = start(home);
        open(&mut a, Connection::Claude, "eski");
        a.tab().chat.model = Some("claude-opus-5-6".into());
        a.tab()
            .add_doc(crate::app::Doc::new(true, "Nerede kaldık?".into()));
        write_in(&mut a, "Devam et");
        let id = a.current().id;
        let to = crate::transfer::Act::Continue(Connection::Codex);
        let _ = a.update(Msg::Transfer(id, to));
        let t = a.current();
        assert!(t.carry.is_some() && t.chat.id.is_none() && t.docs.len() == 1);
        assert_eq!(t.chat.connection, Connection::Codex);
        a
    };
    let home = Home::new("picked");
    let a = again(picked(&home), &home);
    let t = a.current();
    assert_eq!(t.chat.connection, Connection::Claude);
    assert_eq!(t.chat.id.as_deref(), Some("eski"));
    assert_eq!(t.chat.model.as_deref(), Some("claude-opus-5-6"));
    assert_eq!(
        (t.title.as_str(), t.draft.text()),
        ("eski", "Devam et".into())
    );
    assert!(
        t.error.starts_with("Asistan değişikliği saklanmadı"),
        "{}",
        t.error
    );
    // The old chat is open beside it as well: it does not come back twice.
    let home = Home::new("picked-twice");
    let mut a = picked(&home);
    let at = a.active;
    open(&mut a, Connection::Claude, "eski");
    a.active = at;
    let a = again(a, &home);
    let old = a.tabs.iter().filter(|t| t.chat.id.is_some());
    assert_eq!(old.count(), 1);
    assert_eq!(a.current().chat.connection, Connection::Codex);
    // It has the first message, so the chat is its own from now on.
    let home = Home::new("picked-sent");
    let mut a = picked(&home);
    send(&mut a, "Devam et");
    let a = again(a, &home);
    assert_eq!(a.current().chat.connection, Connection::Codex);
}
#[test]
fn notes_on_lines_come_back_with_the_message() {
    let home = Home::new("notes");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "bir");
    write_in(&mut a, "Düzelt.");
    a.tab().along = crate::along::sample("Neden iki?");
    let sent = a.current().written().text;
    let a = again(a, &home);
    assert_eq!(a.current().written().text, sent);
    assert!(sent.contains("+iki\n```\nNeden iki?"), "{sent}");
}
#[test]
fn a_pasted_text_that_is_too_long_to_send_is_kept_whole() {
    let home = Home::new("pasted");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "bir");
    write_in(&mut a, "Neden?");
    let id = a.current().id;
    let log = "satır\n".repeat(30_000);
    assert_eq!(a.set_beside(id, &log), Ok(true));
    assert_eq!(a.set_beside(id, &"kısa\n".repeat(200)), Ok(true));
    let size = a.current().along.size(0);
    assert!(size > 150_000);
    let a = again(a, &home);
    assert_eq!(a.current().along.size(0), size);
    assert!(!a.current().error.contains("saklanamadı"));
}
#[test]
fn a_new_chat_in_front_stays_in_front() {
    let home = Home::new("front");
    let mut a = start(&home);
    assert_eq!(a.tabs.len(), 1);
    open(&mut a, Connection::Codex, "kargo");
    a.active = 0;
    let mut a = again(a, &home);
    assert_eq!((a.tabs.len(), a.active), (2, 1));
    assert!(a.current().chat.id.is_none() && a.current().docs.is_empty());
    // The settings give it its project, and only a chat without one.
    let mut prefs = a.prefs.clone();
    prefs.dir = "/tmp/kargo".into();
    let read = || Box::new((prefs.clone(), Default::default()));
    let _ = a.update(Msg::Init(read()));
    assert_eq!(a.current().chat.cwd, prefs.dir);
    a.active = 0;
    let _ = a.update(Msg::Init(read()));
    assert_eq!(a.current().chat.cwd, std::env::temp_dir());
}
#[test]
fn nothing_changed_is_nothing_written() {
    let home = Home::new("same");
    let mut a = start(&home);
    write_in(&mut a, "taslak");
    assert!(a.next_write().is_some() && a.next_write().is_none());
    write_in(&mut a, "taslak 2");
    // What was read back is not written again either.
    let mut a = again(a, &home);
    assert_eq!(texts(&a), ["taslak 2"]);
    look(&mut a);
    assert!(a.next_write().is_none());
}
#[test]
fn a_state_is_saved_after_a_pause() {
    let home = Home::new("pause");
    let mut a = start(&home);
    a.keep.pause = Pause::default();
    a.tab().draft = Content::with_text("a");
    let now = Instant::now();
    let after = |ms| now + Duration::from_millis(ms);
    let _ = a.remember(now);
    assert!(a.keep.pause.timer);
    let _ = a.remember(after(200));
    // The timer of the first letter: the pause is not over yet.
    let _ = a.due(after(300));
    assert!(a.keep.written.is_none() && a.keep.pause.timer);
    let _ = a.due(after(500));
    assert!(a.keep.written.is_some() && !a.keep.pause.timer);
    // Nothing happens before the next change.
    assert_eq!(a.keep.pause.left(after(900)), None);
}
#[test]
fn someone_who_types_without_a_pause_is_saved_too() {
    let mut p = Pause::default();
    let now = Instant::now();
    let after = |ms| now + Duration::from_millis(ms);
    for ms in (0..=2900).step_by(100) {
        p.touch(after(ms));
        assert!(p.left(after(ms)).unwrap() > Duration::ZERO, "{ms}");
    }
    p.touch(after(3000));
    assert_eq!(p.left(after(3000)), Some(Duration::ZERO));
}
#[test]
fn only_what_changes_something_starts_the_timer() {
    let home = Home::new("quiet");
    let mut a = start(&home);
    let touched = |a: &mut App, msg: Msg| {
        a.keep.pause = Pause::default();
        let _ = a.update(msg);
        a.keep.pause.since.is_some()
    };
    assert!(!touched(&mut a, Msg::Tick));
    assert!(!touched(&mut a, Msg::Minute));
    assert!(!touched(&mut a, Msg::Ssh(Arc::new(Ui::Pulse))));
    assert!(!touched(&mut a, Event::Written(0, Ok(())).into()));
    assert!(touched(&mut a, Msg::Recall(true)));
    assert!(touched(&mut a, Msg::Size(Size::new(900., 700.))));
    open(&mut a, Connection::Codex, "kargo");
    send(&mut a, "Başla");
    a.keep.pause = Pause::default();
    tell(&mut a, Output::Delta("Yanıt".into()));
    assert!(a.keep.pause.since.is_none());
    done(&mut a, "kargo", true);
    assert!(a.keep.pause.since.is_some());
}

/// The assistant asks something that can be answered in the message box.
fn asked(a: &mut App, secret: bool) {
    let question = Question {
        id: "1".into(),
        text: "Hangi depo?".into(),
        free: true,
        secret,
        ..Question::default()
    };
    let ask = Ask::with_questions("Soru", vec![question]);
    let t = a.current();
    let request = Request::of(t.id, t.turn, 7, ask, None);
    tell(a, Output::Ask(request))
}
#[test]
fn an_answer_to_the_assistant_is_never_saved() {
    let home = Home::new("answer");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    send(&mut a, "Başla");
    asked(&mut a, false);
    write_in(&mut a, "gizli yanıt");
    assert!(a.current().answering());
    rest(&mut a);
    assert!(file(&home).contains("kargo") && !file(&home).contains("gizli"));
    // The turn is over, and the words still stand in the box.
    done(&mut a, "kargo", false);
    assert_eq!(a.current().draft.text(), "gizli yanıt");
    look(&mut a);
    write_in(&mut a, "gizli yanıt");
    a.keep.written = None;
    rest(&mut a);
    assert!(file(&home).contains("kargo") && !file(&home).contains("gizli"));
    // An own message is kept, also when it says the same.
    write_in(&mut a, "");
    write_in(&mut a, "gizli yanıt");
    rest(&mut a);
    assert!(file(&home).contains("gizli yanıt"));
}
#[test]
fn a_draft_that_waits_beside_a_question_is_saved_and_a_secret_is_not() {
    let home = Home::new("secret");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    send(&mut a, "Başla");
    write_in(&mut a, "sonraki mesajım");
    asked(&mut a, true);
    let t = a.current();
    let key = (t.id, t.turn, 7);
    let _ = a.update(Msg::Permit(
        key,
        crate::permit::Act::Secret("parola".into()),
    ));
    let _ = a.update(Msg::Permit(
        key,
        crate::permit::Act::Note(Some("olmaz".into())),
    ));
    rest(&mut a);
    let file = file(&home);
    assert!(file.contains("sonraki mesajım"));
    assert!(!file.contains("parola") && !file.contains("olmaz"));
}
#[test]
fn a_message_that_no_log_holds_is_kept() {
    for (connection, id) in [(Connection::Codex, ""), (Connection::Anthropic, "sohbet")] {
        let home = Home::new(&format!("unheard-{id}"));
        let mut a = start(&home);
        open(&mut a, connection, id);
        send(&mut a, "İlk mesajım");
        write_in(&mut a, "sonraki");
        let b = again(a, &home);
        let t = b.tabs.iter().find(|t| t.chat.connection == connection);
        let t = t.unwrap();
        assert_eq!(waiting(t), ["İlk mesajım"]);
        assert_eq!(t.draft.text(), "sonraki");
        assert!(t.error.contains("yanıtsız kaldı"), "{}", t.error);
    }
    // A program writes its own log as soon as the chat has a name, and an
    // answer means that the message stands there.
    for (connection, name, fine) in [
        (Connection::Codex, "kargo", false),
        (Connection::Anthropic, "sohbet", true),
    ] {
        let (mut a, _) = App::new();
        open(&mut a, connection, "");
        send(&mut a, "İlk mesajım");
        assert_eq!(said(&a), Some("İlk mesajım"));
        reached(&mut a);
        done(&mut a, name, fine);
        assert_eq!(said(&a), None, "{name}");
    }
}
#[test]
fn a_message_that_waited_for_the_quota_is_in_the_box_of_the_next_run() {
    let (mut a, _) = App::new();
    open(&mut a, Connection::Codex, "");
    send(&mut a, "İlk mesajım");
    reached(&mut a);
    done(&mut a, "kargo", false);
    assert_eq!(said(&a), None);
    let last = a
        .current()
        .docs
        .last()
        .unwrap()
        .attempt
        .as_ref()
        .unwrap()
        .id;
    a.tab().due = Some(crate::renewed::Due::of(last));
    assert_eq!(said(&a), Some("İlk mesajım"));
}
#[test]
fn a_message_that_nobody_answered_is_kept_in_a_chat_with_a_name() {
    // Another Ortak holds the chat, nobody is signed in, or the program is
    // gone: then no log has it either.
    for ends in [true, false] {
        let home = Home::new("refused");
        let mut a = start(&home);
        open(&mut a, Connection::Codex, "kargo");
        send(&mut a, "Uzun uzun yazdığım soru");
        if ends {
            done(&mut a, "kargo", false)
        }
        let a = again(a, &home);
        let t = a.current();
        assert_eq!(t.chat.id.as_deref(), Some("kargo"));
        assert_eq!(t.draft.text(), "Uzun uzun yazdığım soru", "{ends}");
        assert!(t.error.contains("yanıtsız kaldı") && !t.error.contains("listeye bak"));
        // From now on it is a draft like any other.
        let a = again(a, &home);
        assert_eq!(a.current().draft.text(), "Uzun uzun yazdığım soru");
        assert!(a.current().error.is_empty());
    }
}
#[test]
fn a_message_that_the_assistant_has_is_not_kept_twice() {
    let home = Home::new("reached");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    send(&mut a, "Uzun uzun yazdığım soru");
    rest(&mut a);
    assert!(file(&home).contains("yazdığım soru"));
    // The log has it from now on, and an end without a word may come any time.
    a.keep.pause = Pause::default();
    reached(&mut a);
    assert!(a.keep.pause.since.is_some());
    rest(&mut a);
    assert!(!file(&home).contains("yazdığım soru"));
    // Everything that is told later changes nothing here.
    a.keep.pause = Pause::default();
    reached(&mut a);
    tell(&mut a, Output::Delta("Bakıyorum".into()));
    assert!(a.keep.pause.since.is_none());
    done(&mut a, "kargo", false);
    assert_eq!(said(&a), None);
}
#[test]
fn an_edit_that_is_open_counts_and_an_empty_one_does_not() {
    let (mut a, _) = App::new();
    queue(&mut a, &["bir", "iki"]);
    let id = a.current().followups.queue.rows()[1].id;
    let mut edit = |text: &str| {
        a.tab().followups.editing = Some((id, Content::with_text(text)));
        words(a.current(), None).queue
    };
    assert_eq!(edit("iki buçuk"), ["bir".into(), "iki buçuk".into()]);
    assert_eq!(edit("  "), ["bir".into(), "iki".into()]);
}
#[test]
fn a_photo_only_queue_edit_recovers_its_caption_instead_of_the_erased_text() {
    let (mut a, _) = App::new();
    queue(&mut a, &["eski talimat"]);
    let path = std::env::temp_dir().join("resim.png");
    let f = &mut a.tab().followups;
    f.editing = Some((1, Content::new()));
    f.edit_pictures = pictures::kept(vec![path.clone()]);
    let caption = pictures::caption(&f.edit_pictures);
    let saved = words(a.current(), None);
    assert_eq!(saved.queue[0].text, caption);
    assert_eq!(saved.queue[0].pictures, [path]);
    let f = &mut a.tab().followups;
    let original = std::env::temp_dir().join("original.png");
    f.insert_pictures(1, pictures::kept(vec![original.clone()]));
    f.edit_pictures.clear();
    let saved = words(a.current(), None);
    assert_eq!(saved.queue[0].text, "eski talimat");
    assert_eq!(saved.queue[0].pictures, [original]);
}

#[test]
fn the_switch_takes_everything_away_and_starts_again() {
    let home = Home::new("switch");
    let mut a = start(&home);
    write_in(&mut a, "taslak");
    rest(&mut a);
    assert_eq!(home.files(), ["desktop-keep.json"]);
    a.prefs.resume = false;
    let gone = a.keep_switched();
    run(&mut a, gone, |msg| matches!(msg, Msg::Keep(_)));
    assert!(home.files().is_empty() && a.toast.is_none());
    write_in(&mut a, "başka");
    rest(&mut a);
    a.keep_last()();
    assert!(home.files().is_empty());
    a.keep.over = false;
    a.prefs.resume = true;
    let back = a.keep_switched();
    run(&mut a, back, |msg| matches!(msg, Msg::Keep(_)));
    assert!(file(&home).contains("başka"));
}

#[test]
fn save_order_a_late_clear_cannot_erase_drafts_saved_after_reenabling_resume() {
    let home = Home::new("resume-reenabled");
    let mut a = start(&home);
    write_in(&mut a, "önce");
    rest(&mut a);
    a.prefs.resume = false;
    let clear = a.keep_switched();
    a.prefs.resume = true;
    write_in(&mut a, "sonra");
    let save = a.keep_switched();
    run(&mut a, save, |msg| matches!(msg, Msg::Keep(_)));
    assert!(file(&home).contains("sonra"));
    run(&mut a, clear, |msg| matches!(msg, Msg::Keep(_)));
    drop(a);
    assert_eq!(start(&home).current().draft.text(), "sonra");
}

#[test]
fn save_order_quitting_preserves_a_scheduled_but_unwritten_snapshot() {
    let home = Home::new("quit-before-save");
    let mut a = start(&home);
    write_in(&mut a, "önce");
    rest(&mut a);
    write_in(&mut a, "sonra");
    let pending = a.save_kept();
    assert!(file(&home).contains("önce"));
    a.keep_last()();
    // The runtime shuts down without polling the older task.
    drop(pending);
    drop(a);
    assert_eq!(start(&home).current().draft.text(), "sonra");
}

#[test]
fn save_order_quitting_finishes_a_pending_clear() {
    let home = Home::new("quit-before-clear");
    let mut a = start(&home);
    write_in(&mut a, "silinmeli");
    rest(&mut a);
    a.prefs.resume = false;
    let pending = a.keep_switched();
    assert!(file(&home).contains("silinmeli"));
    a.keep_last()();
    drop(pending);
    drop(a);
    assert!(home.files().is_empty());
}
#[test]
fn save_order_quitting_retries_a_clear_that_previously_failed() {
    let home = Home::new("quit-retry-clear");
    let mut a = start(&home);
    write_in(&mut a, "silinmeli");
    rest(&mut a);
    let path = home.0.join("desktop-keep.json");
    let blocked = home.0.join("paused");
    std::fs::rename(&path, &blocked).unwrap();
    std::fs::create_dir(&path).unwrap();
    a.prefs.resume = false;
    let clear = a.keep_switched();
    run(&mut a, clear, |msg| matches!(msg, Msg::Keep(_)));
    assert!(a.toast.is_some());
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(blocked, &path).unwrap();
    assert!(file(&home).contains("silinmeli"));
    a.keep_last()();
    assert!(home.files().is_empty());
}
#[test]
fn an_ortak_that_keeps_nothing_starts_with_a_new_chat() {
    let home = Home::new("off");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    write_in(&mut a, "taslak");
    rest(&mut a);
    drop(a);
    let a = start_with(&home, false);
    assert_eq!((a.tabs.len(), a.current().id), (1, 1));
    assert!(a.current().draft.is_empty() && home.files().is_empty());
}
#[test]
fn a_file_that_cannot_be_read_is_told_and_kept() {
    let home = Home::new("damaged");
    let mut a = start(&home);
    write_in(&mut a, "taslak");
    rest(&mut a);
    drop(a);
    std::fs::write(home.0.join("desktop-keep.json"), "{\"version\":1,").unwrap();
    let mut a = start(&home);
    assert_eq!(a.tabs.len(), 1);
    let toast = format!("{:?}", a.toast);
    assert!(toast.contains("kenara ayrıldı") && toast.contains("Klasörü göster"));
    write_in(&mut a, "yenisi");
    rest(&mut a);
    let files = home.files();
    assert!(files.len() == 2 && files[0].starts_with("desktop-keep-aside-"));
    assert!(file(&home).contains("yenisi"));
}
#[test]
fn two_windows_keep_their_own_words_and_the_next_one_gets_both() {
    let home = Home::new("two");
    let mut a = start(&home);
    write_in(&mut a, "birinci pencere");
    rest(&mut a);
    let mut b = start(&home);
    // The chats of the first window are open there.
    assert!(b.tabs.len() == 1 && b.current().draft.is_empty());
    write_in(&mut b, "ikinci pencere");
    rest(&mut b);
    write_in(&mut a, "birinci pencere, devamı");
    rest(&mut a);
    drop(a);
    drop(b);
    let mut all = texts(&start(&home));
    all.sort();
    assert_eq!(all, ["birinci pencere, devamı", "ikinci pencere"]);
}
#[test]
fn a_disk_that_takes_nothing_is_told_once() {
    let home = Home::new("full");
    let mut a = start(&home);
    let fail = |a: &mut App| {
        a.toast = None;
        let _ = a.update(Event::Written(a.keep.ticket, Err("Disk dolu".into())).into());
        a.toast.is_some()
    };
    assert!(fail(&mut a) && !fail(&mut a));
    assert_eq!(a.keep.trouble, "Disk dolu");
    // It is tried again, and what went well may be told of anew.
    assert!(a.keep.written.is_none());
    let _ = a.update(Event::Written(a.keep.ticket, Ok(())).into());
    assert!(a.keep.trouble.is_empty() && fail(&mut a));
}
#[test]
fn an_ortak_that_can_keep_nothing_says_so_at_once() {
    let begin = |resume: bool, trouble: &str| {
        let (mut a, _) = App::new();
        a.prefs.resume = resume;
        let (found, trouble) = (None, trouble.into());
        let _ = a.keep_from(Start {
            found,
            trouble,
            ..Start::default()
        });
        format!("{:?}", a.toast)
    };
    assert!(begin(true, "Diskte yer kalmadı.").contains("Taslakların kaydedilemiyor"));
    // Nobody expects it, or nothing went wrong.
    assert_eq!(begin(false, "Diskte yer kalmadı."), "None");
    assert_eq!(begin(true, ""), "None");
}
#[test]
fn the_end_saves_what_came_last() {
    let home = Home::new("end");
    let mut a = start(&home);
    write_in(&mut a, "taslak");
    let last = a.keep_last();
    last();
    assert!(file(&home).contains("taslak"));
}
#[test]
fn a_turn_that_is_stopped_at_the_end_has_the_last_word() {
    let home = Home::new("stopped");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "");
    send(&mut a, "İlk mesajım");
    // The turn runs, so the first wish is only asked about.
    for _ in 0..2 {
        let _ = a.update(Msg::Quit);
    }
    assert!(a.keep.over);
    // The program was stopped and tells the name of the chat only now. Its
    // own log holds the message, so it is not kept a second time.
    reached(&mut a);
    done(&mut a, "kargo", false);
    let more = a.keep_route(&Msg::Closed).expect("one more state to write");
    run(&mut a, more, |_| false);
    assert!(file(&home).contains("kargo") && !file(&home).contains("İlk mesajım"));
    write_in(&mut a, "çok geç");
    assert!(a.keep_route(&Msg::Closed).is_none(), "it never ends");
}
#[test]
fn a_message_with_an_earlier_chat_that_came_back_is_kept_once() {
    let home = Home::new("talk-once");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "");
    a.tab().chat.id = None;
    let head = huddlemux_core::handoff::headed("Kota", "Codex");
    let raw = format!("Bak\n\n{head}\nKullanıcı · \"Soru\"");
    send(&mut a, &raw);
    let mut chat = chat(Connection::Codex, "x");
    chat.id = None;
    tell(&mut a, Output::Done(Box::new(chat), Err("Yok".into())));
    write_in(&mut a, "");
    a.tab().take_back(&raw);
    assert!(!a.current().along.is_empty());
    let a = again(a, &home);
    let t = a.current();
    assert_eq!(t.draft.text().trim_end(), "Bak");
    assert!(waiting(t).is_empty() && !t.along.is_empty());
}

#[test]
fn a_late_ssh_receipt_updates_the_recovery_draft_once() {
    let (mut a, _) = App::new();
    a.far("Ofis", "/srv/proje".into());
    let t = a.tab();
    t.on_way("İlet".into(), None);
    let (id, turn, space) = (t.id, t.turn, t.ssh.as_ref().unwrap().space.clone());
    let poll = |turn, status: &str| {
        let reply = serde_json::json!({"steering":status,"reply":{"active":true}});
        Msg::Ssh(Arc::new(Ui::Result(
            0,
            space.clone(),
            id,
            turn,
            Op::Poll,
            Ok((1, reply)),
        )))
    };
    assert!(!a.keep_watch(&poll(turn, "")).touched);
    assert!(!a.keep_watch(&poll(turn + 1, "accepted")).touched);
    assert!(a.keep_watch(&poll(turn, "accepted")).touched);
    assert!(a.keep_watch(&poll(turn, "unknown")).touched);
    let text = a.tab().followups.direction.take().unwrap();
    a.tab().steered(text);
    assert!(!a.keep_watch(&poll(turn, "accepted")).touched);
}

#[test]
fn audit_oversize_queue_edit() {
    let (mut a, _) = App::new();
    queue(&mut a, &["original"]);
    let f = &mut a.tab().followups;
    let id = f.queue.rows()[0].id;
    let path = std::env::temp_dir().join("initial.png");
    f.insert_pictures(id, pictures::kept(vec![path.clone()]));
    f.editing = Some((id, Content::with_text(&"x".repeat(96 * 1024 + 1))));
    let saved = words(a.current(), None);
    assert_eq!(saved.queue.len(), 1);
    assert_eq!(saved.queue[0].text, "original");
    assert_eq!(saved.queue[0].pictures, [path]);
    assert!(saved.cut);
}

#[test]
fn audit_queue_restart() {
    for n in [8, 96 * 1024 + 1] {
        let home = Home::new(&format!("audit-queue-{n}"));
        let mut a = start(&home);
        open(&mut a, Connection::Codex, "audit");
        write_in(&mut a, "keep the tab");
        queue(&mut a, &["original"]);
        let f = &mut a.tab().followups;
        let id = f.queue.rows()[0].id;
        f.editing = Some((id, Content::with_text(&"x".repeat(n))));
        let a = again(a, &home);
        assert_eq!(
            waiting(a.current()),
            [if n == 8 { "xxxxxxxx" } else { "original" }],
            "edit bytes={n}"
        );
    }
}
