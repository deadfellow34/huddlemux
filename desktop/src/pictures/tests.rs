use super::*;
use crate::{
    follow::Action as Queue,
    testing::{Window, run},
    worker::{Handle, Input, Output, Wire},
};
use huddlemux_core::{
    connection::Connection,
    stream::{CommandInfo, Event},
};
use iced::widget::text_editor::Content;
use std::sync::mpsc::Receiver;

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("ortak-pictures-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn picture(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        image::RgbImage::new(6, 4).save(&path).unwrap();
        path
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// A Claude chat whose worker only takes notes.
fn app() -> (App, Receiver<Input>) {
    let (mut a, _) = App::new();
    let (worker, asked) = Handle::idle();
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.cwd = "/proje".into();
    t.worker = Some(worker);
    (a, asked)
}
/// Does the task and whatever the pictures ask for after it.
fn done(a: &mut App, task: Task<Msg>) {
    run(a, task, |m| matches!(m, Msg::Picture(_)))
}
fn drop(a: &mut App, paths: &[PathBuf]) {
    let task = a.update(Msg::Dropped(paths.to_vec()));
    done(a, task)
}
fn write(a: &mut App, text: &str) {
    a.tab().draft = Content::with_text(text)
}
fn names(shots: &[Shot]) -> Vec<String> {
    shots.iter().map(Shot::name).collect()
}
fn sent(asked: &Receiver<Input>) -> Message {
    let input = asked.try_recv().expect("a message that was sent");
    match input.cmd {
        Command::Send(message) => message,
        _ => panic!("not a message"),
    }
}
fn emit(a: &mut App, value: Output) {
    let (id, turn) = (a.current().id, a.current().turn);
    let _ = a.update(Msg::Wire(Wire {
        #[cfg(feature = "visual-test")]
        arrived: Instant::now(),
        id,
        turn,
        value,
    }));
}
fn end(a: &mut App, result: Result<(), String>) {
    let chat = Box::new(a.current().chat.clone());
    emit(a, Output::Done(chat, result))
}

#[test]
fn chosen_pictures_stand_in_their_order() {
    let f = Folder::new("order");
    let (mut a, _asked) = app();
    let (one, two) = (f.picture("b.png"), f.picture("a.png"));
    drop(&mut a, &[one.clone(), two]);
    assert_eq!(names(&a.current().pictures), ["b.png", "a.png"]);
    assert!(
        a.current()
            .pictures
            .iter()
            .all(|s| s.seen().unwrap().is_some())
    );
    // The same file again is no second picture.
    drop(&mut a, &[one]);
    assert_eq!(a.current().pictures.len(), 2);
    let first = a.current().pictures[0].key;
    let _ = a.update(Act::Remove(first).into());
    assert_eq!(names(&a.current().pictures), ["a.png"]);
}

#[test]
fn history_reads_each_path_once_and_shares_the_same_pixels() {
    use crate::app::Doc;
    use iced::widget::image::Handle as Image;
    use std::cell::Cell;

    let f = Folder::new("repeated");
    let (mut a, _asked) = app();
    let file = f.0.join("repeated.png");
    image::RgbaImage::new(480, 320).save(&file).unwrap();
    for _ in 0..12 {
        let mut doc = Doc::new(true, "Bak".into());
        doc.hold(kept(vec![file.clone()]));
        a.tab().docs.push(doc);
    }
    let updates = Cell::new(0);
    let task = a.current().read_pictures();
    run(&mut a, task, |msg| {
        assert!(matches!(msg, Msg::Picture(Act::Seen)));
        updates.set(updates.get() + 1);
        // Count this stream only, without dispatching unrelated app updates.
        false
    });
    assert_eq!(updates.get(), 1);
    let mut previews = a.current().docs.iter().map(|doc| {
        let view = doc.pictures[0].seen().flatten().unwrap();
        let Image::Rgba { pixels, .. } = &view.handle else {
            panic!("expected decoded pixels")
        };
        assert_eq!(pixels.len(), 480 * 320 * 4);
        (view.handle.id(), pixels.as_ptr())
    });
    let first = previews.next().unwrap();
    assert!(previews.all(|p| p == first));

    // A fresh read must see a newly written file, even while its old version
    // is still shown in the conversation.
    image::RgbImage::new(72, 40).save(&file).unwrap();
    a.tab().pictures = kept(vec![file]);
    let task = a.current().read_pictures();
    done(&mut a, task);
    let new = a.current().pictures[0].seen().flatten().unwrap();
    assert_eq!(new.size, (72, 40));
    assert_ne!(new.handle.id(), first.0);
}

#[test]
fn a_panorama_stays_inside_its_queue_tile_in_the_software_renderer() {
    use iced::{
        Color, Rectangle, Size, Theme,
        advanced::{
            Layout, Renderer as _,
            layout::Limits,
            renderer::{Headless, Style},
            widget::Tree,
        },
        mouse,
    };
    let f = Folder::new("tile");
    let file = f.0.join("wide.png");
    image::RgbaImage::from_pixel(480, 80, image::Rgba([255, 0, 0, 255]))
        .save(&file)
        .unwrap();
    let (mut app, _asked) = app();
    drop(&mut app, &[file]);
    let mut el = line(&app.current().pictures, app.ink()).unwrap();
    let mut tree = Tree::new(&el);
    let mut r = crate::testing::renderer();
    let size = Size::new(100., 40.);
    let viewport = Rectangle::with_size(size);
    let node = el
        .as_widget_mut()
        .layout(&mut tree, &r, &Limits::new(Size::ZERO, size));
    assert_eq!(node.size(), Size::new(22., 22.));
    r.reset(viewport);
    el.as_widget().draw(
        &tree,
        &mut r,
        &Theme::Dark,
        &Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &viewport,
    );
    let pixels = r.screenshot(Size::new(100, 40), 1., Color::BLACK);
    let red = |x: usize| pixels[4 * (11 * 100 + x)];
    assert_eq!(red(11), 255);
    assert_eq!(red(32), 0);
}

#[test]
fn scrolling_a_thousand_messages_releases_offscreen_previews() {
    let f = Folder::new("budget");
    let (mut a, _) = app();
    let file = f.picture("one.png");
    let t = a.tab();
    t.viewport = 800.;
    t.follow = true;
    for _ in 0..1000 {
        let mut doc = crate::app::Doc::new(true, "Bak".into());
        doc.hold(kept(vec![file.clone(); 4]));
        t.heights.push(140.);
        t.docs.push(doc);
    }
    let task = t.update_previews();
    done(&mut a, task);
    let decoded = |a: &App| {
        a.current()
            .docs
            .iter()
            .flat_map(|d| &d.pictures)
            .filter(|shot| shot.drawn())
            .count()
    };
    assert!((1..=PREVIEW_COUNT).contains(&decoded(&a)));
    let last = Arc::downgrade(&a.current().docs[999].pictures[0].look);
    assert!(last.upgrade().unwrap().get().is_some());
    let t = a.tab();
    t.follow = false;
    t.scroll = 140000.;
    let task = t.update_previews();
    done(&mut a, task);
    assert!(last.upgrade().is_none());
    assert!(a.current().docs[0].pictures[0].drawn());
    assert!((1..=PREVIEW_COUNT).contains(&decoded(&a)));
}

#[test]
fn discarded_attachments_need_no_decoder_or_redraw() {
    let f = Folder::new("closed");
    let (mut a, _asked) = app();
    a.tab().pictures = kept(vec![f.picture("one.png"), f.picture("two.png")]);
    let task = a.current().read_pictures();
    let first = Arc::downgrade(&a.current().pictures[0].look);
    a.tab().pictures.clear();
    assert!(first.upgrade().is_none());
    run(&mut a, task, |_| {
        panic!("there are no previews left to draw")
    });
}

#[test]
fn what_is_no_picture_stays_out_and_says_why() {
    let f = Folder::new("wrong");
    let (mut a, _asked) = app();
    let (words, good) = (f.0.join("not.png"), f.picture("iyi.png"));
    std::fs::write(&words, "bir metin").unwrap();
    drop(&mut a, &[words, good]);
    assert_eq!(names(&a.current().pictures), ["iyi.png"]);
    assert!(
        a.current().error.contains("not.png"),
        "{}",
        a.current().error
    );
    a.tab().error.clear();
    let many: Vec<_> = (0..12).map(|n| f.picture(&format!("{n}.png"))).collect();
    drop(&mut a, &many);
    assert_eq!(a.current().pictures.len(), picture::MOST);
    assert!(
        a.current().error.contains("en çok 10"),
        "{}",
        a.current().error
    );
}

#[test]
fn a_message_takes_its_pictures_along() {
    let f = Folder::new("send");
    let (mut a, asked) = app();
    drop(&mut a, &[f.picture("ekran.png")]);
    write(&mut a, "Bu ne?");
    let _ = a.update(Msg::Send);
    let message = sent(&asked);
    assert_eq!(message.text, "Bu ne?");
    assert_eq!(names(&message.pictures), ["ekran.png"]);
    let t = a.current();
    assert!(t.pictures.is_empty() && t.draft.is_empty());
    let doc = t.docs.iter().find(|d| d.user).unwrap();
    assert_eq!(names(&doc.pictures), ["ekran.png"]);
    // The next one has none.
    end(&mut a, Ok(()));
    write(&mut a, "Peki bu?");
    let _ = a.update(Msg::Send);
    assert!(sent(&asked).pictures.is_empty());
}

#[test]
fn editing_a_sent_message_keeps_its_photos_and_leaves_the_old_draft_alone() {
    let f = Folder::new("edit-sent");
    let (mut a, asked) = app();
    let old = a.current().id;
    drop(&mut a, &[f.picture("original.png")]);
    write(&mut a, "Bu ne?");
    let _ = a.update(Msg::Send);
    sent(&asked);
    end(&mut a, Ok(()));
    write(&mut a, "yarım");
    drop(&mut a, &[f.picture("draft.png")]);

    let _ = a.update(crate::branch::Act::From(0, true).into());
    let tab = a.current().id;
    assert_ne!(tab, old);
    assert_eq!(a.current().draft.text().trim(), "Bu ne?");
    assert_eq!(names(&a.current().pictures), ["original.png"]);
    let texts = Window::new().texts(&a);
    assert!(
        texts.iter().any(|s| s == "Fotoğraf veya dosya ekle…"),
        "{texts:?}"
    );

    // A stale picker from a different chat must not add to the edit.
    let task = a.update(Act::Picked(old, vec![f.picture("stale.png")]).into());
    done(&mut a, task);
    let task = a.update(Act::Picked(tab, vec![f.picture("picker.png")]).into());
    done(&mut a, task);
    let pasted = paste::Found::Picture(f.picture("clipboard.png"));
    let task = a.update(Act::Pasted(tab, Ok(pasted)).into());
    done(&mut a, task);
    assert_eq!(
        names(&a.current().pictures),
        ["original.png", "picker.png", "clipboard.png"]
    );
    let key = a.current().pictures[0].key;
    let _ = a.update(Act::Remove(key).into());
    let (worker, edited) = Handle::idle();
    a.tab().worker = Some(worker);
    let _ = a.update(Msg::Send);
    let message = sent(&edited);
    assert_eq!(message.text, "Bu ne?");
    assert_eq!(names(&message.pictures), ["picker.png", "clipboard.png"]);

    let first = a.tabs.iter().find(|t| t.id == old).unwrap();
    assert_eq!(names(&first.docs[0].pictures), ["original.png"]);
    assert_eq!(first.draft.text().trim(), "yarım");
    assert_eq!(names(&first.pictures), ["draft.png"]);
}

#[test]
fn pictures_alone_are_a_message() {
    let f = Folder::new("alone");
    let (mut a, asked) = app();
    let _ = a.update(Msg::Send);
    assert!(asked.try_recv().is_err(), "nothing to send");
    drop(&mut a, &[f.picture("a.png")]);
    let _ = a.update(Msg::Send);
    assert_eq!(sent(&asked).text, ONE);
    end(&mut a, Ok(()));
    drop(&mut a, &[f.picture("a.png"), f.picture("b.png")]);
    let _ = a.update(Msg::Send);
    assert_eq!(sent(&asked).text, MANY);
}

#[test]
fn a_chat_that_takes_no_pictures_keeps_them_in_the_box() {
    let f = Folder::new("api");
    let (mut a, asked) = app();
    drop(&mut a, &[f.picture("a.png")]);
    write(&mut a, "Bu ne?");
    a.tab().chat.connection = Connection::Anthropic;
    let _ = a.update(Msg::Send);
    assert!(asked.try_recv().is_err());
    let t = a.current();
    assert_eq!((t.pictures.len(), t.draft.text().trim()), (1, "Bu ne?"));
    assert!(t.error.contains("API"), "{}", t.error);
    // Another one is not even opened.
    a.tab().error.clear();
    drop(&mut a, &[f.picture("b.png")]);
    assert_eq!(a.current().pictures.len(), 1);
    assert!(a.current().error.contains("API"));
}

#[test]
fn an_agent_that_takes_no_pictures_gets_the_name() {
    let f = Folder::new("agent");
    let (mut a, _asked) = app();
    let picture = f.picture("a.png");
    a.tab().chat.cwd = f.0.clone();
    a.tab().chat.connection = Connection::LocalAcp(huddlemux_core::connection::Profile::OpenCode);
    // Until it has told, nobody knows.
    assert!(a.no_pictures().is_none());
    a.tab().sees = Some(false);
    drop(&mut a, &[picture]);
    assert!(a.current().pictures.is_empty());
    assert_eq!(a.current().draft.text().trim(), "@a.png");
}

#[test]
fn a_waiting_message_keeps_its_pictures() {
    let f = Folder::new("queue");
    let (mut a, asked) = app();
    write(&mut a, "İlk");
    let _ = a.update(Msg::Send);
    sent(&asked);
    a.tab().followups.can_steer = true;
    for name in ["a.png", "b.png"] {
        drop(&mut a, &[f.picture(name)]);
        write(&mut a, name);
        // A direction carries no pictures, so it waits instead.
        let _ = a.update(Msg::Queue(Queue::Now));
        assert!(a.current().followups.direction.is_none());
        assert!(a.current().pictures.is_empty() && a.current().draft.is_empty());
    }
    let ids: Vec<_> = a
        .current()
        .followups
        .queue
        .rows()
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(names(a.current().followups.pictures(ids[1])), ["b.png"]);
    // It cannot go into the answer either.
    let _ = a.update(Msg::Queue(Queue::Into(ids[1])));
    assert!(a.current().followups.direction.is_none());
    let _ = a.update(Msg::Queue(Queue::Remove(ids[1])));
    assert!(a.current().followups.pictures(ids[1]).is_empty());
    // What is being written does not mix with it.
    drop(&mut a, &[f.picture("c.png")]);
    end(&mut a, Ok(()));
    let _ = a.dequeue();
    let message = sent(&asked);
    assert_eq!(
        (message.text.as_str(), names(&message.pictures)),
        ("a.png", vec!["a.png".into()])
    );
    assert_eq!(names(&a.current().pictures), ["c.png"]);
    assert!(a.current().followups.pictures(ids[0]).is_empty());
}

#[test]
fn a_message_that_was_not_sent_says_why_and_comes_back() {
    let f = Folder::new("refused");
    let (mut a, asked) = app();
    drop(&mut a, &[f.picture("a.png")]);
    write(&mut a, "Bu ne?");
    let _ = a.update(Msg::Send);
    sent(&asked);
    let why = "a.png okunamadı. Taşınmış ya da silinmiş olabilir.";
    emit(&mut a, Output::Notice(Event::Notice(why.into())));
    end(&mut a, Err(why.into()));
    assert!(a.current().notice.is_empty(), "it stands on the card");
    let mut w = Window::new();
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == why), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Mesajın gönderilmedi."));
    w.settle_on(&mut a, "Düzenle");
    assert_eq!(a.current().draft.text().trim(), "Bu ne?");
    assert_eq!(names(&a.current().pictures), ["a.png"]);
    // Another failure keeps the words it had.
    let _ = a.update(Msg::Send);
    sent(&asked);
    emit(&mut a, Output::Notice(Event::Notice("Bağlanılıyor".into())));
    end(&mut a, Err("Yanıt gelmedi.".into()));
    let last = a.current().docs.last().unwrap();
    assert!(last.attempt.as_ref().unwrap().refusal.is_none());
}

