use super::*;
use crate::worker::{Output, Request};
use huddlemux_core::{chat::Chat, model::Provider, stream::Ask};

/// Two chats: 1 is open, 2 runs behind it.
pub(super) fn app() -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.tab().title = "Açık sohbet".into();
    let chat = Chat::new(Provider::Claude, None).unwrap();
    let mut t = Tab::new(2, chat, "Kargo takibi".into());
    t.turn = 4;
    t.busy = true;
    t.begin_attempt("Başla".into(), None);
    a.tabs.push(t);
    look(&mut a);
    a
}
/// Something happened, and the app looks at its chats.
pub(super) fn look(a: &mut App) {
    let _ = a.update(Msg::Release);
}
pub(super) fn away(a: &mut App) {
    let _ = a.update(Msg::Window(false));
}
pub(super) fn ask(a: &mut App, key: u64) {
    let ask = Ask::new("Komut", r#"{"command":"ls"}"#);
    a.tabs[1].pending.push(Request::of(2, 4, key, ask, None));
    look(a)
}
pub(super) fn done(a: &mut App, fine: bool) {
    let t = &mut a.tabs[1];
    if fine {
        t.apply_output(Output::Delta("Bitti.".into()))
    }
    let end = if fine { Ok(()) } else { Err("Olmadı".into()) };
    let chat = Box::new(t.chat.clone());
    t.apply_output(Output::Done(chat, end));
    look(a)
}
/// The notes that stand on the screen of the user.
fn notes(a: &App) -> Vec<(u64, Kind, &str)> {
    let notes = a.alerts.notes.values();
    notes.map(|n| (n.chat, n.kind, n.body.as_str())).collect()
}
fn line(a: &App) -> String {
    a.toast.as_ref().map_or(String::new(), |t| format!("{t:?}"))
}

#[test]
fn a_ready_answer_is_told_also_while_commands_go_on() {
    let mut a = app();
    away(&mut a);
    look(&mut a);
    a.tabs[1].worker = Some(crate::worker::Handle::idle().0);
    let build = huddlemux_core::chores::Chore::new("b1", "cargo build");
    a.tabs[1].left_running(vec![build]);
    done(&mut a, true);
    assert!(a.tabs[1].runs_jobs() && a.tabs[1].at_work());
    assert_eq!(notes(&a), [(2, Kind::Ready, "Yanıt hazır.")]);
}
#[test]
fn a_ready_answer_is_told_once_to_a_user_who_is_away() {
    let mut a = app();
    away(&mut a);
    look(&mut a);
    assert!(notes(&a).is_empty());
    done(&mut a, true);
    assert_eq!(notes(&a), [(2, Kind::Ready, "Yanıt hazır.")]);
    assert_eq!(a.alerts.notes[&2].title, "Kargo takibi");
    // Taken away by the user: nothing brings it back but another answer.
    a.alerts.notes.clear();
    look(&mut a);
    let _ = a.update(Msg::Window(true));
    away(&mut a);
    assert!(notes(&a).is_empty());
    let t = &mut a.tabs[1];
    (t.turn, t.busy) = (5, true);
    t.begin_attempt("Devam".into(), None);
    look(&mut a);
    done(&mut a, true);
    assert_eq!(notes(&a).len(), 1);
}

#[test]
fn opening_the_chat_takes_its_note_back() {
    let mut a = app();
    away(&mut a);
    done(&mut a, true);
    let _ = a.update(Msg::Window(true));
    assert_eq!(notes(&a).len(), 1);
    let _ = a.update(Msg::Focus(2));
    assert!(notes(&a).is_empty());
    // The same for a click, and for a chat that is closed.
    for close in [false, true] {
        let mut a = app();
        away(&mut a);
        ask(&mut a, 7);
        assert_eq!(notes(&a).len(), 1);
        let _ = a.update(Msg::Preferences(crate::app::SettingsTab::Chat));
        if close {
            let _ = a.update(Msg::Close(2));
            a.ask_answer(true);
        } else {
            let _ = a.update(Msg::Window(true));
            let _ = a.update(Msg::Alerted(2));
            assert_eq!((a.current().id, a.page), (2, Page::Chat));
        }
        assert!(notes(&a).is_empty());
        // One for a chat that is gone does no harm.
        let _ = a.update(Msg::Alerted(9));
    }
}

#[test]
fn every_request_is_told_and_an_answered_one_leaves() {
    let mut a = app();
    away(&mut a);
    ask(&mut a, 7);
    let said = "Claude izin bekliyor.";
    assert_eq!(notes(&a), [(2, Kind::Waiting, said)]);
    a.tabs[1].pending.clear();
    look(&mut a);
    assert!(notes(&a).is_empty());
    ask(&mut a, 8);
    assert_eq!(notes(&a).len(), 1);
}

#[test]
fn what_the_user_looks_at_is_not_told() {
    let mut a = app();
    let _ = a.update(Msg::Focus(2));
    ask(&mut a, 7);
    done(&mut a, true);
    assert!(notes(&a).is_empty() && line(&a).is_empty());
    // What was seen before the user left is no news either.
    let mut a = app();
    let _ = a.update(Msg::Focus(2));
    ask(&mut a, 7);
    away(&mut a);
    look(&mut a);
    assert!(notes(&a).is_empty());
    // The open chat fails while the user is in another window.
    a.tabs[1].pending.clear();
    done(&mut a, false);
    assert_eq!(notes(&a), [(2, Kind::Failed, "Yanıt tamamlanamadı.")]);
    let _ = a.update(Msg::Window(true));
    assert!(notes(&a).is_empty() && !a.current().unread);
}

#[test]
fn a_long_wait_reminds_once_even_on_the_active_tab() {
    let mut a = app();
    let _ = a.update(Msg::Focus(2));
    ask(&mut a, 7);
    a.tabs[1].pending[0].at = Instant::now() - std::time::Duration::from_secs(65);
    a.toast = None;
    look(&mut a);
    assert!(line(&a).contains("İsteği göster"));
    a.toast = None;
    look(&mut a);
    assert!(line(&a).is_empty());
}

#[test]
fn simultaneous_reminders_wait_for_the_window_and_for_each_other() {
    let mut a = app();
    ask(&mut a, 7);
    let t = a.tab();
    t.pending
        .push(Request::of(t.id, t.turn, 8, Ask::new("Komut", "ls"), None));
    for t in &mut a.tabs {
        t.pending[0].at = Instant::now() - std::time::Duration::from_secs(65);
    }
    a.toast = None;
    let _ = a.update(crate::mini::Act::Seen(false, None).into());
    assert!(a.is_mini());
    look(&mut a);
    assert!(a.alerts.reminded.is_empty());
    let _ = a.update(crate::mini::Act::Turn.into());
    look(&mut a);
    let first = line(&a);
    assert!(first.contains("İsteği göster"));
    look(&mut a);
    assert_eq!(first, line(&a));
    assert_eq!(a.alerts.reminded.len(), 1);
    a.toast = None;
    look(&mut a);
    assert_ne!(first, line(&a));
    assert_eq!(a.alerts.reminded.len(), 2);
}

#[test]
fn a_background_reminder_respects_muted_notifications_and_withdrawal() {
    for level in [Level::Off, Level::Needed] {
        let mut a = app();
        a.prefs.alerts = level;
        away(&mut a);
        ask(&mut a, 9);
        a.alerts.notes.clear();
        a.tabs[1].pending[0].at = Instant::now() - std::time::Duration::from_secs(70);
        look(&mut a);
        assert_eq!(a.alerts.notes.len(), usize::from(level != Level::Off));
        a.tabs[1].pending.clear();
        look(&mut a);
        assert!(a.alerts.notes.is_empty() && a.alerts.reminded.is_empty());
    }
}

#[test]
fn another_open_chat_gets_a_line_only_when_somebody_waits() {
    let mut a = app();
    ask(&mut a, 7);
    assert!(notes(&a).is_empty());
    assert!(line(&a).contains("Kargo takibi izin bekliyor"));
    a.toast = None;
    done(&mut a, true);
    assert!(notes(&a).is_empty() && line(&a).is_empty());
    // It does not take the place of an undo.
    let mut a = app();
    let undo = Toast::new("Arşivlendi").action("Geri al", Msg::Release);
    let _ = a.toast(undo);
    ask(&mut a, 7);
    assert!(line(&a).contains("Arşivlendi"));
}

#[test]
fn a_queue_that_goes_on_and_a_stop_are_no_news() {
    let mut a = app();
    away(&mut a);
    let queue = &mut a.tabs[1].followups.queue;
    queue.add("Sonra bunu yap".into(), 4).unwrap();
    let news = |a: &App| News::of(&a.tabs[1]);
    a.tabs[1].fresh = true;
    a.tabs[1].busy = false;
    assert_eq!(news(&a), None);
    a.tabs[1].followups.queue.pause();
    assert_eq!(news(&a), Some(News::Ready));
    let mut a = app();
    away(&mut a);
    a.tabs[1].cancelled = true;
    done(&mut a, false);
    assert!(notes(&a).is_empty());
}

#[test]
fn the_level_decides_what_the_system_is_told() {
    for (level, ready, failed, waiting) in [
        (Level::Off, 0, 0, 0),
        (Level::Needed, 0, 1, 1),
        (Level::All, 1, 1, 1),
    ] {
        let count = |what: &dyn Fn(&mut App)| {
            let mut a = app();
            a.prefs.alerts = level;
            away(&mut a);
            what(&mut a);
            notes(&a).len()
        };
        assert_eq!(count(&|a| done(a, true)), ready, "{level:?}");
        assert_eq!(count(&|a| done(a, false)), failed, "{level:?}");
        assert_eq!(count(&|a| ask(a, 7)), waiting, "{level:?}");
    }
    let mut a = app();
    away(&mut a);
    done(&mut a, true);
    // The task would write the settings of the user.
    let _ = a.update(crate::preferences::Set::Alerts(Level::Off).into());
    assert!(notes(&a).is_empty() && a.alerts.notifier.is_none());
}

#[test]
fn the_window_names_its_chat_and_how_many_wait() {
    let mut a = app();
    assert_eq!(a.window_title(), "Huddlemux Desktop");
    ask(&mut a, 7);
    assert_eq!(a.window_title(), "(1) Huddlemux Desktop");
    let _ = a.update(Msg::Focus(2));
    assert_eq!(a.window_title(), "(1) Kargo takibi - Huddlemux Desktop");
    done(&mut a, true);
    a.tabs[1].title = " ".into();
    assert_eq!(a.window_title(), "Huddlemux Desktop");
}
#[test]
fn a_message_that_waits_for_a_word_after_its_quota_is_told() {
    let mut a = app();
    away(&mut a);
    done(&mut a, false);
    assert_eq!(notes(&a), [(2, Kind::Failed, "Yanıt tamamlanamadı.")]);
    let t = &mut a.tabs[1];
    let last = t.docs.last().unwrap().attempt.as_ref().unwrap().id;
    t.due = Some(crate::renewed::Due::late(last));
    look(&mut a);
    let words = "Kota yenilendi, mesajın senden onay bekliyor.";
    assert_eq!(notes(&a), [(2, Kind::Waiting, words)]);
}
