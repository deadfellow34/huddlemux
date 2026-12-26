use super::*;
use crate::testing::run;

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