#[test]
fn enter_waits_for_all_picker_and_drop_reads_then_sends_only_once() {
    let f = Folder::new("wait-files");
    let (mut a, asked) = app();
    let tab = a.current().id;
    write(&mut a, "İkisine bak");
    let first = a.update(Act::Picked(tab, vec![f.picture("first.png")]).into());
    let last = a.update(Msg::Dropped(vec![f.picture("last.png")]));
    let _ = a.update(Msg::Send);
    let _ = a.update(Msg::Send);
    assert!(asked.try_recv().is_err());
    done(&mut a, last);
    assert!(asked.try_recv().is_err());
    done(&mut a, first);
    let message = sent(&asked);
    assert_eq!(message.text, "İkisine bak");
    assert_eq!(names(&message.pictures), ["first.png", "last.png"]);
    assert!(a.current().pictures.is_empty() && asked.try_recv().is_err());
}

#[test]
fn a_later_drop_cannot_ride_on_a_delayed_enter() {
    let f = Folder::new("wait-later-drop");
    let (mut a, asked) = app();
    write(&mut a, "İlkine bak");
    let first = a.update(Msg::Dropped(vec![f.picture("first.png")]));
    let _ = a.update(Msg::Send);
    assert!(a.current().opening.delayed());
    let other = a.update(Msg::Dropped(vec![f.picture("private.png")]));
    done(&mut a, other);
    done(&mut a, first);
    assert!(asked.try_recv().is_err());
    assert_eq!(names(&a.current().pictures), ["first.png", "private.png"]);
    let _ = a.update(Msg::Send);
    assert_eq!(sent(&asked).pictures.len(), 2);
}

