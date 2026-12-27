use super::*;
use crate::testing::run;

fn interruptible() -> (App, std::sync::mpsc::Receiver<crate::worker::Input>) {
    let mut a = App::new().0;
    let (handle, inbox) = crate::worker::Handle::idle();
    let t = a.tab();
    t.chat.cwd = std::env::temp_dir();
    t.chat.connection = huddlemux_core::connection::Connection::Codex;
    t.chat.id = Some("known".into());
    t.worker = Some(handle);
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("old".into(), None);
    t.followups.show = true;
    (a, inbox)
}

#[test]
fn interrupt_waits_for_the_stopped_turn_and_sends_the_head_only_once() {
    use crate::worker::Output;
    for draft in [true, false] {
        let (mut a, inbox) = interruptible();
        let t = a.tab();
        let (id, chat) = (t.id, t.chat.clone());
        let entry = if draft {
            t.draft = text_editor::Content::with_text("next");
            None
        } else {
            t.followups.queue.add("next".into(), 1).unwrap();
            t.followups.queue.add("later".into(), 1).unwrap();
            Some(1)
        };
        let _ = a.queue_action(Action::Interrupt(id, 1, entry));
        assert!(a.current().cancelled);
        assert!(inbox.try_recv().is_err());
        a.tab().draft = text_editor::Content::with_text("unsent");
        a.tab()
            .apply_output(Output::Done(Box::new(chat), Err(String::new())));
        assert!(a.current().followups.ready);
        let _ = a.go_on();
        let _ = a.go_on();
        let next = inbox.try_recv().unwrap();
        assert!(matches!(next.cmd, Command::Send(m) if m.text.trim_end() == "next"));
        assert_eq!(next.turn, 2);
        assert!(inbox.try_recv().is_err());
        assert_eq!(a.current().draft.text(), "unsent");
        assert_eq!(
            a.current().followups.queue.rows().len(),
            usize::from(!draft)
        );
    }
}

#[test]
fn interrupt_image_draft_keeps_its_photo_and_sends_only_after_done() {
    use crate::worker::Output;
    let (mut a, inbox) = interruptible();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(4, 3).save(&path).unwrap();
    let t = a.tab();
    let (id, chat) = (t.id, t.chat.clone());
    t.pictures = pictures::kept(vec![path.clone()]);
    let _ = a.queue_action(Action::Interrupt(id, 1, None));
    assert!(a.current().cancelled && inbox.try_recv().is_err());
    assert_eq!(a.current().followups.pictures(1).len(), 1);
    a.tab()
        .apply_output(Output::Done(Box::new(chat), Err(String::new())));
    let _ = a.go_on();
    let Command::Send(message) = inbox.try_recv().unwrap().cmd else {
        panic!()
    };
    assert_eq!(pictures::paths(&message.pictures), [path]);
    assert!(!message.text.trim().is_empty());
    assert!(a.current().pictures.is_empty());
}

#[test]
fn interrupt_waits_for_an_image_read_before_stopping() {
    let (mut a, _) = interruptible();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.png");
    image::RgbImage::new(4, 3).save(&path).unwrap();
    let id = a.current().id;
    a.tab().draft = text_editor::Content::with_text("Photo");
    let loading = a.update(Msg::Dropped(vec![path.clone()]));
    let _ = a.update(Msg::Queue(Action::Interrupt(id, 1, None)));
    assert!(!a.current().cancelled);
    run(&mut a, loading, |m| matches!(m, Msg::Picture(_)));
    assert!(a.current().cancelled);
    assert_eq!(pictures::paths(a.current().followups.pictures(1)), [path]);
}

