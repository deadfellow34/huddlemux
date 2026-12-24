use super::*;
use crate::{
    testing::Window,
    worker::{Handle, Input},
};
use huddlemux_core::{allowance, connection::Connection, failure::Failure, json};

const HOUR: i64 = 3600;

impl Due {
    /// A message that waits, whenever that is.
    pub(crate) fn of(attempt: u64) -> Self {
        Self {
            attempt,
            at: time::now() + HOUR,
            seen: time::now(),
            missed: false,
        }
    }
    /// One that nobody was there for.
    pub(crate) fn late(attempt: u64) -> Self {
        Self {
            missed: true,
            ..Self::of(attempt)
        }
    }
}

/// A chat whose message failed because the quota is used up until then.
pub(crate) fn full(reset: i64) -> (App, std::sync::mpsc::Receiver<Input>) {
    let (mut a, _) = App::new();
    a.left = false;
    let inbox = used_up(&mut a, reset);
    (a, inbox)
}
fn used_up(a: &mut App, reset: i64) -> std::sync::mpsc::Receiver<Input> {
    // The core tells the rest of a refused message in tests/modes/quota.rs.
    let event =
        format!(r#"{{"status":"rejected","rateLimitType":"five_hour","resetsAt":{reset}}}"#);
    let event = json::parse(event.as_bytes()).unwrap();
    let (worker, inbox) = Handle::idle();
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.cwd = std::env::temp_dir();
    t.worker = Some(worker);
    t.limits = allowance::claude_event(&event, time::now());
    fails(a);
    inbox
}
fn fails(a: &mut App) {
    let t = a.tab();
    if t.docs.is_empty() {
        t.turn += 1;
        t.begin_attempt("Testleri çalıştır".into(), None)
    }
    t.busy = false;
    let attempt = t.docs.last_mut().unwrap().attempt.as_mut().unwrap();
    attempt.finish(true, false, false);
    attempt.failure = Some(Failure::of(Kind::Quota))
}
fn sees(a: &App, part: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(part))
}
fn press(a: &mut App, words: &str) {
    let mut w = Window::new();
    w.texts(a);
    w.settle(a);
    w.click(a, words)
}
/// The clock is looked at every few seconds until then.
fn until(a: &mut App, now: i64) {
    let mut at = a.tabs.iter().find_map(|t| t.due).unwrap().seen;
    while at < now {
        at = now.min(at + 20);
        let _ = a.look_at_clock(at);
    }
}

