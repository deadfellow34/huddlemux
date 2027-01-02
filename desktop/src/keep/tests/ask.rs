//! The question before something is stopped, used the way a person uses it.
use super::*;
use crate::{
    keep::ask::{Again, First, Wish},
    palette::{Level, Move},
    shortcuts::Do,
    sidebar::act::{Act, Which},
    testing::Window,
};
use iced::{
    Rectangle,
    advanced::widget::{
        Operation,
        operation::{Focusable, Outcome},
    },
    keyboard::{Modifiers, key::Named},
};

/// Two chats: "Kargo takibi" works, and an empty one is in view.
fn working() -> (App, u64) {
    let (mut a, _) = App::new();
    let id = open(&mut a, Connection::Claude, "kargo");
    a.tab().title = "Kargo takibi".into();
    send(&mut a, "Başla");
    a.active = 0;
    look(&mut a);
    (a, id)
}
fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|t| t.contains(words))
}
fn there(a: &App, id: u64) -> bool {
    a.tabs.iter().any(|t| t.id == id)
}
/// Whether the end has begun.
fn ends(a: &App) -> bool {
    a.keep.over
}
/// Clicks a button of the question, after a look at it.
fn click(w: &mut Window, a: &mut App, button: &str) {
    a.keep.asked = None;
    w.settle_on(a, button)
}
fn key(a: &mut App, msg: Msg) {
    let _ = a.update(Msg::Shortcut(Box::new(msg)));
}

