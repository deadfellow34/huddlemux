use super::*;
use crate::{app::Page, pictures::Act, shared::tests::Home, testing::Window};
use huddlemux_core::connection::Connection;
use iced::widget::text_editor::Content;

/// A folder of a test, and the words that ask for it.
fn folder(home: &Home, name: &str) -> (PathBuf, String) {
    let dir = home.0.join(name);
    fs::create_dir_all(&dir).unwrap();
    let words = asked(dir.to_str()).unwrap();
    (dir, words)
}
fn app(project: &Path) -> App {
    let (mut a, _) = App::new();
    a.ready = true;
    a.tab().chat.cwd = project.into();
    a
}
/// The place of the window that others find.
pub(crate) fn first(home: &Home) -> Place {
    system::private(&home.0.join("locks")).unwrap();
    let place = enter(home.0.clone(), None, false, LOOK).unwrap();
    assert!(place.first());
    place
}
/// Whether starting Ortak again opens a second window.
pub(crate) fn room_for_another(home: &Home) -> bool {
    Post::take(&home.0, AWAY).is_some()
}
/// The same place, but Windows has started Ortak.
pub(crate) fn with_the_session(place: Place) -> Place {
    Place {
        quiet: true,
        ..place
    }
}
fn here(a: &App) -> &Path {
    &a.current().chat.cwd
}
fn told(a: &App) -> String {
    a.toast.as_ref().map_or(String::new(), |t| format!("{t:?}"))
}

