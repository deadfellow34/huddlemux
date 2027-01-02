use super::*;
use crate::{
    app::{Doc, Page},
    data::{Library, Row},
    git::tests::Project,
    platform::tilde,
    testing::Window,
    worker::{Command, Handle, Input, Output},
};
use huddlemux_core::{chat::Chat, mode::Mode};
use iced::widget::text_editor::{Action, Content, Edit};
use std::sync::mpsc::Receiver;

mod all;
mod along;
mod far;
mod onward;
mod setup;

use crate::testing::answers;
/// Sends a message and brings its answers about copies back. What these ask for is dropped:
/// it would write the settings of whoever runs the tests.
fn send(a: &mut App, msg: impl Into<Msg>) {
    let task = a.update(msg.into());
    for msg in answers(task) {
        if matches!(msg, Msg::Apart(_)) {
            let _ = a.update(msg);
        }
    }
}
/// A new chat with Claude in a project under Git, with one line in its box.
fn app(p: &Project) -> App {
    let mut a = p.app();
    let t = a.tab();
    t.chat = Chat::at(Connection::Claude, p.dir.clone(), None).unwrap();
    t.draft = Content::with_text("Ödeme ekranını düzelt");
    // Looks at the folder as soon as the chat is in view.
    send(&mut a, Msg::Minute);
    a
}
/// From now on the next copy gets a worker that starts nothing.
fn stand_in(a: &mut App) -> Receiver<Input> {
    let (worker, asked) = Handle::idle();
    a.apart.stand_in = Some(worker);
    asked
}
fn sees(a: &App, words: &str) -> bool {
    let texts = Window::new().texts(a);
    texts.iter().any(|t| t.contains(words))
}
fn titles(a: &App) -> Vec<(String, String)> {
    let rows = a.place_rows().into_iter();
    rows.map(|r| (r.title, r.note)).collect()
}
fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize().unwrap() == b.canonicalize().unwrap()
}
fn row(dir: &Path, title: &str, last: i64) -> Row {
    let mut chat = Chat::at(Connection::Codex, dir.into(), None).unwrap();
    chat.id = Some(title.into());
    Row {
        chat,
        title: title.into(),
        query: String::new(),
        key: title.into(),
        last,
    }
}
fn library(rows: Vec<Row>) -> Arc<Library> {
    Arc::new(Library {
        rows,
        ..Library::default()
    })
}