#[test]
fn interrupt_never_stops_for_a_missing_file_or_a_command() {
    let (mut a, _) = interruptible();
    let t = a.tab();
    let id = t.id;
    t.followups.queue.add("Next".into(), 1).unwrap();
    t.followups
        .insert_pictures(1, pictures::kept(vec![t.chat.cwd.join("missing.png")]));
    let _ = a.queue_action(Action::Interrupt(id, 1, Some(1)));
    assert!(!a.current().cancelled && !a.current().error.is_empty());
    assert_eq!(a.current().followups.pictures(1).len(), 1);
    a.tab().followups.queue.rewrite(1, "/help".into()).unwrap();
    a.tab().followups.insert_pictures(1, vec![]);
    let _ = a.queue_action(Action::Interrupt(id, 1, Some(1)));
    assert!(!a.current().cancelled);
}

#[test]
fn the_queue_explains_the_interrupt_and_pause_withdraws_the_pending_send() {
    let (mut a, inbox) = interruptible();
    a.left = false;
    a.width = crate::testing::WINDOW.width;
    let t = a.tab();
    let chat = t.chat.clone();
    t.followups.queue.add("next".into(), 1).unwrap();
    let mut w = crate::testing::Window::new();
    let button = w.clicked(&a, "Durdur ve gönder");
    let action = button
        .into_iter()
        .find(|m| matches!(m, Msg::Queue(Action::Interrupt(..))))
        .unwrap();
    let _ = a.update(action);
    assert!(
        w.texts(&a)
            .iter()
            .any(|s| s == "Yanıt durunca gönderilecek")
    );
    let _ = a.queue_action(Action::Toggle);
    a.tab().apply_output(crate::worker::Output::Done(
        Box::new(chat),
        Err(String::new()),
    ));
    let _ = a.go_on();
    assert!(inbox.try_recv().is_err());
    assert!(a.current().followups.queue.paused);
}

#[test]
fn interrupt_refuses_stale_or_in_flight_rows_and_never_switches_sessions() {
    let (mut a, inbox) = interruptible();
    let t = a.tab();
    let id = t.id;
    t.followups.queue.add("next".into(), 1).unwrap();
    for action in [
        Action::Interrupt(id + 1, 1, Some(1)),
        Action::Interrupt(id, 2, Some(1)),
        Action::Interrupt(id, 1, Some(2)),
    ] {
        let _ = a.queue_action(action);
        assert!(!a.current().cancelled);
    }
    a.tab().on_way("next".into(), Some(1));
    let _ = a.queue_action(Action::Interrupt(id, 1, Some(1)));
    assert!(!a.current().cancelled);
    let _ = a.tab().unsure();
    let _ = a.queue_action(Action::Interrupt(id, 1, Some(1)));
    assert!(!a.current().cancelled);
    a.tab().followups.queue.paused = false;
    let _ = a.queue_action(Action::Interrupt(id, 1, Some(1)));
    let mut chat = a.current().chat.clone();
    chat.id = None;
    a.tab().apply_output(crate::worker::Output::Done(
        Box::new(chat),
        Err(String::new()),
    ));
    let _ = a.go_on();
    assert!(inbox.try_recv().is_err());
    assert!(a.current().followups.queue.paused);
}

fn editor() -> App {
    let (mut a, _) = App::new();
    let t = a.tab();
    t.chat.cwd = std::env::temp_dir();
    t.draft = text_editor::Content::with_text("Ana taslak");
    t.followups.queue.add("Sıradaki".into(), 1).unwrap();
    t.followups.queue.pause();
    let _ = a.queue_action(Action::Edit(1));
    a
}

#[test]
fn paste_shortcut_targets_the_queue_editor_with_visible_attachments() {
    use iced::{advanced::widget::operation::focusable, keyboard::Modifiers};
    let mut a = editor();
    a.tab().followups.edit_pictures = pictures::kept(vec!["demo.png".into()]);
    let mut window = crate::testing::Window::new();
    assert!(window.texts(&a).iter().any(|s| s == "demo.png"));
    let mut focus = focusable::focus::<()>(crate::composer::queue::EDITOR.into());
    window.operate(&a, &mut focus);
    let messages = window.press(&a, "v", Modifiers::COMMAND);
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, Msg::Queue(Action::Attach(Attachment::Paste))))
    );
    assert!(!messages.iter().any(|m| matches!(m, Msg::Picture(_))));
}

