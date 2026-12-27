use super::*;
use crate::{
    app::Msg,
    shortcuts::GROUPS,
    testing::Window,
    worker::{Handle, Input, Output},
};
use huddlemux_core::{connection::Connection, stream::Steering};
use iced::widget::text_editor::Content;
use std::sync::mpsc::Receiver;

const NONE: Modifiers = Modifiers::empty();
const SHIFT: Modifiers = Modifiers::SHIFT;

/// A chat whose answer runs and takes directions.
fn answering() -> (App, Receiver<Input>) {
    let (mut a, _) = App::new();
    a.left = false;
    let (worker, inbox) = Handle::idle();
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.cwd = std::env::temp_dir();
    t.worker = Some(worker);
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("Testleri çalıştır".into(), None);
    t.followups.can_steer = true;
    (a, inbox)
}
fn write(a: &mut App, text: &str) {
    a.tab().draft = Content::with_text(text)
}
/// Presses Enter in the message box.
fn enter(a: &mut App, m: Modifiers) {
    let mut w = Window::new();
    w.texts(a);
    w.settle(a);
    w.carry(a, crate::app::focus());
    for msg in w.key(a, Named::Enter, m) {
        let _ = a.update(msg);
    }
}
fn sees(a: &App, part: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(part))
}
fn queue(a: &App) -> Vec<&str> {
    let rows = a.current().followups.queue.rows().iter();
    rows.map(|e| e.text.trim_end()).collect()
}
fn direction(a: &App) -> Option<&str> {
    let text = a.current().followups.direction.as_deref();
    text.map(str::trim_end)
}