#[test]
fn a_new_chat_chooses_where_it_works() {
    let p = Project::new();
    p.git(&["checkout", "-q", "-b", "odeme"]);
    p.write("a.txt", "değişti\n");
    let mut a = app(&p);
    assert!(a.picks_place());
    send(&mut a, Msg::Menu(Menu::Place));
    assert!(sees(&a, "Nerede çalışsın?") && sees(&a, "Commit edilmemiş 1 dosya gelmez."));
    let own = |words: &str| (NEW.to_owned(), words.to_owned());
    let all = [
        (HERE.to_owned(), String::new()),
        own("odeme dalından"),
        (
            "Commit edilmemiş 1 dosya da gelsin".to_owned(),
            String::new(),
        ),
        own("main dalından"),
        ("Kurulum komutu…".to_owned(), String::new()),
    ];
    assert_eq!(titles(&a), all);
    // The folder is chosen until the user picks something else.
    let on = |a: &App| a.place_rows().iter().position(|r| r.on);
    assert_eq!(on(&a), Some(0));
    let _ = a.update(Act::Pick(Place::Main).into());
    assert!(a.menu.is_none() && on(&a) == Some(3));
    assert!(sees(&a, "Yeni kopyada, main dalından"));
    let _ = a.update(Act::Pick(Place::Copy).into());
    assert!(sees(&a, "Yeni kopyada, odeme dalından"));
    // Another project is another choice.
    let _ = a.update(Msg::Project(Some(p.base.clone())));
    assert_eq!(a.place_of(a.current()), Place::Here);
    assert_eq!(a.current().draft.text(), "Ödeme ekranını düzelt");
}
#[test]
fn nothing_is_chosen_where_there_is_no_choice() {
    let bare = Project::bare();
    let a = app(&bare);
    assert!(!a.picks_place() && !sees(&a, "Yeni kopyada"));
    // Nor with an assistant that sees no files, nor once the chat has begun.
    let p = Project::new();
    for (change, choice) in [
        (|_: &mut Tab| {}) as fn(&mut Tab),
        |t| t.chat.connection = Connection::Anthropic,
        |t| t.add_doc(Doc::new(true, "Soru".into())),
    ]
    .into_iter()
    .zip([true, false, false])
    {
        let mut a = app(&p);
        change(a.tab());
        // One that has begun can go on in a copy, but it does not move itself.
        assert_eq!(a.picks_place(), choice || a.no_onward().is_none());
        a.tab().place = Some(Place::Copy);
        assert_eq!(a.copy_first().is_some(), choice);
    }
    // A project without a commit says why.
    let empty = Project::bare();
    empty.git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
    let mut a = app(&empty);
    send(&mut a, Msg::Menu(Menu::Place));
    let rows = a.place_rows();
    assert!(rows[1].off && rows[1].about.contains("henüz commit yok"));
}
#[test]
fn the_first_message_goes_when_its_copy_is_there() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = app(&p);
    a.tab().rights.mode = Mode::Auto;
    let _ = a.update(Act::Pick(Place::Copy).into());
    let task = a.update(Msg::Send);
    // Nothing is sent yet, and the words cannot change any more.
    assert!(a.current().makes() && !a.current().busy && a.current().docs.is_empty());
    assert!(sees(&a, "Projenin kopyası hazırlanıyor…") && !a.picks_place());
    let typed = Action::Edit(Edit::Insert('x'));
    for msg in [Msg::Edit(typed), Msg::TypeOn("y".into()), Msg::Send] {
        let _ = a.update(msg);
    }
    assert_eq!(a.current().draft.text(), "Ödeme ekranını düzelt");

    let asked = stand_in(&mut a);
    let id = a.current().id;
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    let copy = p.base.join("proje-odeme-ekranini-duzelt");
    let input = asked.try_recv().expect("a message for the assistant");
    assert!(same(&input.chat.cwd, &copy) && matches!(input.cmd, Command::Send(_)));
    let t = a.current();
    assert!(t.busy && !t.makes() && t.draft.is_empty() && t.id != id);
    assert_eq!((t.place, t.rights.mode), (None, Mode::Auto));
    // The project keeps its own files, and the copy has none of the changes.
    assert_eq!(p.read("a.txt"), "değişti\n");
    assert!(
        !std::fs::read_to_string(copy.join("a.txt"))
            .unwrap()
            .contains("değişti")
    );
    // It belongs to the project, which is what the next new chat begins with.
    assert_eq!(a.project_name(a.current()), "proje");
    assert!(a.is_copy(&a.current().chat.cwd));
    a.tab().busy = false;
    let _ = a.update(Msg::New(Connection::Claude));
    assert_eq!(a.current().chat.cwd, p.dir);
}
#[test]
fn a_chat_behind_another_one_begins_there() {
    let p = Project::new();
    let mut a = app(&p);
    a.tab().place = Some(Place::Copy);
    let task = a.update(Msg::Send);
    let _ = a.update(Msg::New(Connection::Codex));
    let front = a.current().id;
    let asked = stand_in(&mut a);
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    assert!(asked.try_recv().is_ok());
    assert_eq!(a.current().id, front, "the chat in view stays");
    let other = a.tabs.iter().find(|t| t.id != front).unwrap();
    assert!(other.busy && other.chat.cwd != p.dir);
}
#[test]
fn a_copy_nobody_wants_leaves_nothing() {
    let p = Project::new();
    let branches = |p: &Project| p.git(&["branch", "--format=%(refname:short)"]);
    // Stopped before the work begins, and after it has ended.
    for late in [false, true] {
        let mut a = app(&p);
        a.tab().place = Some(Place::Copy);
        let task = a.update(Msg::Send);
        let mut told = Vec::new();
        if late {
            told = answers(task);
            let _ = a.update(Msg::Cancel);
        } else {
            let _ = a.update(Msg::Cancel);
            assert!(sees(&a, crate::app::STOPPING));
            told.extend(answers(task));
        }
        for msg in told {
            send(&mut a, msg);
        }
        let t = a.current();
        assert!(!t.makes() && !t.busy && t.error.is_empty(), "{}", t.error);
        assert_eq!(t.draft.text(), "Ödeme ekranını düzelt");
        assert_eq!(t.place, Some(Place::Copy));
        assert_eq!(branches(&p), "main");
        assert!(!p.base.join("proje-odeme-ekranini-duzelt").exists());
    }
    // The chat is closed meanwhile; undoing that brings the words back.
    let mut a = app(&p);
    a.tab().place = Some(Place::Copy);
    let task = a.update(Msg::Send);
    let told = answers(task);
    let cancel = a.current().making.as_ref().unwrap().cancel.clone();
    let id = a.current().id;
    let _ = a.update(Msg::Close(0));
    // Git does not go on for nobody.
    assert!(cancel.load(Ordering::Relaxed));
    for msg in told {
        send(&mut a, msg);
    }
    assert_eq!(branches(&p), "main");
    let _ = a.update(crate::keep::Event::Back(id).into());
    let t = a.current();
    assert!(!t.makes() && t.place == Some(Place::Copy));
    assert_eq!(t.draft.text(), "Ödeme ekranını düzelt");
}
#[test]
fn a_copy_that_fails_keeps_the_message() {
    let p = Project::bare();
    let mut a = app(&p);
    a.tab().place = Some(Place::Copy);
    send(&mut a, Msg::Send);
    let t = a.current();
    assert!(!t.makes() && !t.busy && !t.error.is_empty());
    assert_eq!(t.draft.text(), "Ödeme ekranını düzelt");
}
#[test]
fn chats_of_a_copy_stand_with_their_project() {
    let (home, copy, other) = ("/isler/kargo", "/isler/kargo-odeme", "/isler/web");
    let (mut a, _) = App::new();
    a.tab().chat = Chat::at(Connection::Codex, home.into(), None).unwrap();
    let rows = vec![
        row(home.as_ref(), "Ana", 100),
        row(copy.as_ref(), "Kopyada", 200),
        row(other.as_ref(), "Başka", 300),
    ];
    a.library = library(rows);
    a.prefs.scope = Some(home.into());
    a.prefs.recent.clear();
    a.arrange();
    let listed = |a: &App| {
        let rows = a.rows.iter();
        let chats = rows.filter(|r| matches!(r, crate::app::ArchiveRow::Session(_)));
        chats.count()
    };
    assert_eq!(listed(&a), 1);
    assert_eq!(a.known_projects().len(), 3);
    let seen = vec![
        homes::Seen {
            dir: copy.into(),
            home: Some(home.into()),
            gone: false,
            empty: false,
        },
        homes::Seen {
            dir: other.into(),
            home: None,
            gone: false,
            empty: false,
        },
    ];
    let _ = a.update(Act::Homes(seen).into());
    assert_eq!(listed(&a), 2, "the chat of the copy is among them");
    assert_eq!(a.known_projects().len(), 2);
    // Its row has the sign, and leads to the project.
    let line = |a: &App, i| {
        let row = crate::app::ArchiveRow::Session(i);
        a.recent_line(row, 0., 1000, a.ink()).unwrap()
    };
    assert!(line(&a, 1).apart && !line(&a, 0).apart);
    assert_eq!(
        (&*line(&a, 1).place, &*line(&a, 0).place),
        ("odeme", "Codex")
    );
    a.prefs.scope = None;
    assert_eq!(line(&a, 1).place, "kargo");
    assert_eq!(a.prefs.copies, [(copy.into(), home.into())]);
    // It stays so when the copy is gone, until something else stands there.
    let mut look = |gone| {
        let seen = homes::Seen {
            dir: copy.into(),
            home: None,
            gone,
            empty: false,
        };
        let _ = a.update(Act::Homes(vec![seen]).into());
        a.is_copy(copy.as_ref())
    };
    assert!(look(true) && !look(false));
    assert!(a.prefs.copies.is_empty());
}
#[test]
fn the_settings_remember_which_copy_belongs_where() {
    let mut p = crate::platform::Prefs::default();
    let base = std::env::temp_dir().join("isler");
    let pair = |n: usize| (base.join(format!("k-{n}")), base.join("k"));
    p.copies = (0..3).map(pair).collect();
    let back = crate::platform::Prefs::parse(p.encode().as_bytes());
    assert_eq!(back.copies, p.copies);
    let odd = r#"{"copies":[["/a","/a"],["b","/c"],["/d"],"x"]}"#;
    assert!(
        crate::platform::Prefs::parse(odd.as_bytes())
            .copies
            .is_empty()
    );
    // The oldest ones make room.
    let (mut a, _) = App::new();
    a.learn((0..KEPT + 5).map(pair).collect());
    assert_eq!(a.prefs.copies.len(), KEPT);
    assert_eq!(a.prefs.copies[0], pair(5));
}
#[test]
fn a_copy_goes_after_a_question_and_its_chats_stay_readable() {
    let p = Project::new();
    let mut a = app(&p);
    let copy = copy::make(&p.dir, "iş", false, &[], &AtomicBool::new(false)).unwrap();
    let dir = copy.dir.clone();
    a.learn(vec![(dir.clone(), p.dir.clone())]);
    // One chat that has begun there, and one that has not.
    let t = a.tab();
    t.chat.cwd = dir.clone();
    t.chat.id = Some("s1".into());
    t.add_doc(Doc::new(true, "Soru".into()));
    let mut new = Tab::new(
        99,
        Chat::at(Connection::Codex, dir.clone(), None).unwrap(),
        "Yeni".into(),
    );
    new.draft = Content::with_text("Taslak");
    a.tabs.push(new);

    std::fs::write(dir.join("a.txt"), "yarım\n").unwrap();
    send(&mut a, Act::Clear(dir.clone()));
    assert!(a.current().approval.is_none() && sees(&a, "commit edilmemiş iş var"));
    std::fs::write(dir.join("a.txt"), "bir\niki\nüç\n").unwrap();
    a.toast = None;
    a.tab().busy = true;
    send(&mut a, Act::Clear(dir.clone()));
    assert!(
        a.current().approval.is_none()
            && sees(&a, "bir sohbet ya da başlattığı bir ajan çalışıyor")
    );
    a.tab().busy = false;
    // So does a command that the assistant has left running there.
    let (worker, _inbox) = crate::worker::Handle::idle();
    a.tab().worker = Some(worker);
    a.tab().left_running(vec![huddlemux_core::chores::Chore {
        ends: true,
        ..huddlemux_core::chores::Chore::new("s1", "npm run dev")
    }]);
    a.toast = None;
    send(&mut a, Act::Clear(dir.clone()));
    assert!(
        a.current().approval.is_none()
            && sees(&a, "bir sohbet ya da başlattığı bir ajan çalışıyor")
    );
    a.tab().worker = None;
    a.tab().left_running(Vec::new());

    send(&mut a, Act::Clear(dir.clone()));
    assert!(sees(&a, "Bu kopya kaldırılsın mı?") && sees(&a, "is, projede kalır"));
    assert!(sees(
        &a,
        "Buradaki sohbeti okuyabilirsin ama sürdüremezsin."
    ));
    let (key, _) = a.current().approval.as_ref().unwrap();
    let yes = Msg::Decide(a.current().id, *key, true);
    send(&mut a, yes);
    assert!(!dir.exists() && p.git(&["branch", "--list", "is"]).contains("is"));
    assert!(sees(&a, "Kopya kaldırıldı. is dalı duruyor."));
    // The empty chat went back to the project with its words.
    let back = a.tabs.iter().find(|t| t.chat.id.is_none()).unwrap();
    assert_eq!(
        (&back.chat.cwd, back.draft.text().as_str()),
        (&p.dir, "Taslak")
    );
    // A program can have kept a file. No message runs beside it.
    let look = |a: &mut App| {
        for msg in answers(a.look_for_homes()) {
            let _ = a.update(msg);
        }
    };
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("kalan.log"), "açık\n").unwrap();
    look(&mut a);
    assert!(a.copy_gone(&dir));
    std::fs::remove_dir_all(&dir).unwrap();
    look(&mut a);
    // The other one is still listed there, but there is nothing more to take away.
    assert!(a.copy_gone(&dir) && a.home_of(&dir) == p.dir);
    let which = a.this_chat();
    let menu = a.row_menu(which, true, a.ink());
    let menu = Window::new().read(menu.into());
    assert!(!menu.iter().any(|t| t == "Kopyayı kaldır…"));
    // Going on means a new chat in the project.
    let _ = a.update(Act::GoOn.into());
    assert!(sees(&a, "Proje klasöründe sürdür"));
    let go = Msg::Transfer(a.current().id, crate::transfer::Act::Go(false));
    let _ = a.update(go);
    assert!(a.current().chat.cwd == p.dir && a.page == Page::Chat);
}
#[test]
fn a_copy_is_called_by_what_it_is_for() {
    let (mut a, _) = App::new();
    let pair = |copy: &str, home: &str| (PathBuf::from(copy), PathBuf::from(home));
    a.learn(vec![
        pair("/isler/kargo-odeme", "/isler/kargo"),
        pair("/isler/kargo-odeme/web", "/isler/kargo/web"),
        pair("/isler/kargo/.claude/worktrees/hizli", "/isler/kargo"),
        pair("/baska/yerde", "/isler/kargo"),
    ]);
    let name = |dir: &str| a.copy_name(dir.as_ref());
    assert_eq!(name("/isler/kargo-odeme"), "odeme");
    assert_eq!(name("/isler/kargo-odeme/web"), "odeme");
    assert_eq!(name("/isler/kargo/.claude/worktrees/hizli"), "hizli");
    assert_eq!(name("/baska/yerde"), "yerde");
    // A copy that was made in a copy belongs to the project as well.
    a.learn(vec![pair("/isler/kargo-hata", "/isler/kargo-odeme")]);
    let home = a.home_of("/isler/kargo-hata".as_ref());
    assert_eq!(home, Path::new("/isler/kargo"));
}
#[test]
fn an_order_for_a_copy_says_why_there_is_none() {
    let bare = Project::bare();
    let mut a = app(&bare);
    send(&mut a, Act::New);
    // Git has said that there is nothing to copy, so the folder is what counts.
    assert_eq!(a.place_of(a.current()), Place::Here);
    assert!(sees(&a, "Kopya oluşturulamıyor.") && sees(&a, "Git deposu yok"));
    let p = Project::new();
    let mut a = app(&p);
    send(&mut a, Act::New);
    assert_eq!(a.place_of(a.current()), Place::Copy);
    assert!(sees(&a, "Yeni kopyada, main dalından"));
}
#[test]
fn a_message_from_a_copy_that_is_gone_leads_back_to_the_project() {
    let p = Project::new();
    let mut a = app(&p);
    let copy = p.base.join("proje-is");
    a.learn(vec![(copy.clone(), p.dir.clone())]);
    let t = a.tab();
    t.chat.cwd = copy.clone();
    t.chat.id = Some("s1".into());
    t.add_doc(Doc::new(true, "Soru".into()));
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Devam et".into(), None);
    let (id, turn, chat) = (t.id, t.turn, Box::new(t.chat.clone()));
    let why = "Bu sohbetin klasörü bulunamadı: ~/proje-is".to_owned();
    let wire = |value| {
        Msg::Wire(crate::worker::Wire {
            id,
            turn,
            value,
            #[cfg(feature = "visual-test")]
            arrived: Instant::now(),
        })
    };
    let notice = huddlemux_core::stream::Event::Notice(why.clone());
    let _ = a.update(wire(Output::Notice(notice)));
    send(&mut a, wire(Output::Done(chat, Err(why))));
    assert!(a.copy_gone(&copy));
    assert!(sees(&a, "Proje klasöründe sürdür"));
    // Nobody got the message, so it goes along in the box and not among the quotes.
    let _ = a.update(Act::GoOn.into());
    let _ = a.update(Msg::Transfer(id, crate::transfer::Act::Go(true)));
    let t = a.current();
    assert_eq!(
        (&t.chat.cwd, t.draft.text().trim_end()),
        (&p.dir, "Devam et")
    );
    let prefix = &t.carry.as_ref().unwrap().prefix;
    assert!(prefix.contains("Soru") && !prefix.contains("Devam et"));
}
#[test]
fn every_new_chat_begins_in_a_copy_if_the_settings_say_so() {
    let p = Project::new();
    let mut a = p.app();
    a.prefs.apart = true;
    a.tab().chat = Chat::at(Connection::Claude, p.dir.clone(), None).unwrap();
    // The first answer says that the folder is under Git. Nobody has worked in it
    // yet, and settings in it can make Git run a program: Git is not asked.
    for msg in answers(a.update(Msg::Minute)) {
        if let Msg::Apart(act) = msg {
            assert!(answers(a.update(act.into())).is_empty());
        }
    }
    assert_eq!(a.place_of(a.current()), Place::Copy);
    assert!(sees(&a, "Yeni kopyada") && !sees(&a, "main dalından"));
    // In a folder that is known the second answer says where it stands.
    a.repos.insert(p.dir.clone(), Default::default());
    a.apart.seen = None;
    for msg in answers(a.update(Msg::Minute)) {
        if matches!(msg, Msg::Apart(_)) {
            send(&mut a, msg);
        }
    }
    assert_eq!(a.place_of(a.current()), Place::Copy);
    assert!(sees(&a, "Yeni kopyada, main dalından"));
    // One chat can still be different.
    let _ = a.update(Act::Pick(Place::Here).into());
    a.tab().draft = Content::with_text("Buna bak");
    assert!(a.copy_first().is_none());
    let _ = a.update(Msg::New(Connection::Claude));
    assert!(a.current().place.is_none() && a.place_of(a.current()) == Place::Copy);
    // A copy that is opened is meant itself, and a project without a commit has none.
    a.learn(vec![(p.dir.clone(), p.base.clone())]);
    assert_eq!(a.place_of(a.current()), Place::Here);
    let empty = Project::bare();
    empty.git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
    let mut a = app(&empty);
    a.prefs.apart = true;
    let _ = a.update(Act::Under(empty.dir.clone(), true).into());
    let failed = Act::Begin(empty.dir.clone(), Err("Commit yok.".into()));
    let _ = a.update(failed.into());
    assert_eq!(a.place_of(a.current()), Place::Here);
    assert!(a.toast.is_none(), "nobody asked for a copy here");
}
#[test]
fn the_menu_stands_where_its_line_is() {
    let p = Project::new();
    let mut a = app(&p);
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    let line = w.spot(&a, &tilde(&p.dir)).expect("the line below the box");
    let _ = a.update(Msg::Menu(Menu::Place));
    let title = w.spot(&a, "Nerede çalışsın?").expect("a menu");
    let gap = title.y - (line.y + line.height);
    assert!((0. ..30.).contains(&gap), "{gap} away");
    // In a chat that has begun the box stands at the bottom, and menus open over it.
    a.tab().add_doc(Doc::new(true, "Soru".into()));
    let _ = a.update(Msg::Menu(Menu::Place));
    w.settle(&mut a);
    let _ = a.update(Msg::Menu(Menu::Mode));
    let title = w.spot(&a, a.current().mode_name()).expect("a menu");
    assert!(title.y < a.current().composer_bounds.y);
}