#[test]
fn removing_a_picture_cancels_a_delayed_enter() {
    let f = Folder::new("wait-remove");
    let (mut a, asked) = app();
    write(&mut a, "İkisini karşılaştır");
    drop(&mut a, &[f.picture("old.png")]);
    let old = a.current().pictures[0].key;
    let read = a.update(Msg::Dropped(vec![f.picture("other.png")]));
    let _ = a.update(Msg::Send);
    assert!(a.current().opening.delayed());
    let _ = a.update(Act::Remove(old).into());
    done(&mut a, read);
    assert!(asked.try_recv().is_err());
    assert_eq!(names(&a.current().pictures), ["other.png"]);
    assert_eq!(a.current().draft.text(), "İkisini karşılaştır");
}

#[test]
fn a_failed_read_or_changed_draft_cancels_an_early_send() {
    let f = Folder::new("wait-failed");
    let (mut a, asked) = app();
    write(&mut a, "Bak");
    let read = a.update(Msg::Dropped(vec![
        f.0.join("missing.png"),
        f.picture("ok.png"),
    ]));
    let _ = a.update(Msg::Send);
    done(&mut a, read);
    assert!(asked.try_recv().is_err());
    assert!(a.current().error.contains("missing.png"));
    assert_eq!(names(&a.current().pictures), ["ok.png"]);
    let read = a.update(Msg::Dropped(vec![f.picture("extra.png")]));
    let _ = a.update(Msg::Send);
    write(&mut a, "Henüz bitmedi");
    done(&mut a, read);
    assert!(asked.try_recv().is_err());
    assert_eq!(names(&a.current().pictures), ["ok.png", "extra.png"]);
    let _ = a.update(Msg::Send);
    assert_eq!(sent(&asked).text, "Henüz bitmedi");
}