#[test]
fn enter_sends_or_begins_a_line() {
    let (mut a, _inbox) = answering();
    write(&mut a, "Kısa tut");
    enter(&mut a, SHIFT);
    assert_eq!(a.current().draft.line_count(), 2);
    assert!(queue(&a).is_empty());
    write(&mut a, "Kısa tut");
    enter(&mut a, NONE);
    assert_eq!(queue(&a), ["Kısa tut"]);
    let _ = a.update(Set::Enter(false).into());
    for m in [NONE, SHIFT] {
        write(&mut a, "Sonra özetle");
        enter(&mut a, m);
        assert_eq!(a.current().draft.line_count(), 2);
    }
    write(&mut a, "Sonra özetle");
    enter(&mut a, Modifiers::COMMAND);
    assert_eq!(queue(&a), ["Kısa tut", "Sonra özetle"]);
    write(&mut a, "Türkçe yaz");
    enter(&mut a, Modifiers::COMMAND | SHIFT);
    assert_eq!(direction(&a), Some("Türkçe yaz"));
}
#[test]
fn enter_still_picks_from_a_list_and_answers_a_question() {
    let (mut a, _) = App::new();
    let _ = a.update(Set::Enter(false).into());
    write(&mut a, "/mod");
    assert!(a.chosen().is_some());
    enter(&mut a, NONE);
    assert_eq!(a.current().draft.line_count(), 1);
    assert_ne!(a.current().draft.text().trim_end(), "/mod");
}
#[test]
fn a_message_during_an_answer_goes_where_the_setting_says() {
    let (mut a, _inbox) = answering();
    let _ = a.update(Set::Direct(true).into());
    write(&mut a, "Kısa tut");
    assert!(sees(&a, "Enter çalışan yanıta iletir"));
    enter(&mut a, NONE);
    assert_eq!(direction(&a), Some("Kısa tut"));
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    assert!(a.current().draft.is_empty() && queue(&a).is_empty());
    // The other way is on the other keys.
    write(&mut a, "Sonra özetle");
    enter(&mut a, Modifiers::COMMAND);
    assert_eq!(queue(&a), ["Sonra özetle"]);
    // An assistant that takes no directions, and one of its commands, have to wait.
    a.tab().followups.can_steer = false;
    write(&mut a, "Test ekle");
    assert_eq!(a.send_face().0, "queue");
    enter(&mut a, NONE);
    a.tab().followups.can_steer = true;
    write(&mut a, "/review src");
    let _ = a.update(Msg::Send);
    assert_eq!(queue(&a)[1], "Test ekle");
    assert_eq!(direction(&a), None);
}
#[test]
fn a_waiting_message_can_go_into_the_answer() {
    let (mut a, _inbox) = answering();
    for text in ["Kısa tut", "Sonra özetle"] {
        a.tab().followups.admit(text.into(), 1).unwrap()
    }
    let id = a.current().followups.queue.rows()[0].id;
    write(&mut a, "Taslak");
    let _ = a.update(Msg::Queue(Action::Into(id)));
    assert_eq!(direction(&a), Some("Kısa tut"));
    // It waits until the assistant has it.
    assert_eq!(queue(&a).len(), 2);
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    assert_eq!(queue(&a), ["Sonra özetle"]);
    assert_eq!(a.current().draft.text().trim_end(), "Taslak");
    // One that nobody confirmed stays, and the queue waits for the user.
    let id = a.current().followups.queue.rows()[0].id;
    let _ = a.update(Msg::Queue(Action::Into(id)));
    a.tab()
        .apply_output(Output::Steering(Steering::Unconfirmed));
    assert_eq!(queue(&a), ["Sonra özetle"]);
    assert!(a.current().followups.queue.paused);
    assert!(a.current().error.ends_with("Mesaj sırada duruyor."));
}
#[test]
fn the_next_live_message_follows_the_receipt_in_the_same_turn() {
    let (mut a, _inbox) = answering();
    let _ = a.update(Set::Direct(true).into());
    write(&mut a, "Kısa tut");
    enter(&mut a, NONE);
    // The box is free at once, and the words are still in view.
    assert!(a.current().draft.is_empty());
    assert!(sees(&a, "Kısa tut") && sees(&a, "Yanıta iletiliyor"));
    write(&mut a, "Sonra özetle");
    enter(&mut a, Modifiers::COMMAND);
    write(&mut a, "Önce test et");
    enter(&mut a, NONE);
    assert_eq!(queue(&a), ["Sonra özetle", "Önce test et"]);
    write(&mut a, "Bu da taslak");
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    assert_eq!(direction(&a), Some("Önce test et"));
    assert_eq!(a.send_face().0, "up");
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    assert_eq!(direction(&a), None);
    assert_eq!(queue(&a), ["Sonra özetle"]);
    assert_eq!(a.current().turn, 1);
    assert_eq!(a.current().draft.text().trim_end(), "Bu da taslak");
    assert!(!sees(&a, "Yanıta iletiliyor"));
}
#[test]
fn words_that_were_not_read_come_back_to_the_box() {
    let lost: [fn(&mut App); 2] = [
        |a| {
            let status = Output::Steering(Steering::Unconfirmed);
            a.tab().apply_output(status)
        },
        |a| {
            let chat = Box::new(a.current().chat.clone());
            a.tab().apply_output(Output::Done(chat, Ok(())))
        },
    ];
    for lose in lost {
        for (since, back) in [("", "Kısa tut"), ("Test ekle", "Kısa tut\n\nTest ekle")] {
            let (mut a, _inbox) = answering();
            write(&mut a, "Kısa tut");
            enter(&mut a, Modifiers::COMMAND);
            write(&mut a, since);
            lose(&mut a);
            assert_eq!(a.current().draft.text().trim_end(), back);
            assert!(direction(&a).is_none() && a.current().error.contains("doğrulanamadı"));
        }
    }
}
#[test]
fn notes_go_with_the_words_and_come_back_with_them() {
    let (mut a, _inbox) = answering();
    write(&mut a, "Kısa tut");
    a.tab().along = crate::along::sample("Burası uzun");
    enter(&mut a, Modifiers::COMMAND);
    let told = direction(&a).unwrap();
    assert!(told.starts_with("Kısa tut") && told.contains("Burası uzun"));
    assert!(a.current().draft.is_empty() && a.current().along.is_empty());
    write(&mut a, "Test ekle");
    a.tab()
        .apply_output(Output::Steering(Steering::Unconfirmed));
    let t = a.current();
    assert_eq!(t.draft.text().trim_end(), "Kısa tut\n\nTest ekle");
    assert_eq!(t.along.written().count(), 1);
}
#[test]
fn a_waiting_message_on_its_way_stays_as_it_is() {
    let (mut a, _inbox) = answering();
    for text in ["Sonra özetle", "Kısa tut"] {
        a.tab().followups.admit(text.into(), 1).unwrap()
    }
    a.tab().followups.show = true;
    let ids: Vec<_> = a
        .current()
        .followups
        .queue
        .rows()
        .iter()
        .map(|e| e.id)
        .collect();
    let _ = a.update(Msg::Queue(Action::Into(ids[1])));
    assert!(sees(&a, "Yanıta iletiliyor") && sees(&a, "Mesaj çalışan yanıta iletiliyor"));
    for action in [
        Action::Remove(ids[1]),
        Action::Edit(ids[1]),
        Action::Earlier(ids[1]),
    ] {
        let _ = a.update(Msg::Queue(action));
        assert_eq!(queue(&a), ["Sonra özetle", "Kısa tut"]);
        assert!(a.current().followups.editing.is_none());
    }
    // The others are not held up by it.
    let _ = a.update(Msg::Queue(Action::Edit(ids[0])));
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    assert_eq!(queue(&a), ["Sonra özetle"]);
    assert!(a.current().followups.editing.is_some());
}
#[test]
fn the_line_under_the_box_says_what_the_key_does() {
    let (mut a, _inbox) = answering();
    let says = |a: &App| a.sending();
    write(&mut a, "Kısa tut");
    assert!(says(&a).starts_with("Enter sıraya ekler, ") && says(&a).ends_with("yanıta iletir"));
    let _ = a.update(Set::Direct(true).into());
    assert!(says(&a).starts_with("Enter çalışan yanıta iletir, "));
    write(&mut a, "/help");
    assert_eq!(says(&a), "Enter komutu çalıştırır");
    write(&mut a, "/tmp/a.txt oku");
    assert!(says(&a).starts_with("Enter çalışan yanıta iletir, "));
    assert!(matches!(a.during(), Action::Steer));
    write(&mut a, "Kısa tut");
    let input = r#"{"command":"ls"}"#.to_owned();
    let ask = crate::worker::Request::new(a.current().id, 1, 1, "Bash".into(), input);
    a.tab().pending.push(ask);
    assert_eq!(says(&a), "Enter sıraya ekler, yanıt bitince gider");
    enter(&mut a, NONE);
    assert_eq!(queue(&a), ["Kısa tut"]);
}
#[test]
fn the_tips_and_the_table_name_the_keys_that_were_chosen() {
    let (mut a, _) = App::new();
    let table = |a: &App| -> Vec<_> {
        let write = GROUPS[0].1.iter().take(3);
        write.map(|one| a.prefs.taught(one)).collect()
    };
    let plain = GROUPS[0].1.iter().take(3).map(|one| (one.title, one.combo));
    assert_eq!(table(&a), plain.collect::<Vec<_>>());
    assert_eq!(a.send_face().1, "Gönder (Enter)");
    let _ = a.update(Set::Several(vec![Set::Enter(false), Set::Direct(true)]).into());
    let combos: Vec<_> = table(&a).iter().map(|(_, keys)| *keys).collect();
    assert_eq!(combos, [WITH, BOTH, ENTER]);
    assert_eq!(table(&a)[1].0, "Yanıt sürerken sıraya ekle");
    assert_eq!(a.send_face().1, format!("Gönder ({})", spelled(WITH)));
    let again = Prefs::parse(a.prefs.encode().as_bytes());
    assert!(!again.enter && again.direct);
    assert!(Prefs::parse(b"{}").enter && !Prefs::parse(b"{}").direct);
}