#[test]
fn a_queue_edit_accepts_photos_and_file_mentions_without_touching_the_composer() {
    let mut a = editor();
    let path = a
        .current()
        .chat
        .cwd
        .join(format!("queue-edit-{}.png", std::process::id()));
    image::RgbImage::new(3, 4).save(&path).unwrap();
    let note = a.current().chat.cwd.join("note.txt");
    let first = a.update(Msg::Dropped(vec![path.clone()]));
    let second = a.update(Msg::Dropped(vec![note]));
    let _ = a.queue_action(Action::Save);
    assert!(a.current().followups.editing.is_some());
    run(&mut a, Task::batch([first, second]), |m| {
        matches!(m, Msg::Picture(_) | Msg::Queue(_))
    });
    std::fs::remove_file(&path).unwrap();
    let f = &a.current().followups;
    assert!(f.reading.is_empty());
    assert_eq!(
        pictures::paths(f.pictures_during_edit(1)),
        std::slice::from_ref(&path)
    );
    assert!(f.pictures(1).is_empty());
    let _ = a.queue_action(Action::Save);
    let t = a.current();
    let f = &t.followups;
    assert_eq!(pictures::paths(f.pictures(1)), [path]);
    assert_eq!(f.queue.rows()[0].text.trim_end(), "Sıradaki @note.txt");
    assert!(!f.goes_in(&f.queue.rows()[0]));
    assert!(t.pictures.is_empty());
    assert_eq!(t.draft.text(), "Ana taslak");

    // Cancelling the removal keeps the original. Saving it re-enables live steering.
    for (action, removed) in [(Action::Leave, false), (Action::Save, true)] {
        let _ = a.queue_action(Action::Edit(1));
        let _ = a.queue_action(Action::RemovePicture(0));
        let _ = a.queue_action(action);
        let f = &a.current().followups;
        assert_eq!(f.pictures(1).is_empty(), removed);
        assert_eq!(f.goes_in(&f.queue.rows()[0]), removed);
    }
}

#[test]
fn a_late_paste_cannot_reach_a_reopened_queue_edit() {
    let mut a = editor();
    let _ = a.queue_action(Action::Attach(Attachment::Paste));
    let key = a.current().followups.reading[0];
    let _ = a.queue_action(Action::Leave);
    let _ = a.queue_action(Action::Edit(1));
    let _ = a.queue_action(Action::Opened(
        key,
        Ok(Opened::Text(Some("Eski pano".into()))),
    ));
    assert_eq!(a.current().followups.edit_text().unwrap().1, "Sıradaki");
    let _ = a.queue_action(Action::Attach(Attachment::Paste));
    let key = a.current().followups.reading[0];
    let _ = a.queue_action(Action::Opened(key, Ok(Opened::Text(Some(" görev".into())))));
    assert_eq!(
        a.current().followups.edit_text().unwrap().1,
        "Sıradaki görev"
    );
}

#[test]
fn a_failed_edit_keeps_staged_files_and_a_photo_alone_gets_a_caption() {
    let mut a = editor();
    let staged = pictures::kept(vec!["image.png".into()]);
    a.tab().followups.edit_pictures = staged.clone();
    a.tab().followups.editing = Some((1, text_editor::Content::with_text("/run ls")));
    let _ = a.queue_action(Action::Save);
    let t = a.current();
    assert!(!t.error.is_empty());
    assert_eq!(t.followups.pictures_during_edit(1), staged);
    assert!(t.followups.pictures(1).is_empty());
    a.tab().followups.editing = Some((1, text_editor::Content::new()));
    let _ = a.queue_action(Action::Save);
    let f = &a.current().followups;
    assert_eq!(f.queue.rows()[0].text, pictures::caption(&staged));
    assert_eq!(f.pictures(1), staged);
}