#[test]
fn a_background_read_never_sends_from_the_new_tab() {
    let f = Folder::new("wait-tab");
    let (mut a, asked) = app();
    let tab = a.current().id;
    write(&mut a, "Bir");
    let read = a.update(Msg::Dropped(vec![f.picture("one.png")]));
    let _ = a.update(Msg::Send);
    let _ = a.update(Msg::New(Connection::Claude));
    assert_ne!(a.current().id, tab);
    let (worker, second) = Handle::idle();
    a.tab().worker = Some(worker);
    write(&mut a, "İki");
    done(&mut a, read);
    assert!(asked.try_recv().is_err() && second.try_recv().is_err());
    assert!(a.current().pictures.is_empty());
    let first = a.tabs.iter().find(|t| t.id == tab).unwrap();
    assert_eq!(names(&first.pictures), ["one.png"]);
}

#[test]
fn the_queue_shortcut_waits_for_a_drop_too() {
    let f = Folder::new("wait-queue");
    let (mut a, asked) = app();
    write(&mut a, "İlk");
    let _ = a.update(Msg::Send);
    sent(&asked);
    a.tab().followups.can_steer = true;
    write(&mut a, "Bak");
    let read = a.update(Msg::Dropped(vec![f.picture("queue.png")]));
    let _ = a.update(Msg::Queue(Queue::Now));
    assert!(a.current().followups.queue.rows().is_empty());
    done(&mut a, read);
    let f = &a.current().followups;
    assert!(f.direction.is_none());
    assert_eq!(names(f.pictures(f.queue.rows()[0].id)), ["queue.png"]);
    assert!(a.current().pictures.is_empty());
}