#[test]
fn the_message_goes_out_once_when_the_quota_is_there_again() {
    let reset = time::now() + HOUR;
    let (mut a, _inbox) = full(reset);
    press(&mut a, TITLE);
    assert!(sees(&a, "gönderilecek") && sees(&a, "Huddlemux açık kalmalı"));
    assert!(!sees(&a, TITLE), "it waits already");
    // The draft of another message is left alone.
    a.tab().draft = iced::widget::text_editor::Content::with_text("Sonraki");
    until(&mut a, reset);
    assert!(!a.current().busy, "the clocks may differ a little");
    until(&mut a, reset + MARGIN);
    let t = a.current();
    assert!(t.busy && t.due.is_none());
    assert_eq!(t.docs.iter().filter(|d| d.user).count(), 1);
    assert_eq!(t.draft.text().trim_end(), "Sonraki");
    // It fails again, and nothing is tried by itself any more.
    fails(&mut a);
    assert!(a.current().due().is_none() && a.due_clock().is_none());
    assert!(sees(&a, "Yeniden dene") && !sees(&a, "gönderilecek"));
}
#[test]
fn after_a_sleep_the_user_is_asked() {
    let reset = time::now() + HOUR;
    let (mut a, _inbox) = full(reset);
    press(&mut a, TITLE);
    let _ = a.look_at_clock(reset + HOUR);
    assert!(!a.current().busy && a.current().overdue());
    assert!(sees(&a, "mesaj gönderilmedi"));
    let _ = a.look_at_clock(reset + HOUR + 5);
    assert!(!a.current().busy, "it does not go out later either");
    press(&mut a, "Gönder");
    assert!(a.current().busy && !a.current().overdue());
}
#[test]
fn it_can_be_called_off_and_another_message_calls_it_off() {
    let reset = time::now() + HOUR;
    let (mut a, _inbox) = full(reset);
    press(&mut a, TITLE);
    press(&mut a, "Vazgeç");
    assert!(a.current().due.is_none() && sees(&a, TITLE));
    press(&mut a, TITLE);
    let _ = a.dispatch(Command::Send("Başka bir şey".into()), None);
    assert!(a.current().due().is_none());
    a.tab().busy = false;
    let _ = a.look_at_clock(time::now() + 5);
    assert!(a.current().due.is_none() && !a.current().busy);
}
#[test]
fn a_chat_behind_the_open_one_sends_its_own_message() {
    let reset = time::now() + HOUR;
    let (mut a, _inbox) = full(reset);
    press(&mut a, TITLE);
    let first = a.current().id;
    let _ = a.update(Msg::New(Connection::Codex));
    let open = a.current().id;
    until(&mut a, reset + MARGIN);
    assert_eq!(a.current().id, open);
    let sent = a.tabs.iter().find(|t| t.id == first).unwrap();
    assert!(sent.busy && !a.current().busy);
}
#[test]
fn full_access_is_named_and_what_is_chosen_by_then_counts() {
    let reset = time::now() + HOUR;
    let (mut a, _inbox) = full(reset);
    press(&mut a, TITLE);
    a.tab().rights.mode = Mode::Full;
    assert!(sees(&a, "Tam yetkiyle"));
    a.tab().rights.mode = Mode::Ask;
    assert!(!sees(&a, "Tam yetkiyle"));
    until(&mut a, reset + MARGIN);
    assert_eq!(a.current().chat.mode, Mode::Ask);
}
#[test]
fn without_a_time_there_is_nothing_to_wait_for() {
    let (mut a, _inbox) = full(time::now() + HOUR);
    a.tab().limits.clear();
    a.tab().limits_known = true;
    assert_eq!(a.no_wait(), Some("Yenilenme zamanı bilinmiyor"));
    assert!(!sees(&a, TITLE));
    let _ = a.update(Act::Wait(a.current().id).into());
    assert!(a.current().due.is_none());
    let (b, _) = App::new();
    assert_eq!(b.no_wait(), Some("Kotası dolan mesaj yok"));
}
#[test]
fn hours_are_said_the_way_they_are_spoken() {
    // Midnight in the time zone of this computer.
    let now = time::now();
    let clock = time::clock(now);
    let (hour, minute) = clock.split_once(':').unwrap();
    let past = hour.parse::<i64>().unwrap() * 60 + minute.parse::<i64>().unwrap();
    let midnight = now - now.rem_euclid(60) - past * 60;
    let at = |hour: i64, minute: i64| at_clock(midnight + (hour * 60 + minute) * 60);
    for (hour, minute, words) in [
        (14, 30, "14:30’da"),
        (15, 0, "15:00’te"),
        (9, 5, "09:05’te"),
        (8, 0, "08:00’de"),
        (16, 40, "16:40’ta"),
        (0, 0, "00:00’da"),
        (21, 50, "21:50’de"),
        (10, 0, "10:00’da"),
        (20, 0, "20:00’de"),
        (7, 19, "07:19’da"),
    ] {
        assert_eq!(at(hour, minute), words);
    }
    let noon = midnight + 12 * HOUR;
    assert_eq!(when(noon + HOUR, noon), "13:00’te");
    assert_eq!(when(noon + 24 * HOUR, noon), "yarın 12:00’de");
}
#[test]
fn a_chat_that_waits_is_not_closed_without_a_yes() {
    let reset = time::now() + HOUR;
    let (mut a, _inbox) = full(reset);
    press(&mut a, TITLE);
    let id = a.current().id;
    let _ = a.update(Msg::Close(id));
    assert!(a.asks_stop() && a.tabs.iter().any(|t| t.id == id));
    assert!(sees(&a, "gönderilmeyecek") && sees(&a, "gönderilecek"));
    a.ask_answer(false);
    assert!(a.current().due().is_some());
    let _ = a.update(Msg::Close(id));
    press(&mut a, "Kapat");
    assert!(a.asks_stop(), "nobody has read the question by then");
    a.ask_answer(true);
    assert!(a.tabs.iter().all(|t| t.id != id));
    // Nothing would be missed any more.
    let (mut a, _inbox) = full(reset);
    press(&mut a, TITLE);
    let id = a.current().id;
    let _ = a.look_at_clock(reset + HOUR);
    let _ = a.update(Msg::Close(id));
    assert!(!a.asks_stop());
}
#[test]
fn it_goes_on_waiting_until_another_assistant_has_taken_over() {
    let (mut a, _inbox) = full(time::now() + HOUR);
    press(&mut a, TITLE);
    let input = a
        .current()
        .docs
        .last()
        .unwrap()
        .attempt
        .as_ref()
        .unwrap()
        .input;
    let _ = a.update(Msg::Relieve(Connection::Codex, input));
    assert!(a.current().transfer.is_some());
    let _ = a.update(Msg::Escape);
    let t = a.current();
    assert!(t.transfer.is_none() && t.due().is_some());
    assert!(t.draft.is_empty(), "the message is still in the chat");
    let _ = a.update(Msg::Relieve(Connection::Codex, input));
    let id = a.current().id;
    let _ = a.update(Msg::Transfer(id, crate::transfer::Act::Go(false)));
    let t = a.current();
    assert_eq!(t.chat.connection, Connection::Codex);
    assert_eq!(t.draft.text().trim_end(), "Testleri çalıştır");
    assert!(a.tabs.iter().all(|t| t.due.is_none()));
}
#[test]
fn a_missed_one_of_another_project_stands_in_the_list_of_one() {
    let reset = time::now() + HOUR;
    let (mut a, _inbox) = full(reset);
    a.tab().chat.cwd = "/projeler/kargo".into();
    press(&mut a, TITLE);
    let waits = a.current().id;
    let _ = a.update(Msg::New(Connection::Codex));
    a.tab().chat.cwd = "/projeler/notlar".into();
    a.prefs.scope = Some("/projeler/notlar".into());
    a.filter();
    let listed = |a: &App| {
        let is = |row: &crate::app::ArchiveRow| matches!(row, crate::app::ArchiveRow::Open(id, _) if *id == waits);
        a.rows.iter().any(is)
    };
    assert!(!listed(&a));
    let _ = a.look_at_clock(reset + HOUR);
    let _ = a.update(Msg::Release);
    assert!(listed(&a));
    let _ = a.update(Msg::Do(crate::shortcuts::Do::Waiting));
    assert_eq!(a.current().id, waits);
}
#[test]
fn a_chat_that_is_read_anew_gives_the_message_back() {
    let (mut a, _inbox) = full(time::now() + HOUR);
    press(&mut a, TITLE);
    let t = a.tab();
    t.chat.source = Some("/yok/kayit.jsonl".into());
    t.draft = Content::with_text("Sonraki");
    let _ = App::load_history(t, true);
    t.loading = false;
    let t = a.current();
    assert!(t.docs.is_empty() && t.due.is_none());
    assert_eq!(t.draft.text().trim_end(), "Testleri çalıştır\n\nSonraki");
    assert!(sees(&a, "Kotayı bekleyen mesajın kendiliğinden gitmeyecek"));
}
#[test]
fn another_computer_that_takes_nothing_leads_to_a_question() {
    let reset = time::now() + HOUR;
    let (mut a, _inbox) = full(reset);
    a.far("Ofis", std::env::temp_dir());
    fails(&mut a);
    let last = |a: &App| {
        a.current()
            .docs
            .last()
            .unwrap()
            .attempt
            .as_ref()
            .unwrap()
            .id
    };
    a.tab().due = Some(Due {
        at: reset,
        ..Due::of(last(&a))
    });
    a.ssh.links.values_mut().next().unwrap().write = false;
    let turn = a.current().turn;
    until(&mut a, reset + MARGIN);
    assert!(a.current().overdue() && a.current().turn == turn);
    // A press says what is in the way, and the question stays.
    let id = a.current().id;
    let _ = a.update(Act::Send(id).into());
    assert!(a.current().overdue() && !a.current().error.is_empty());
}
#[test]
fn a_turn_without_a_message_has_nothing_to_send_again() {
    let (mut a, _inbox) = full(time::now() + HOUR);
    let t = a.tab();
    t.turn += 1;
    let turn = t.turn;
    t.begin_turn(Message::default(), Some(turn), None);
    fails(&mut a);
    assert!(sees(&a, "kotası doldu"));
    assert!(!sees(&a, "Yeniden dene") && !sees(&a, TITLE));
    assert!(a.no_wait().is_some());
}
#[test]
fn ortak_does_not_end_with_a_message_that_waits() {
    let (mut a, _inbox) = full(time::now() + HOUR);
    press(&mut a, TITLE);
    let _ = a.update(Msg::Quit);
    assert!(a.asks_stop());
    assert!(sees(&a, "gönderilmeyecek") && sees(&a, "Çık") && !sees(&a, "Durdur ve çık"));
    a.ask_answer(false);
    assert!(a.current().sends_later());
}
#[test]
fn a_message_that_is_written_anew_does_not_go_out_as_it_was() {
    let reset = time::now() + HOUR;
    let (mut a, inbox) = full(reset);
    press(&mut a, TITLE);
    let last = a.current().docs.last().unwrap().attempt.as_ref();
    let _ = a.update(Msg::EditAgain(last.unwrap().input));
    let t = a.current();
    assert!(t.due.is_none() && t.draft.text().trim_end() == "Testleri çalıştır");
    let _ = a.look_at_clock(reset + MARGIN);
    assert!(!a.current().busy && inbox.try_recv().is_err());
}