#[test]
fn codex_takes_clicked_rows_in_click_order_once_each() {
    let (mut a, _inbox) = answering();
    a.tab().chat.connection = Connection::Codex;
    for words in ["Sonraya kalsın", "Üç", "Bir", "İki"] {
        a.tab().followups.admit(words.into(), 1).unwrap();
    }
    a.tab().followups.show = true;
    let ids: Vec<_> = a
        .current()
        .followups
        .queue
        .rows()
        .iter()
        .map(|r| r.id)
        .collect();
    for n in [2, 2, 3, 3, 1, 0] {
        let _ = a.update(Msg::Queue(Action::Into(ids[n])));
    }
    assert!(sees(&a, "Bu tura iletilecek"));
    let _ = a.update(Msg::Queue(Action::Keep(ids[0])));
    for word in ["Bir", "İki", "Üç"] {
        assert_eq!(direction(&a), Some(word));
        a.tab().apply_output(Output::Steering(Steering::Accepted));
    }
    assert!(direction(&a).is_none());
    assert_eq!(queue(&a), ["Sonraya kalsın"]);
    assert!(sees(&a, "Asistan mesajı aldı"));
}

#[test]
fn codex_shortcut_reports_elapsed_wait_and_restores_unconfirmed_input() {
    let (mut a, _inbox) = answering();
    a.tab().chat.connection = Connection::Codex;
    write(&mut a, "Bekle");
    enter(&mut a, Modifiers::COMMAND);
    a.tab().followups.sent_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(8));
    assert!(sees(&a, "Kabul bekleniyor"));
    write(&mut a, "A dosyasını atla");
    enter(&mut a, Modifiers::COMMAND);
    assert!(sees(&a, "Bu tura iletilecek"));
    write(&mut a, "Taslak");
    a.tab()
        .apply_output(Output::Steering(Steering::Unconfirmed));
    a.tab().apply_output(Output::Steering(Steering::Ready));
    assert_eq!(direction(&a), None);
    assert_eq!(a.current().draft.text().trim_end(), "Bekle\n\nTaslak");
    assert_eq!(queue(&a), ["A dosyasını atla"]);
    assert!(a.current().followups.queue.paused);
    assert!(!sees(&a, "Bu tura iletilecek"));
    assert!(!sees(&a, "Asistan mesajı aldı"));
}