#[test]
fn secret_guard_checks_long_pastes_and_replays_only_the_selected_interrupt() {
    let (mut a, _inbox) = interruptible();
    let tab = a.current().id;
    let key = "DEMO_API_KEY=abcdefghijklmnop";
    assert!(
        a.set_beside(tab, &format!("{}\n{key}", "x".repeat(9000)))
            .unwrap()
    );
    a.tab().draft = text_editor::Content::with_text("next");
    let _ = a.queue_action(Action::Interrupt(tab, 1, None));
    assert!(!a.current().cancelled);
    assert!(a.current().followups.queue.rows().is_empty());
    assert!(!a.extra.suite.pro.secret_findings.is_empty());
    let _ = a.suite_act(crate::suite::Act::SecretSendAnyway);
    assert!(a.current().cancelled);
    assert!(a.current().followups.queue.rows()[0].text.contains(key));
}

#[test]
fn secret_confirmation_does_not_authorize_changed_content_or_the_next_send() {
    let (mut a, _inbox) = interruptible();
    let key = "DEMO_API_KEY=abcdefghijklmnop";
    a.tab().draft = text_editor::Content::with_text(key);
    let _ = a.queue_action(Action::Add);
    a.tab().draft = text_editor::Content::with_text("DEMO_API_KEY=othersecret123456");
    let _ = a.suite_act(crate::suite::Act::SecretSendAnyway);
    assert!(a.current().followups.queue.rows().is_empty());
    let _ = a.queue_action(Action::Add);
    let _ = a.suite_act(crate::suite::Act::SecretRedactAndSend);
    assert_eq!(
        a.current().followups.queue.rows()[0].text,
        "DEMO_API_KEY=<REDACTED>"
    );
    a.tab().draft = text_editor::Content::with_text(key);
    let _ = a.queue_action(Action::Add);
    assert_eq!(a.current().followups.queue.rows().len(), 1);
    assert!(!a.extra.suite.pro.secret_findings.is_empty());
}

#[test]
fn cancelling_a_queue_read_keeps_the_edit_and_ignores_a_late_result() {
    let mut a = editor();
    let _ = a.queue_action(Action::Attach(Attachment::Paste));
    let key = a.current().followups.reading[0];
    let _ = a.queue_action(Action::CancelRead(key));
    let _ = a.queue_action(Action::Opened(key, Ok(Opened::Text(Some("late".into())))));
    assert!(a.current().followups.retry_read.is_some());
    let _ = a.queue_action(Action::Save);
    assert!(a.current().followups.editing.is_none());
    assert_eq!(a.current().followups.queue.rows()[0].text, "Sıradaki");
}

#[test]
fn paused_queue_only_forwards_explicit_live_requests() {
    let mut f = State::default();
    f.queue.add("first".into(), 1).unwrap();
    f.queue.add("live".into(), 1).unwrap();
    f.queue.pause();
    assert_eq!(f.next_steer(), None);
    f.request_steer(2);
    assert_eq!(f.next_steer(), Some(2));
    assert!(f.queue.paused);
    f.halt();
    assert_eq!(f.next_steer(), None);
}

#[test]
fn reading_finishes_in_the_background_while_another_tab_imports() {
    let mut a = editor();
    let _ = a.queue_action(Action::Attach(Attachment::Paste));
    let key = a.current().followups.reading[0];
    a.serial += 1;
    let mut other = Tab::new(a.serial, a.current().chat.clone(), "Other".into());
    other.followups.pending = Some(Action::Import);
    a.active = a.tabs.len();
    a.tabs.push(other);
    let _ = a.queue_action(Action::Opened(key, Ok(Opened::Text(Some("done".into())))));
    let f = &a.tabs[0].followups;
    assert!(f.reading.is_empty());
    assert!(f.editing.as_ref().unwrap().1.text().contains("done"));
}