#[test]
fn the_argument_is_a_folder_of_this_computer_or_nothing() {
    let home = Home::new("argument");
    let (dir, words) = folder(&home, "Şule’nin projesi");
    assert_eq!(Errand::read(&words), Errand::Folder(dir.clone()));
    // Windows starts Ortak with the first one for the click on an old notification.
    for option in ["-Embedding", "--ssh", "-", "", "--folder=/tmp"] {
        assert_eq!(asked(Some(option)), None, "{option}");
    }
    assert_eq!(asked(None), None);
    assert_eq!(Errand::read(&asked(Some("--new")).unwrap()), Errand::New);
    let file = home.0.join("not.txt");
    fs::write(&file, "").unwrap();
    let gone = home.0.join("yok");
    let odd = |word: &str| match Errand::read(&asked(Some(word)).unwrap()) {
        Errand::Odd(why) => why,
        other => panic!("{word} {other:?}"),
    };
    assert!(odd(file.to_str().unwrap()).ends_with("bir klasör değil."));
    assert!(odd(gone.to_str().unwrap()).ends_with("bulunamadı."));
    // Nobody looks at the disk for these: that alone would reach another computer.
    for net in [
        r"\\sunucu\ortak",
        "//sunucu/ortak",
        r"\\?\UNC\sunucu\ortak",
        r"\/sunucu\a",
    ] {
        let why = local(net).unwrap_err();
        assert!(why.contains("ağda duruyor"), "{net} {why}");
    }
    // What another run writes is read with the same doubt.
    for words in ["", "[]", "\u{0}", r#"{"folder":7}"#, r#"{"later":true}"#] {
        assert_eq!(Errand::read(words), Errand::Show, "{words}");
    }
    let relative = r#"{"folder":"src"}"#;
    assert!(matches!(Errand::read(relative), Errand::Odd(_)));
}
#[test]
fn a_whole_drive_keeps_its_last_sign() {
    let words = asked(Some("C:\"")).unwrap();
    let words: Value = serde_json::from_str(&words).unwrap();
    let dir = words["folder"].as_str().unwrap();
    assert!(dir.ends_with(r"C:\"), "{dir}");
}
#[test]
fn a_folder_goes_to_the_window_that_is_open() {
    let home = Home::new("arrive");
    system::private(&home.0.join("locks")).unwrap();
    let (_, words) = folder(&home, "kargo");
    let wait = LOOK * 10;
    let first = enter(home.0.clone(), None, false, wait).unwrap();
    assert!(first.post.is_some() && first.wants.is_empty());
    // A run without a folder is another window.
    let other = enter(home.0.clone(), None, false, wait).unwrap();
    assert!(other.post.is_none());
    let (dir, said) = (home.0.clone(), words.clone());
    let second = thread::spawn(move || enter(dir, Some(said), false, wait).is_none());
    let call = Post::call(&home.0, USUAL);
    let since = Instant::now();
    let heard = loop {
        if let Some(words) = crate::post::answer(&call) {
            break words;
        }
        assert!(since.elapsed() < wait, "nobody called");
        thread::sleep(LOOK / 20)
    };
    assert_eq!(heard, words);
    assert!(second.join().unwrap(), "it opens no window");
    // Nobody answers: then it opens one, and the call does not stay.
    let third = enter(home.0.clone(), Some(words.clone()), false, LOOK / 4).unwrap();
    assert!(third.post.is_none() && third.wants.len() == 1);
    assert!(!call.exists());
    // The first one closes at this moment: the new one takes its place.
    let dir = home.0.clone();
    let fourth = thread::spawn(move || enter(dir, Some(words), false, wait));
    thread::sleep(LOOK / 4);
    drop(first);
    let fourth = fourth.join().unwrap().unwrap();
    assert!(fourth.post.is_some() && fourth.wants.len() == 1);
    // And another window has it after that.
    let mut a = app(&home.0);
    let _ = a.settle_place(other);
    let _ = a.take_place();
    assert!(a.place.post.is_none());
    drop(fourth);
    let _ = a.update(Msg::Window(true));
    assert!(a.place.post.is_some());
}
#[test]
fn a_window_out_of_sight_comes_back_instead_of_a_second_one() {
    let home = Home::new("away");
    let mut there = first(&home);
    there.set_away(true);
    let dir = home.0.clone();
    let again = thread::spawn(move || enter(dir, None, false, LOOK * 10).is_none());
    let since = Instant::now();
    let call = Post::call(&home.0, USUAL);
    let words = loop {
        if let Some(words) = crate::post::answer(&call) {
            break words;
        }
        assert!(since.elapsed() < LOOK * 10, "nobody called");
        thread::sleep(LOOK / 20)
    };
    assert_eq!(Errand::read(&words), Errand::Show);
    assert!(again.join().unwrap(), "it opens no window");
    // In sight again: whoever starts Ortak now wants another one.
    there.set_away(false);
    assert!(enter(home.0.clone(), None, false, LOOK).is_some());
    // Windows starts Ortak with the session, and it runs already.
    assert!(enter(home.0.clone(), None, true, LOOK).is_none());
}
#[test]
fn it_begins_a_chat_there_and_leaves_what_is_written() {
    let home = Home::new("errand");
    let (one, _) = folder(&home, "bir");
    let (two, _) = folder(&home, "iki");
    let mut a = app(&one);
    // An empty page moves there.
    let _ = a.update(Msg::Arrive(Errand::Folder(two.clone())));
    assert_eq!((a.tabs.len(), here(&a)), (1, two.as_path()));
    a.tab().draft = Content::with_text("Yarım mesaj");
    a.page = Page::Settings;
    let _ = a.update(Msg::Arrive(Errand::Folder(one.clone())));
    assert_eq!((a.tabs.len(), a.page), (2, Page::Chat));
    assert_eq!(here(&a), one);
    assert!(a.current().welcome() && a.current().blank());
    assert_eq!(a.tabs[0].draft.text().trim_end(), "Yarım mesaj");
    assert_eq!(a.tabs[0].chat.cwd, two);
    // From the menu of the icon: nothing is written there, so this page is the new chat.
    let _ = a.update(Msg::Arrive(Errand::New));
    assert_eq!((a.tabs.len(), here(&a)), (2, one.as_path()));
    a.tab().draft = Content::with_text("Yarım");
    let _ = a.update(Msg::Arrive(Errand::New));
    assert_eq!((a.tabs.len(), here(&a)), (3, one.as_path()));
    let _ = a.update(Msg::Arrive(Errand::Odd("x bulunamadı.".into())));
    assert!(told(&a).contains("x bulunamadı."));
}
#[test]
fn what_comes_before_the_settings_waits_for_them() {
    let home = Home::new("early");
    let (dir, words) = folder(&home, "proje");
    let mut a = App::new().0;
    let place = Place {
        wants: vec![Errand::read(&words)],
        ..Place::default()
    };
    let _ = a.settle_place(place);
    let _ = a.update(Msg::Arrive(Errand::Show));
    assert!(here(&a).as_os_str().is_empty());
    let read = Default::default();
    let _ = a.update(Msg::Init(read));
    assert_eq!(here(&a), dir);
    assert!(a.place.wants.is_empty());
}
#[test]
fn a_call_during_quiet_startup_brings_the_window_back_after_settings() {
    for request in [None, Some(Errand::Show), Some(Errand::New)] {
        let home = Home::new("early-tray");
        let mut a = App::new().0;
        let _ = a.settle_place(with_the_session(first(&home)));
        a.prefs.outside.stays = true;
        let _ = a.first_look(false);
        assert!(a.away() && !room_for_another(&home));
        if let Some(errand) = request.clone() {
            let _ = a.update(Msg::Arrive(errand));
        }
        let mut read = Box::new((crate::platform::Prefs::default(), Default::default()));
        read.0.outside.stays = true;
        let _ = a.update(Msg::Init(read));
        assert_eq!(a.away(), request.is_none(), "{request:?}");
        assert_eq!(room_for_another(&home), request.is_some());
    }
}
#[test]
fn a_folder_dropped_on_an_empty_page_becomes_the_project() {
    let home = Home::new("drop");
    let (dir, _) = folder(&home, "kargo");
    let (other, _) = folder(&home, "liste");
    let mut a = app(Path::new(""));
    let mut w = Window::new();
    let mut says = |a: &App, words: &str| w.texts(a).iter().any(|t| t.contains(words));
    let _ = a.update(Act::Over(true).into());
    assert!(says(&a, "Projeyi açmak için klasörünü bırak"));
    let _ = a.update(Msg::Dropped(vec![dir.clone()]));
    assert_eq!(here(&a), dir);
    assert!(!a.held && a.current().blank());
    let _ = a.update(Act::Over(true).into());
    assert!(says(&a, "Bir klasör sohbetin projesi olur"));
    let _ = a.update(Msg::Dropped(vec![other.clone()]));
    assert_eq!(here(&a), other);
    // With words in the box it is a path, as in every chat that has begun.
    a.tab().draft = Content::with_text("Şuna bak: ");
    let _ = a.update(Msg::Dropped(vec![dir.clone()]));
    assert_eq!(here(&a), other);
    let text = a.current().draft.text();
    assert!(text.contains("kargo"), "{text}");
    // Two of them are files for the message, whatever comes first. Windows tells of each.
    a.tab().draft = Content::new();
    for _ in 0..2 {
        let _ = a.update(Act::Over(true).into());
    }
    assert!(says(&a, "Görseller mesajla gider"));
    let _ = a.update(Msg::Dropped(vec![dir.clone()]));
    a.tab().draft = Content::new();
    let _ = a.update(Msg::Dropped(vec![dir.clone()]));
    assert_eq!(here(&a), other);
    // The next one comes alone. So does one after others that went elsewhere.
    a.tab().draft = Content::new();
    let _ = a.update(Act::Over(true).into());
    let _ = a.update(Msg::Dropped(vec![dir.clone()]));
    assert_eq!(here(&a), dir);
    for over in [true, true, false, true] {
        let _ = a.update(Act::Over(over).into());
    }
    let _ = a.update(Msg::Dropped(vec![other.clone()]));
    assert_eq!(here(&a), other);
    // Notes on lines of this project do not go to another one.
    a.tab().along = crate::along::sample("Neden iki?");
    let _ = a.update(Msg::Dropped(vec![dir.clone()]));
    assert_eq!(here(&a), other);
    a.tab().unload();
    a.tab().draft = Content::new();
    a.tab().chat.connection = Connection::Claude;
    a.tab().chat.id = Some("a".into());
    let _ = a.update(Msg::Dropped(vec![dir]));
    assert_eq!(here(&a), other);
}
