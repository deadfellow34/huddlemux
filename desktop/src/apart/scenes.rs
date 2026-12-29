//! Pictures of chats that work in a copy of their project. Never compiled into the
//! shipped app.
use super::{Act, Making, Place, copy, homes::Seen, onward};
use crate::{
    apart::{
        all::{Ask, Missed},
        setup::Set,
    },
    app::{App, Menu, Msg, Popup, SettingsTab},
    data::{Library, Row},
    git::scenes::{git, write},
    visual::{
        desk::home,
        showcase::{Scene, scene},
    },
    worker::Output,
};
use huddlemux_core::{chat::Chat, connection::Connection, stream::Tool, time};
use iced::{Task, widget::text_editor::Content};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

const ASK: &str = "Ödeme ekranında kuruşlar da görünsün, tutar alanı boş bırakılamasın.";

/// The project of the other pictures.
fn project() -> PathBuf {
    crate::git::scenes::dir("kargo-takip")
}
/// The copy that a chat of the list works in.
fn beside() -> PathBuf {
    crate::git::scenes::dir("kargo-takip-kargo-listesi")
}
/// A new chat with Claude. The project stands on a branch, and two copies of it exist.
fn new(app: &mut App) -> Task<Msg> {
    home(app);
    app.menu = None;
    app.toast = None;
    let dir = project();
    let here = git_dir(&dir);
    std::fs::create_dir_all(here.join("info")).unwrap();
    std::fs::write(here.join("info/exclude"), "node_modules/\n.env*\n").unwrap();
    for words in ["Kargo listesi", "Rapor sayfası"] {
        copy::make(&dir, words, false, &[], &AtomicBool::new(false)).unwrap();
    }
    git(&dir, 0, &["switch", "-q", "-c", "odeme-ekrani"]);
    write(&dir, ".env", "ADRES=sinama\n");
    write(&dir, "sunucu/.env.local", "ANAHTAR=sinama\n");
    let report = crate::git::scenes::dir("kargo-takip-rapor-sayfasi");
    write(&report, "docs/rapor.md", "Yarım kaldı.\n");
    write(&beside(), ".env", "ADRES=sinama\n");
    write(&beside(), "node_modules/vite/package.json", "{}\n");
    let mut chat = Chat::at(Connection::Codex, beside(), None).unwrap();
    chat.id = Some("show-copy".into());
    let row = Row {
        title: "Kargo listesi yavaş açılıyor".into(),
        query: String::new(),
        key: "codex:show-copy".into(),
        chat,
        last: time::now() - 5400,
    };
    let mut rows = app.library.rows.clone();
    rows.insert(0, row);
    app.library = Arc::new(Library {
        rows,
        ..(*app.library).clone()
    });
    let copy = Seen {
        dir: beside(),
        home: Some(dir),
        gone: false,
        empty: false,
    };
    let _ = app.update(Act::Homes(vec![copy]).into());
    app.prefs.scope = None;
    let task = app.update(Msg::New(Connection::Claude));
    let t = app.tab();
    t.chat.cwd = project();
    t.draft = Content::with_text(ASK);
    app.filter();
    task
}
fn git_dir(dir: &std::path::Path) -> PathBuf {
    dir.join(".git")
}
/// Git has told what a copy could begin with.
fn known(app: &App) -> bool {
    app.apart.starts.contains_key(&app.current().chat.cwd)
}
fn step(kind: &str, detail: &str, status: &str) -> Tool {
    Tool {
        id: detail.into(),
        status: status.into(),
        kind: kind.into(),
        detail: detail.into(),
        ..Default::default()
    }
}
/// The chat of the list that works in a copy, with one turn that has ended.
fn begun(app: &mut App) {
    let row = &app.library.rows[0];
    let (chat, title) = (row.chat.clone(), row.title.clone());
    app.serial += 1;
    let mut tab = crate::app::Tab::new(app.serial, chat, title);
    tab.state.model = "gpt-5.6-codex".into();
    tab.turn = 1;
    tab.busy = true;
    let words = "Kargo listesi çok yavaş açılıyor, nedenini bul.";
    tab.begin_attempt(words.into(), None);
    let a = tab.attempt().unwrap();
    a.step(&step("Read", "src/takip.py", "Bitti"));
    let words = "Her satır için ayrı bir sorgu gidiyordu. Satırları tek sorguda topladım ve bu dalda commit ettim.";
    tab.apply_output(Output::Delta(words.into()));
    let a = tab.attempt().unwrap();
    a.finish(false, true, false);
    a.started = Some(time::now() - 5520);
    a.ended = Some(time::now() - 5400);
    tab.busy = false;
    tab.response = None;
    app.tabs.push(tab);
    app.active = app.tabs.len() - 1
}

/// A chat that has begun in the project itself, with work that no commit has.
fn in_project(app: &mut App, connection: Connection) -> PathBuf {
    let dir = project();
    app.apart.onward = None;
    app.apart.under.insert(dir.clone(), true);
    begun(app);
    let t = app.tab();
    t.chat.connection = connection;
    t.chat.cwd = dir.clone();
    t.title = "Kargo listesi yavaş açılıyor".into();
    dir
}
/// The card as Git filled it.
fn card(app: &mut App, connection: Connection, files: usize, left: &[&str]) -> Task<Msg> {
    let dir = in_project(app, connection);
    let _ = app.update(onward::Do::Ask(None).into());
    let look = copy::Look {
        dir: dir.with_file_name("kargo-takip-kargo-listesi-yavas-aciliyor"),
        branch: "kargo-listesi-yavas-aciliyor".into(),
        here: Some("odeme-ekrani".into()),
        loose: Ok(copy::Loose {
            files,
            left: left.iter().map(|name| (*name).to_owned()).collect(),
            more: 0,
        }),
    };
    let seen = onward::Seen::sample(look, connection == Connection::Codex);
    let id = app.current().id;
    app.update(onward::Do::Looked(id, Box::new(seen)).into())
}