#[test]
fn enter_waits_for_the_end_of_a_paste() {
    let f = Folder::new("paste");
    let (mut a, asked) = app();
    let tab = a.current().id;
    let paste = |a: &mut App, ago: u64| {
        a.pasting = Some(Pasting {
            tab,
            key: next(),
            since: Instant::now() - Duration::from_secs(ago),
            next: Default::default(),
        })
    };
    write(&mut a, "Bu ne?");
    paste(&mut a, 0);
    let _ = a.update(Msg::Send);
    assert!(asked.try_recv().is_err());
    let found = paste::Found::Picture(f.picture("a.png"));
    let task = a.update(Act::Pasted(tab, Ok(found)).into());
    done(&mut a, task);
    let message = sent(&asked);
    assert_eq!(
        (message.text.as_str(), message.pictures.len()),
        ("Bu ne?", 1)
    );
    end(&mut a, Ok(()));
    // A clipboard that never answers holds nothing up.
    write(&mut a, "Devam");
    paste(&mut a, 60);
    let _ = a.update(Msg::Send);
    assert_eq!(sent(&asked).text, "Devam");
}

#[test]
fn editing_while_enter_waits_for_a_paste_keeps_the_new_draft() {
    let f = Folder::new("paste-edit");
    let (mut a, asked) = app();
    let tab = a.current().id;
    write(&mut a, "Bak");
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Msg::Send);
    let _ = a.update(Msg::Edit(Action::Edit(Edit::Insert('Z'))));
    let found = paste::Found::Picture(f.picture("one.png"));
    let task = a.update(Act::Pasted(tab, Ok(found)).into());
    done(&mut a, task);
    assert!(asked.try_recv().is_err());
    assert!(a.current().draft.text().contains('Z'));
    assert_eq!(names(&a.current().pictures), ["one.png"]);
    assert!(!a.current().opening.delayed());
}