#[test]
fn a_chat_that_works_is_not_closed_without_a_yes() {
    let (mut a, id) = working();
    let mut w = Window::new();
    let _ = a.update(Msg::Close(id));
    assert!(there(&a, id) && a.asks_stop());
    let texts = w.texts(&a);
    for words in [
        "Sohbet kapatılsın mı?",
        "Kargo takibi",
        "Çalışıyor",
        "yarım kalır",
    ] {
        assert!(has(&texts, words), "{words}: {texts:?}");
    }
    // Three ways to say no.
    click(&mut w, &mut a, "Vazgeç");
    assert!(there(&a, id) && !a.asks_stop());
    let _ = a.update(Msg::Close(id));
    key(&mut a, Msg::Escape);
    assert!(there(&a, id) && !a.asks_stop());
    let _ = a.update(Msg::Close(id));
    a.ask_answer(false);
    assert!(there(&a, id) && a.tabs.iter().any(|t| t.busy));
    let _ = a.update(Msg::Close(id));
    click(&mut w, &mut a, "Durdur ve kapat");
    assert!(!there(&a, id) && !a.asks_stop());
    // The answer was for this chat only.
    let id = open(&mut a, Connection::Codex, "rapor");
    send(&mut a, "Başla");
    let _ = a.update(Msg::Close(id));
    assert!(there(&a, id));
}
#[test]
fn a_chat_that_rests_is_closed_at_once() {
    let (mut a, _) = App::new();
    let id = open(&mut a, Connection::Codex, "kargo");
    write_in(&mut a, "taslak");
    key(&mut a, Msg::Do(Do::CloseChat));
    assert!(!there(&a, id) && !a.asks_stop());
}
#[test]
fn sub_agents_that_go_on_are_named() {
    use huddlemux_core::{agents::Agent, json};
    let (mut a, _) = App::new();
    let id = open(&mut a, Connection::Claude, "kargo");
    send(&mut a, "Başla");
    done(&mut a, "kargo", true);
    let agent = |status: &str| {
        let row = format!(r#"{{"number":1,"status":"{status}","ms":10}}"#);
        Agent::decode(&json::parse(row.as_bytes()).unwrap()).unwrap()
    };
    let rows = vec![agent("Çalışıyor"), agent("Tamamlandı")];
    a.tab()
        .docs
        .last_mut()
        .unwrap()
        .attempt
        .as_mut()
        .unwrap()
        .agents = rows;
    // Without a worker the list only tells how it was.
    assert!(!a.current().works());
    let worker = crate::worker::Handle::start(
        &crate::worker::Bus::new(),
        id,
        std::env::temp_dir(),
        a.records.clone(),
    );
    a.tab().worker = Some(worker);
    assert!(a.current().works());
    let _ = a.update(Msg::Close(id));
    let texts = Window::new().texts(&a);
    assert!(has(&texts, "Alt ajan çalışıyor") && has(&texts, "Alt ajanların işi"));
    // They come to their end, and the chat is closed as it was wished.
    a.tab()
        .docs
        .last_mut()
        .unwrap()
        .attempt
        .as_mut()
        .unwrap()
        .agents = Vec::new();
    look(&mut a);
    assert!(!there(&a, id));
}
#[test]
fn a_turn_that_ends_lets_the_wish_through() {
    let (mut a, id) = working();
    a.active = 1;
    let _ = a.update(Msg::Close(0));
    assert_eq!(a.keep.wish, Some(Wish::Close(id)));
    done(&mut a, "kargo", true);
    assert!(!there(&a, id) && !a.asks_stop());
    // What waits is sent then, so the chat works again.
    let (mut a, id) = working();
    a.active = 1;
    queue(&mut a, &["sonraki"]);
    let _ = a.update(Msg::Close(0));
    a.tab().followups.queue.pause();
    let t = a.tab();
    (t.busy, t.followups.queue.paused) = (true, true);
    look(&mut a);
    assert!(there(&a, id) && a.asks_stop());
    // The chat has left in another way: nothing is left to ask.
    a.tabs.retain(|t| t.id != id);
    a.active = 0;
    look(&mut a);
    assert!(!a.asks_stop());
}
#[test]
fn putting_a_chat_away_asks_before_anything_is_put_away() {
    let (mut a, id) = working();
    a.active = 1;
    let which = Which {
        tab: Some(id),
        row: None,
    };
    let away = |a: &App| a.notes.away("Claude Code:kargo", 0);
    assert_eq!(a.key_of(which).as_deref(), Some("Claude Code:kargo"));
    let _ = a.update(Act::PutAway(which).into());
    assert!(there(&a, id) && !away(&a) && a.toast.is_none());
    let texts = Window::new().texts(&a);
    assert!(has(&texts, "Sohbet arşivlensin mi?") && has(&texts, "Durdur ve arşivle"));
    a.ask_answer(false);
    assert!(there(&a, id) && !away(&a));
    let _ = a.update(Act::PutAway(which).into());
    a.ask_answer(true);
    assert!(!there(&a, id) && away(&a) && a.toast.is_some());
}
#[test]
fn the_words_of_a_stopped_chat_are_kept() {
    let (mut a, id) = working();
    a.active = 1;
    write_in(&mut a, "sıradaki sorum");
    let _ = a.update(Msg::Close(id));
    let texts = Window::new().texts(&a);
    assert!(has(&texts, "yeniden açınca geri gelir"), "{texts:?}");
    a.ask_answer(true);
    assert_eq!(a.keep.shelf[0].words.text, "sıradaki sorum");
    // One on its way into the answer may never have been read.
    let (mut a, id) = working();
    a.active = 1;
    a.tab().on_way("kısa tut".into(), None);
    write_in(&mut a, "sonra özetle");
    let _ = a.update(Msg::Close(id));
    a.ask_answer(true);
    assert_eq!(a.keep.shelf[0].words.text, "kısa tut\n\nsonra özetle");
    // The first message of a chat has no other home than the chat itself.
    let id = open(&mut a, Connection::Codex, "");
    send(&mut a, "İlk mesajım");
    let _ = a.update(Msg::Close(id));
    a.ask_answer(true);
    assert!(!there(&a, id));
    let _ = a.update(Event::Back(id).into());
    let t = a.current();
    assert!(t.id == id && !t.busy && t.docs[0].raw == "İlk mesajım");
}

#[test]
fn ortak_ends_at_once_when_nothing_runs() {
    let (mut a, _) = App::new();
    write_in(&mut a, "taslak");
    let _ = a.update(Msg::Quit);
    assert!(ends(&a));
}
#[test]
fn ortak_names_what_runs_before_it_ends() {
    let (mut a, _) = working();
    a.list.active = 2;
    let _ = a.update(Msg::Quit);
    let mut w = Window::new();
    let texts = w.texts(&a);
    for words in [
        "Huddlemux kapatılsın mı?",
        "Kargo takibi",
        "2 arka plan görevi",
    ] {
        assert!(has(&texts, words), "{words}: {texts:?}");
    }
    // Nothing is saved here, so nothing is promised.
    assert!(!has(&texts, "geri gelir"));
    click(&mut w, &mut a, "Vazgeç");
    assert!(!ends(&a) && !a.asks_stop() && a.tabs.iter().any(|t| t.busy));
    let _ = a.update(Msg::Quit);
    click(&mut w, &mut a, "Durdur ve çık");
    assert!(ends(&a));
}
#[test]
fn a_second_wish_to_end_is_not_held_up() {
    let (mut a, _) = working();
    let _ = a.update(Msg::Quit);
    assert!(!ends(&a));
    let _ = a.update(Msg::Quit);
    assert!(ends(&a));
    // The question about a chat is another one.
    let (mut a, id) = working();
    let _ = a.update(Msg::Close(id));
    let _ = a.update(Msg::Quit);
    assert!(!ends(&a) && a.keep.wish == Some(Wish::Quit));
    let _ = a.update(Msg::Quit);
    assert!(ends(&a));
}
#[test]
fn a_double_click_on_the_cross_is_one_wish() {
    let now = Instant::now();
    let after = |ms| now + Duration::from_millis(ms);
    let (mut a, _) = working();
    for ms in [0, 90, 250, 480] {
        let _ = a.leave(after(ms));
        assert!(a.asks_stop() && !ends(&a), "{ms}");
    }
    // Whoever insists after a look at the question is not held up.
    let _ = a.leave(after(1500));
    assert!(ends(&a));
    // A key that is held down says it again and again.
    let (mut a, _) = working();
    let _ = a.leave(now);
    for ms in (700..4000).step_by(35) {
        let _ = a.leave(after(ms));
        assert!(!ends(&a), "{ms}");
    }
    let _ = a.leave(after(4500));
    assert!(ends(&a));
    // A no in between makes it a new wish.
    let (mut a, _) = working();
    let _ = a.leave(now);
    key(&mut a, Msg::Escape);
    let _ = a.leave(after(300));
    assert!(a.asks_stop());
    // Nothing is held up when nothing runs.
    let (mut a, _) = App::new();
    let _ = a.leave(now);
    assert!(ends(&a));
}
#[test]
fn a_double_click_on_the_cross_does_not_end_a_share() {
    let now = Instant::now();
    let after = |ms| now + Duration::from_millis(ms);
    let (mut a, _) = App::new();
    open(&mut a, Connection::Codex, "kargo");
    a.share_open();
    for ms in [0, 200, 400] {
        let _ = a.leave(after(ms));
        assert!(a.asks_stop() && !ends(&a), "{ms}");
    }
    let _ = a.leave(after(2000));
    assert!(ends(&a));
}
#[test]
fn a_click_that_was_on_its_way_is_no_answer() {
    let (mut a, id) = working();
    for yes in [true, false] {
        let _ = a.update(Msg::Close(id));
        let _ = a.update(Event::Answer(yes).into());
        assert!(there(&a, id) && a.asks_stop());
    }
    // A key says what it means.
    key(&mut a, Msg::Escape);
    assert!(!a.asks_stop());
    let _ = a.update(Msg::Close(id));
    a.ask_answer(true);
    assert!(!there(&a, id));
}
#[test]
fn ortak_ends_when_the_last_thing_has_stopped() {
    let (mut a, _) = working();
    a.list.active = 1;
    let _ = a.update(Msg::Quit);
    a.active = 1;
    done(&mut a, "kargo", true);
    assert!(!ends(&a), "a task still runs");
    a.list.active = 0;
    look(&mut a);
    assert!(ends(&a));
}
#[test]
fn a_share_is_part_of_the_same_question() {
    let (mut a, _) = working();
    let mut w = Window::new();
    a.share_open();
    let page = a.page;
    let _ = a.update(Msg::Quit);
    let texts = w.texts(&a);
    for words in ["Kargo takibi", "Paylaşım", "yarım kalır", "erişimi kesilir"] {
        assert!(has(&texts, words), "{words}: {texts:?}");
    }
    assert!(has(&texts, "Durdur ve çık") && a.page == page);
    // Staying means that the share stays too.
    key(&mut a, Msg::Escape);
    assert!(!a.asks_stop() && a.remote.hosted());
    // When the work is over only the share is left to be named.
    let _ = a.update(Msg::Quit);
    a.active = 1;
    done(&mut a, "kargo", true);
    assert!(a.asks_stop() && !ends(&a), "the share still runs");
    assert!(has(&w.texts(&a), "Paylaşımı durdur ve çık"));
    click(&mut w, &mut a, "Paylaşımı durdur ve çık");
    assert!(ends(&a));
}
#[test]
fn the_keys_belong_to_the_question() {
    let (mut a, id) = working();
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    w.focus(&a);
    let _ = a.update(Msg::Close(id));
    // Letters do not reach the message box behind it.
    for msg in w.press(&a, "a", Modifiers::empty()) {
        let _ = a.update(msg);
    }
    let _ = a.update(Msg::TypeOn("b".into()));
    let tabs = a.tabs.len();
    for msg in [Msg::Do(Do::NewChat), Msg::Do(Do::CloseChat), Msg::Nth(1)] {
        key(&mut a, msg)
    }
    let _ = a.update(Msg::MenuEnter);
    a.held = true;
    let _ = a.update(Msg::Dropped(vec!["/tmp/a.txt".into()]));
    assert!(!a.held && !a.takes_files());
    assert!(a.current().draft.is_empty() && a.tabs.len() == tabs && a.active == 0);
    assert!(a.asks_stop() && !has(&w.texts(&a), "Yeni sohbet"));
    // The first button is the harmless one, the second the other.
    let enter = |w: &mut Window, a: &App| w.key(a, Named::Enter, Modifiers::empty());
    w.operate::<()>(&a, &mut First::default());
    assert!(enter(&mut w, &a).iter().any(says(false)));
    w.next(&a);
    assert!(enter(&mut w, &a).iter().any(says(true)));
    // Another question begins with the harmless one again.
    let _ = a.update(Msg::Quit);
    w.operate::<()>(&a, &mut First::default());
    assert!(enter(&mut w, &a).iter().any(says(false)));
}
/// Does what a task asks of the window itself.
fn carry(w: &mut Window, a: &App, task: Task<Msg>) {
    use iced::futures::{FutureExt, StreamExt};
    use iced_runtime::{Action, task::into_stream};
    let mut stream = into_stream(task).expect("a task with something to do");
    while let Some(Some(action)) = stream.next().now_or_never() {
        let Action::Widget(mut op) = action else {
            continue;
        };
        loop {
            w.operate(a, op.as_mut());
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => break,
            }
        }
    }
}
#[test]
fn a_no_leaves_the_keyboard_where_it_was() {
    let (mut a, _) = working();
    let mut w = Window::new();
    let stay = |w: &mut Window, a: &mut App| {
        let _ = a.update(Msg::Quit);
        assert!(a.asks_stop());
        w.texts(a);
        let task = a.answered(false);
        carry(w, a, task)
    };
    // Nobody has it, so what is typed goes into the message.
    w.texts(&a);
    assert!(!w.focused(&a));
    stay(&mut w, &mut a);
    assert!(w.focused(&a));
    stay(&mut w, &mut a);
    assert!(w.focused(&a));
    // A field that stands over the page.
    let _ = a.update(Move::Open(Level::All, String::new()).into());
    w.next(&a);
    stay(&mut w, &mut a);
    let told = w.press(&a, "k", Modifiers::empty());
    let typed = |msg: &Msg| matches!(msg, Msg::Palette(Move::Typed(words)) if words == "k");
    assert!(told.iter().any(typed), "{told:?}");
}
#[test]
fn only_the_field_with_the_keyboard_gets_it_anew() {
    /// How often it was given to this one.
    struct Field(Option<u8>);
    impl Focusable for Field {
        fn is_focused(&self) -> bool {
            self.0.is_some()
        }
        fn focus(&mut self) {
            self.0 = Some(self.0.unwrap_or(0) + 1)
        }
        fn unfocus(&mut self) {
            self.0 = None
        }
    }
    let (mut op, mut fields) = (Again::default(), [Field(None), Field(Some(1))]);
    for field in &mut fields {
        Operation::<()>::focusable(&mut op, None, Rectangle::default(), field)
    }
    assert_eq!(fields.map(|f| f.0), [None, Some(2)]);
}
fn says(yes: bool) -> impl Fn(&Msg) -> bool {
    move |msg| matches!(msg, Msg::Keep(Event::Answer(said)) if *said == yes)
}
#[test]
fn a_message_that_came_meanwhile_is_not_lost() {
    let (mut a, id) = working();
    let _ = a.toast(Toast::new("Sohbet arşivlendi."));
    let _ = a.update(Msg::Close(id));
    look(&mut a);
    a.expire_toast(Instant::now() + Duration::from_secs(3600));
    assert!(a.toast.is_some());
    assert!(!has(&Window::new().texts(&a), "Sohbet arşivlendi."));
    a.ask_answer(false);
    assert!(has(&Window::new().texts(&a), "Sohbet arşivlendi."));
    a.expire_toast(Instant::now() + Duration::from_secs(3600));
    assert!(a.toast.is_none());
}
#[test]
fn a_note_of_the_system_leads_away_from_the_question() {
    let (mut a, id) = working();
    let _ = a.update(Msg::Quit);
    let _ = a.update(Msg::Alerted(id));
    assert!(!a.asks_stop() && !ends(&a) && a.current().id == id);
    // Its field and its buttons say the same.
    let _ = a.update(Msg::Quit);
    let words = crate::notify::Act::Reply("Devam et".into());
    let _ = a.update(Msg::Noted(crate::notify::Click {
        chat: id,
        about: (0, 0),
        act: words,
    }));
    assert!(!a.asks_stop() && !ends(&a));
}
#[test]
fn work_on_another_computer_is_stopped_there_first() {
    let (mut a, _) = App::new();
    a.far("Ofis", "/srv/proje".into());
    a.tab().title = "Uzak iş".into();
    a.tab().chat.id = Some("uzak".into());
    send(&mut a, "Başla");
    write_in(&mut a, "sonraki");
    let id = a.current().id;
    let _ = a.update(Msg::Close(0));
    let texts = Window::new().texts(&a);
    assert!(has(&texts, "Uzak iş") && has(&texts, "O bilgisayarda çalışan iş durur"));
    let view = (a.active, a.page);
    a.ask_answer(true);
    let t = a.current();
    assert!(there(&a, id) && t.cancelled && (a.active, a.page) == view);
    // The other computer has stopped.
    a.tab().busy = false;
    look(&mut a);
    assert!(!there(&a, id) && a.keep.ending.is_empty());
    assert_eq!(a.keep.shelf[0].words.text, "sonraki");
    // What runs in a terminal there does not end with this window.
    let id = a.current().id;
    let t = a.tab();
    t.ssh.as_mut().unwrap().terminal = "tty1".into();
    t.busy = true;
    assert!(there(&a, id) && !a.runs());
    // Neither does an answer that needs no connection, once that computer has the message.
    let s = a.tab().ssh.as_mut().unwrap();
    s.terminal.clear();
    s.runs_alone();
    assert!(a.runs(), "the message is on its way");
    a.tab().ssh.as_mut().unwrap().arrived();
    assert!(
        !a.runs() && a.current().works(),
        "closing the chat still stops it"
    );
}
#[test]
fn work_on_another_computer_is_stopped_before_its_chat_is_put_away() {
    let (mut a, _) = App::new();
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.id = Some("uzak".into());
    send(&mut a, "Başla");
    let id = a.current().id;
    let which = Which {
        tab: Some(id),
        row: None,
    };
    let key = a.label_key(which).unwrap();
    let _ = a.update(Act::PutAway(which).into());
    a.ask_answer(true);
    assert!(there(&a, id) && a.current().cancelled && a.toast.is_none());
    a.tab().busy = false;
    look(&mut a);
    assert!(!there(&a, id) && a.keep.ending.is_empty());
    assert!(a.notes.away(&key, 0) && a.toast.is_some());
}
#[test]
fn a_setup_that_asks_twice_gets_no_yes_by_that() {
    let (mut a, _) = working();
    let _ = a.setup_asks();
    assert!(a.asks_stop() && !ends(&a));
    // It tries again after a minute, and nobody has answered yet.
    a.look_long();
    let _ = a.setup_asks();
    assert!(a.asks_stop() && !ends(&a));
    a.ask_answer(false);
    assert!(!a.asks_stop() && !a.keep.leaves);
}
#[test]
fn a_setup_does_not_take_words_that_are_not_kept() {
    let (mut a, _) = App::new();
    a.prefs.resume = false;
    a.tab().draft = iced::widget::text_editor::Content::with_text("yarım söz");
    let _ = a.setup_asks();
    assert!(a.asks_stop() && !ends(&a));
    let mut w = Window::new();
    assert!(has(&w.texts(&a), "göndermediğin yazılar silinir"));
    a.ask_answer(false);
    // Whoever ends it knows that.
    let _ = a.update(Msg::Quit);
    assert!(!a.asks_stop());
}
#[test]
fn a_setup_waits_for_a_message_held_behind_a_terminal_answer() {
    let log = crate::elsewhere::tests::Terminal::new();
    let mut a = App::new().0;
    a.prefs.resume = false;
    open(&mut a, Connection::Claude, "terminal");
    log.work(a.tab());
    write_in(&mut a, "sıradaki mesaj");
    let _ = a.update(Msg::Send);
    assert!(a.current().draft.is_empty() && a.current().held.is_some());
    assert!(!a.runs(), "the terminal runs independently");
    let _ = a.setup_asks();
    assert!(a.asks_stop() && !ends(&a));
    a.ask_answer(false);
    assert_eq!(
        a.current().held.as_ref().unwrap().message.text,
        "sıradaki mesaj"
    );
}
#[test]
fn a_setup_asks_when_the_last_draft_save_failed_and_retries_after_cancel() {
    let home = Home::new("update-save");
    let mut a = start(&home);
    let path = home.0.join("desktop-keep.json");
    std::fs::create_dir(&path).unwrap();
    write_in(&mut a, "son taslak");
    rest(&mut a);
    assert!(!a.keep.trouble.is_empty());
    a.toast = None; // The warning must be in the question itself.
    let _ = a.setup_asks();
    assert!(a.asks_stop() && !ends(&a));
    let words = Window::new().texts(&a);
    assert!(has(&words, UNSAVED));
    assert!(!has(&words, "sonraki açılışta geri gelir"));
    a.ask_answer(false);
    std::fs::remove_dir(path).unwrap();
    rest(&mut a);
    assert!(a.keep.trouble.is_empty() && file(&home).contains("son taslak"));
    let _ = a.setup_asks();
    assert!(!a.asks_stop() && ends(&a));
}
#[test]
fn a_setup_protects_unsaved_words_of_closed_chats_but_not_settings_alone() {
    for (resume, draft) in [(false, false), (false, true), (true, true)] {
        let home = Home::new("update-shelf");
        let mut a = start_with(&home, resume);
        let id = open(&mut a, Connection::Codex, "kargo");
        a.tab().agent_limit = std::num::NonZeroU8::new(3);
        if draft {
            write_in(&mut a, "kapalı sohbette");
        }
        let _ = a.update(Msg::Close(id));
        assert!(!there(&a, id) && a.current().draft.is_empty());
        assert_eq!(a.keep.shelf.len(), 1);
        assert_eq!(a.keep.shelf[0].words.is_empty(), !draft);
        if resume {
            std::fs::create_dir(home.0.join("desktop-keep.json")).unwrap();
            rest(&mut a);
            assert!(!a.keep.trouble.is_empty());
        }
        let _ = a.setup_asks();
        assert_eq!(a.asks_stop(), draft, "resume={resume}, draft={draft}");
        assert_eq!(ends(&a), !draft);
        if draft {
            a.ask_answer(false);
            open(&mut a, Connection::Codex, "kargo");
            assert_eq!(a.current().draft.text(), "kapalı sohbette");
        }
    }
}
#[test]
fn a_delayed_older_save_cannot_dismiss_the_setup_question_after_a_newer_failure() {
    let home = Home::new("update-old-save");
    let mut a = start(&home);
    write_in(&mut a, "ilk taslak");
    let first = a.save_kept();
    let older = a.keep.ticket;
    write_in(&mut a, "son taslak");
    let path = home.0.join("desktop-keep.json");
    std::fs::create_dir(&path).unwrap();
    rest(&mut a);
    let problem = a.keep.trouble.clone();
    assert!(!problem.is_empty());
    let _ = a.setup_asks();
    assert!(a.asks_stop() && !ends(&a));
    std::fs::remove_dir(path).unwrap();
    // Run only the old write. The question must not start a shutdown.
    let answer = std::cell::RefCell::new(None);
    run(&mut a, first, |msg| {
        if matches!(msg, Msg::Keep(_)) {
            answer.replace(Some(msg.clone()));
        }
        false
    });
    let answer = answer.into_inner().unwrap();
    assert!(matches!(&answer, Msg::Keep(Event::Written(ticket, Ok(()))) if *ticket == older));
    let _ = a.update(answer);
    assert_eq!(a.keep.trouble, problem);
    assert!(a.asks_stop() && !ends(&a));
    a.ask_answer(false);
    rest(&mut a);
    assert!(a.keep.trouble.is_empty() && file(&home).contains("son taslak"));
    // A late failure must not invalidate the new successful save, either.
    let _ = a.update(Event::Written(older, Err(problem)).into());
    assert!(a.keep.trouble.is_empty() && a.next_write().is_none());
}
