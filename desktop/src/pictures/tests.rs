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
fn enter_waits_for_the_end_of_a_paste() {
    let f = Folder::new("paste");
    let (mut a, asked) = app();
    let tab = a.current().id;
    let paste = |a: &mut App, ago: u64| {
        a.pasting = Some(Pasting {
            tab,
            send: false,
            since: Instant::now() - Duration::from_secs(ago),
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