#[test]
fn the_other_send_shortcut_waits_for_the_text_and_picture_once() {
    let f = Folder::new("paste-queue");
    let (mut a, asked) = app();
    let tab = a.current().id;
    write(&mut a, "İlk");
    let _ = a.update(Msg::Send);
    sent(&asked);
    a.tab().followups.can_steer = true;
    a.prefs.direct = true;
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Msg::Queue(Queue::Now));
    let _ = a.update(Msg::Queue(Queue::Now));
    let _ = a.update(Act::Text(tab, Some("Sonra".into())).into());
    assert!(a.current().followups.queue.rows().is_empty());
    let found = paste::Found::Picture(f.picture("next.png"));
    let task = a.update(Act::Pasted(tab, Ok(found)).into());
    done(&mut a, task);
    let waiting = &a.current().followups;
    assert!(waiting.direction.is_none());
    assert_eq!(waiting.queue.rows().len(), 1);
    let row = &waiting.queue.rows()[0];
    assert_eq!(row.text, "Sonra");
    assert_eq!(names(waiting.pictures(row.id)), ["next.png"]);
    assert!(a.current().draft.is_empty() && asked.try_recv().is_err());
}

#[test]
fn a_late_clipboard_reply_cannot_send_the_next_paste() {
    let (mut a, asked) = app();
    let tab = a.current().id;
    let _ = a.update(Act::Plain.into());
    let old = a.pasting.as_mut().unwrap();
    old.since = Instant::now() - Duration::from_secs(60);
    let key = old.key;
    let _ = a.update(Act::Plain.into());
    let _ = a.update(Msg::Send);
    let stale = Act::Typed(tab, Some("old".into()));
    let _ = a.update(Act::Clipboard(key, Box::new(stale)).into());
    assert!(a.current().draft.is_empty() && asked.try_recv().is_err());
    let _ = a.update(Act::Typed(tab, Some("new".into())).into());
    assert_eq!(sent(&asked).text, "new");
}

#[test]
fn a_timed_out_clipboard_cannot_hold_a_later_drop_or_change_its_message() {
    let f = Folder::new("paste-expired");
    for early in [false, true] {
        let (mut a, asked) = app();
        let tab = a.current().id;
        let _ = a.update(Act::Paste.into());
        let old = a.pasting.as_mut().unwrap();
        old.since = Instant::now() - Duration::from_secs(60);
        let key = old.key;
        write(&mut a, "Sonra");
        let read = a.update(Msg::Dropped(vec![f.picture("later.png")]));
        let _ = a.update(Msg::Send);
        let stale = || Act::Clipboard(key, Box::new(Act::Typed(tab, Some("stale".into()))));
        if early {
            let _ = a.update(stale().into());
        }
        done(&mut a, read);
        let message = sent(&asked);
        assert_eq!(message.text, "Sonra");
        assert_eq!(names(&message.pictures), ["later.png"]);
        if !early {
            let _ = a.update(stale().into());
        }
        assert!(a.current().draft.is_empty() && !a.current().opening.pending());
        assert!(asked.try_recv().is_err());
    }
}