pub const SCENES: &[Scene] = &[
    Scene {
        name: "show-place-menu",
        setup: |app| {
            let task = new(app);
            Task::batch([task, app.update(Msg::Menu(Menu::Place))])
        },
        ready: known,
    },
    scene("show-place-files", |app| {
        let _ = app.update(Set::Open.into());
        app.update(Set::Pick(".env".into()).into())
    }),
    scene("show-place-chosen", |app| {
        app.apart.setup = None;
        app.update(Act::Pick(Place::Copy).into())
    }),
    scene("show-place-making", |app| {
        let since = Instant::now() - Duration::from_secs(4);
        app.tab().making = Some(Making {
            cancel: Arc::default(),
            halt: Default::default(),
            since,
            over: None,
            onward: None,
        });
        Task::none()
    }),
    scene("show-place-none", |app| {
        let dir = project();
        let t = app.tab();
        t.making = None;
        t.place = Some(Place::Here);
        let why = "Bu projede henüz commit yok. Kopya son commit’ten başlar.";
        // The answer of Git about the project of the picture is thrown away.
        let _ = app.update(Msg::Menu(Menu::Place));
        app.update(Act::Begin(dir, Err(why.into())).into())
    }),
    scene("show-place-chat", |app| {
        app.menu = None;
        begun(app);
        app.update(Msg::Latest)
    }),
    scene("show-place-row", |app| {
        let id = app.current().id;
        app.update(Msg::Popup(Some(Popup::Row(Some(id), Some(0), 90))))
    }),
    Scene {
        name: "show-place-clear",
        setup: |app| app.update(Act::Clear(beside()).into()),
        ready: |app| app.current().approval.is_some(),
    },
    scene("show-place-gone", |app| {
        let t = app.tab();
        t.approval = None;
        t.turn += 1;
        t.begin_attempt("Aynı sorunu rapor sayfasında da ara.".into(), None);
        let why = format!(
            "Bu sohbetin klasörü bulunamadı: {}",
            crate::platform::tilde(&beside())
        );
        let a = t.attempt().unwrap();
        a.finish(true, false, false);
        a.refusal = Some(why);
        app.apart.gone.insert(beside());
        app.update(Msg::Latest)
    }),
    scene("show-place-on", |app| app.update(Act::GoOn.into())),
    scene("show-onward-menu", |app| {
        app.tab().transfer = None;
        in_project(app, Connection::Codex);
        app.update(Msg::Menu(Menu::Place))
    }),
    scene("show-onward", |app| {
        app.menu = None;
        card(app, Connection::Codex, 7, &[])
    }),
    scene("show-onward-left", |app| {
        let left = ["docs/tanitim.mp4", "paylasilan", "sunucu/veri.db", "eski"];
        card(app, Connection::Claude, 12, &left)
    }),
    scene("show-onward-there", |app| {
        let copy = project().with_file_name("kargo-takip-kargo-listesi-yavas-aciliyor");
        app.apart.onward = None;
        app.update(Msg::Latest).chain(app.branch_into(copy, None))
    }),
    scene("show-onward-none", |app| {
        let task = card(app, Connection::Claude, 3, &[".env"]);
        let t = app.tab();
        t.docs[0] = crate::app::Doc::new(true, "https://kargo.example/takip neden yavaş?".into());
        t.docs[1] = crate::app::Doc::new(false, "https://kargo.example/takip artık hızlı.".into());
        app.apart.onward.as_mut().unwrap().recount();
        Task::batch([task, app.update(Msg::Latest)])
    }),
    scene("show-onward-new", |app| {
        let task = app.update(Msg::New(Connection::Claude));
        app.tab().chat.cwd = project();
        app.tab().draft = Content::with_text(ASK);
        let _ = app.update(Act::Pick(Place::Copy).into());
        let _ = app.update(Act::Work.into());
        Task::batch([task, app.update(Msg::Menu(Menu::Place))])
    }),
    scene("show-onward-with", |app| {
        app.menu = None;
        crate::app::focus()
    }),
    scene("show-place-list", |app| {
        app.menu = None;
        app.tab().transfer = None;
        app.prefs.scope = Some(project());
        app.filter();
        app.update(Msg::Latest)
    }),
    Scene {
        name: "show-copies",
        setup: |app| app.update(Msg::Preferences(SettingsTab::Copies)),
        ready: |app| app.apart.all.settled(),
    },
    Scene {
        name: "show-copies-clear",
        setup: |app| app.update(Ask::Clear(beside()).into()),
        ready: |app| app.apart.all.asks(),
    },
    scene("show-copies-missed", |app| {
        app.apart.all.unask();
        app.apart.all.missed = Missed {
            unread: vec![crate::git::scenes::dir("kitaplik")],
            left: 24,
        };
        Task::none()
    }),
];