#[test]
fn pausing_and_removing_pending_directions_respects_the_original_turn() {
    for finish in [true, false] {
        let (mut a, _inbox) = answering();
        for words in ["Bir", "İki", "Üç"] {
            write(&mut a, words);
            let _ = a.update(Msg::Queue(Action::Now));
        }
        let remove = a.current().followups.queue.rows()[0].id;
        let _ = a.update(Msg::Queue(Action::Remove(remove)));
        let _ = a.update(Msg::Queue(Action::Toggle));
        a.tab().apply_output(Output::Steering(Steering::Accepted));
        assert_eq!(direction(&a), None);
        assert_eq!(queue(&a), ["Üç"]);
        if finish {
            let chat = Box::new(a.current().chat.clone());
            a.tab().apply_output(Output::Done(chat, Ok(())));
            assert!(a.current().followups.queue.paused);
            assert!(!sees(&a, "Bu tura iletilecek"));
        } else {
            let _ = a.update(Msg::Queue(Action::Toggle));
            assert_eq!(direction(&a), Some("Üç"));
        }
    }
}

#[test]
fn the_live_button_cannot_start_a_new_turn_or_steer_another_chat() {
    let (mut a, inbox) = answering();
    let (id, turn) = (a.current().id, a.current().turn);
    write(&mut a, "Sadece buraya");
    for action in [
        Action::SteerHere(id + 1, turn),
        Action::SteerHere(id, turn + 1),
    ] {
        let _ = a.queue_action(action);
        assert_eq!(direction(&a), None);
    }
    a.tab().busy = false;
    let _ = a.queue_action(Action::SteerHere(id, turn));
    assert!(inbox.try_recv().is_err() && queue(&a).is_empty());
    assert_eq!(a.current().draft.text().trim_end(), "Sadece buraya");
    a.tab().busy = true;
    let _ = a.queue_action(Action::SteerHere(id, turn));
    assert_eq!(direction(&a), Some("Sadece buraya"));
}

#[test]
fn later_directions_cannot_skip_a_paused_one() {
    let (mut a, _inbox) = answering();
    for words in ["Bir", "İki"] {
        write(&mut a, words);
        let _ = a.queue_action(Action::Now);
    }
    let _ = a.queue_action(Action::Toggle);
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    write(&mut a, "Üç");
    let _ = a.queue_action(Action::Now);
    assert_eq!(direction(&a), None);
    let _ = a.queue_action(Action::Toggle);
    assert_eq!(direction(&a), Some("İki"));
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    assert_eq!(direction(&a), Some("Üç"));
}

#[test]
fn queue_labels_live_steering_only_when_there_is_room_and_the_turn_can_take_it() {
    let (mut a, _inbox) = answering();
    let f = &mut a.tab().followups;
    f.show = true;
    f.queue.add("Sıradaki".into(), 1).unwrap();
    f.queue
        .admit("/tmp/notlar.txt dosyasını oku".into(), 1)
        .unwrap();
    // An explicit provider command still cannot be promoted mid-turn.
    f.queue.admit("/compact".into(), 1).unwrap();
    let mut w = Window::new();
    a.width = crate::testing::WINDOW.width;
    assert_eq!(
        w.texts(&a).iter().filter(|s| *s == "Bu tura ilet").count(),
        2
    );
    assert!(
        w.stops(&a)
            .iter()
            .any(|m| matches!(m, Msg::Queue(Action::Into(2))))
    );
    assert!(
        !w.stops(&a)
            .iter()
            .any(|m| matches!(m, Msg::Queue(Action::Into(3))))
    );
    assert!(
        w.clicked(&a, "Bu tura ilet")
            .iter()
            .any(|msg| matches!(msg, Msg::Queue(Action::Into(1))))
    );
    a.width = 500.;
    assert!(!sees(&a, "Bu tura ilet"));
    assert!(
        w.stops(&a)
            .iter()
            .any(|msg| matches!(msg, Msg::Queue(Action::Into(1))))
    );
    a.width = crate::testing::WINDOW.width;
    a.tab().followups.can_steer = false;
    assert!(!sees(&a, "Bu tura ilet"));
}