#[test]
fn a_document_refused_by_the_chat_cancels_the_waiting_shortcut() {
    let (mut a, asked) = app();
    a.tab().chat.connection = Connection::Anthropic;
    let tab = a.current().id;
    write(&mut a, "Belgeye bak");
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Msg::Queue(Queue::Now));
    assert!(a.current().opening.delayed());
    let files = paste::Found::Files(vec!["notes.txt".into()]);
    let task = a.update(Act::Pasted(tab, Ok(files)).into());
    done(&mut a, task);
    assert!(asked.try_recv().is_err() && !a.current().opening.pending());
    assert!(a.current().error.contains("API"));
    assert_eq!(a.current().draft.text().trim(), "Belgeye bak");
}

#[test]
fn a_second_paste_waits_for_the_first_and_both_go_along_in_order() {
    let f = Folder::new("paste-twice");
    let (mut a, asked) = app();
    let tab = a.current().id;
    write(&mut a, "Bak");
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Msg::Send);
    let found = paste::Found::Picture(f.picture("first.png"));
    let task = a.update(Act::Pasted(tab, Ok(found)).into());
    done(&mut a, task);
    assert!(asked.try_recv().is_err(), "sent without the second picture");
    assert!(a.pastes());
    let found = paste::Found::Picture(f.picture("second.png"));
    let task = a.update(Act::Pasted(tab, Ok(found)).into());
    done(&mut a, task);
    let message = sent(&asked);
    assert_eq!(names(&message.pictures), ["first.png", "second.png"]);
    assert!(!a.pastes());
}

#[test]
fn a_picture_pasted_right_after_a_text_comes_too_and_also_after_a_failed_paste() {
    let f = Folder::new("paste-mixed");
    let (mut a, _asked) = app();
    let tab = a.current().id;
    write(&mut a, "");
    let _ = a.update(Act::Plain.into());
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Act::Typed(tab, Some("önce bu".into())).into());
    assert!(a.pastes(), "the picture is forgotten");
    let _ = a.update(Act::Pasted(tab, Err("Panodaki görsel okunamadı.".into())).into());
    assert_eq!(a.current().error, "Panodaki görsel okunamadı.");
    assert!(a.pastes(), "the last one is forgotten");
    let found = paste::Found::Picture(f.picture("a.png"));
    let task = a.update(Act::Pasted(tab, Ok(found)).into());
    done(&mut a, task);
    assert_eq!(a.current().draft.text().trim_end(), "önce bu");
    assert_eq!(names(&a.current().pictures), ["a.png"]);
}

#[test]
fn a_pasted_picture_stays_with_its_chat_when_another_one_is_opened_meanwhile() {
    let f = Folder::new("paste-tab");
    let (mut a, _asked) = app();
    let tab = a.current().id;
    write(&mut a, "Bir");
    let _ = a.update(Act::Paste.into());
    let _ = a.update(Msg::New(Connection::Claude));
    let other = a.current().id;
    assert_ne!(other, tab);
    let _ = a.update(Act::Paste.into());
    let found = paste::Found::Picture(f.picture("one.png"));
    let task = a.update(Act::Pasted(tab, Ok(found)).into());
    done(&mut a, task);
    assert_eq!(a.current().id, other);
    assert!(a.current().pictures.is_empty() && a.pastes());
    let first = a.tabs.iter().find(|t| t.id == tab).unwrap();
    assert_eq!(names(&first.pictures), ["one.png"]);
    let found = paste::Found::Files(vec![f.picture("two.png")]);
    let task = a.update(Act::Pasted(other, Ok(found)).into());
    done(&mut a, task);
    assert_eq!(names(&a.current().pictures), ["two.png"]);
}

#[test]
fn pasted_text_goes_to_its_own_chat() {
    let (mut a, _asked) = app();
    let tab = a.current().id;
    write(&mut a, "");
    let _ = a.update(Act::Text(tab, Some("iki\nsatır".into())).into());
    assert_eq!(a.current().draft.text().trim_end(), "iki\nsatır");
    let _ = a.update(Msg::New(Connection::Claude));
    assert_ne!(a.current().id, tab);
    let _ = a.update(Act::Text(tab, Some(" daha".into())).into());
    assert!(a.current().draft.is_empty());
    let first = a.tabs.iter().find(|t| t.id == tab).unwrap();
    assert_eq!(first.draft.text().trim_end(), "iki\nsatır daha");
}

#[test]
fn a_picture_opens_in_the_whole_window() {
    let f = Folder::new("viewer");
    let (mut a, _asked) = app();
    drop(&mut a, &[f.picture("a.png"), f.picture("b.png")]);
    assert!(!a.walks_pictures());
    let task = a.update(Act::Show(Source::Box, 0).into());
    done(&mut a, task);
    let mut w = Window::new();
    let sees = |w: &mut Window, a: &App, part: &str| w.texts(a).iter().any(|t| t == part);
    assert!(a.walks_pictures() && sees(&mut w, &a, "1 / 2") && sees(&mut w, &a, "6 × 4"));
    let _ = a.update(Act::Step(false).into());
    assert!(
        sees(&mut w, &a, "1 / 2"),
        "there is nothing before the first"
    );
    let _ = a.update(Act::Step(true).into());
    let _ = a.update(Act::Step(true).into());
    assert!(sees(&mut w, &a, "2 / 2") && sees(&mut w, &a, "b.png"));
    // Nothing is sent or dropped behind it.
    let _ = a.update(Msg::Send);
    assert_eq!((a.current().pictures.len(), a.current().busy), (2, false));
    let _ = a.update(Msg::Escape);
    assert!(a.current().viewer.is_none() && !sees(&mut w, &a, "2 / 2"));
    let _ = a.update(Act::Show(Source::Doc(9), 0).into());
    let _ = a.update(Act::Show(Source::Box, 9).into());
    assert!(a.current().viewer.is_none());
}

#[test]
fn a_picture_does_not_take_the_keyboard_from_the_words() {
    let f = Folder::new("focus");
    let (mut a, _asked) = app();
    a.left = false;
    let mut w = Window::new();
    w.focus(&a);
    assert!(w.focused(&a));
    drop(&mut a, &[f.picture("a.png")]);
    assert!(w.focused(&a), "with a picture");
    a.tab().pictures.clear();
    assert!(w.focused(&a), "without it again");
}

#[test]
fn files_over_the_window_are_told_where_they_go() {
    let (mut a, _asked) = app();
    let mut w = Window::new();
    let mut told = |a: &App| w.texts(a).iter().any(|t| t == "Mesaja eklemek için bırak");
    let _ = a.update(Act::Over(true).into());
    assert!(told(&a));
    let _ = a.update(Act::Over(false).into());
    assert!(!told(&a));
    let _ = a.update(Act::Over(true).into());
    let _ = a.update(Msg::Dropped(vec!["/proje/a.rs".into()]));
    assert!(!a.held && a.current().draft.text().contains("@a.rs"));
    a.page = Page::Settings;
    let _ = a.update(Act::Over(true).into());
    assert!(!a.held);
}

#[test]
fn an_order_of_ortak_leaves_the_pictures_in_the_box() {
    let f = Folder::new("compact");
    let (mut a, asked) = app();
    write(&mut a, "İlk");
    let _ = a.update(Msg::Send);
    sent(&asked);
    end(&mut a, Ok(()));
    a.tab().commands = vec![CommandInfo {
        name: "compact".into(),
        ..Default::default()
    }];
    drop(&mut a, &[f.picture("a.png")]);
    write(&mut a, "yarım");
    let _ = a.update(crate::details::Act::Compact.into());
    let order = sent(&asked);
    assert_eq!((order.text.as_str(), order.pictures.len()), ("/compact", 0));
    let t = a.current();
    assert_eq!((t.draft.text().trim(), t.pictures.len()), ("yarım", 1));
}

#[test]
fn an_old_message_tells_how_many_pictures_it_had() {
    let (mut a, _asked) = app();
    let old = |text: &str, pictures| huddlemux_core::chat::Message {
        user: true,
        text: text.into(),
        pictures,
        ..Default::default()
    };
    a.tab().docs = vec![
        crate::app::Doc::from_message(old("Bak", 2)),
        crate::app::Doc::from_message(old("[Görsel]", 0)),
    ];
    a.tab().reflow();
    let texts = Window::new().texts(&a);
    assert!(
        texts.iter().any(|t| t == "2 görselle gönderildi"),
        "{texts:?}"
    );
    assert_eq!(texts.iter().filter(|t| t.contains("gönderildi")).count(), 1);
}

#[test]
fn cancelling_deferred_enter_keeps_the_file_without_sending() {
    let f = Folder::new("wait-cancel");
    let (mut a, asked) = app();
    let tab = a.current().id;
    write(&mut a, "Bak");
    let read = a.update(Msg::Dropped(vec![f.picture("later.png")]));
    let _ = a.update(Msg::Send);
    assert!(a.current().opening.delayed());
    assert_eq!(a.switch_blocker(), Some("Dosyalar okunuyor…"));
    let _ = a.update(Act::CancelSend(tab).into());
    done(&mut a, read);
    assert!(asked.try_recv().is_err());
    assert_eq!(names(&a.current().pictures), ["later.png"]);
    assert_eq!(a.current().draft.text(), "Bak");
}
