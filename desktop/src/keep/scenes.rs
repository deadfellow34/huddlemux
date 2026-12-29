//! Pictures of a start that goes on where the last one ended, and of the
//! questions before something is stopped. Never compiled into the shipped app.
use super::{
    Event, Keep, TITLE,
    back::Look,
    file::{Entry, Kept, Words},
};
use crate::{
    app::{App, Msg, Page, SettingsTab},
    data::Row,
    notes,
    preferences::Set,
    toast::Toast,
    visual::showcase::{Scene, scene},
    worker::Request,
};
use huddlemux_core::{
    chat::Chat,
    connection::{Connection, Profile},
    stream::Tool,
    time,
};
use iced::{Task, widget::text_editor::Content};
use std::{path::PathBuf, sync::Arc};

/// The chat in view, as Codex wrote it down.
const LOG: &str = r#"{"timestamp":"2026-12-21T07:39:58.000Z","type":"session_meta","payload":{"id":"show-0","cwd":"DIR"}}
{"timestamp":"2026-12-21T07:40:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"Kargo takip sorgusu bazen zaman aşımına düşüyor. Nedenini bul ve düzelt."}}
{"timestamp":"2026-12-21T07:42:20.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Her sorguda yeni bir bağlantı açılıyordu. Bağlantıyı yeniden kullanacak şekilde değiştirdim, testler geçiyor."}}
"#;

fn dir(name: &str) -> PathBuf {
    let home = PathBuf::from(huddlemux_core::model::home().unwrap());
    home.join("projeler").join(name)
}
fn entry(connection: Connection, id: &str, title: &str, project: &str, words: Words) -> Entry {
    Entry {
        connection,
        account: Default::default(),
        id: Some(id.to_owned()).filter(|s| !s.is_empty()),
        dir: dir(project),
        space: None,
        model: None,
        effort: None,
        agent_limit: None,
        hands: None,
        context_size: None,
        title: title.into(),
        named: false,
        place: None,
        words,
        open: true,
        active: false,
        at: time::now(),
    }
}
fn words(text: &str, queue: &[&str]) -> Words {
    Words {
        text: text.into(),
        queue: queue.iter().map(|m| (*m).into()).collect(),
        ..Words::default()
    }
}
/// The record of a chat in the archive.
fn row(e: &Entry) -> Row {
    let mut chat = Chat::at(e.connection, e.dir.clone(), None).unwrap();
    chat.id.clone_from(&e.id);
    Row {
        title: e.title.clone(),
        query: String::new(),
        key: notes::key(&chat).unwrap_or_default(),
        chat,
        last: e.at - 240,
    }
}
/// The next start after a run that ended with these chats. The first one was
/// in front.
fn start(app: &mut App, mut chats: Vec<Entry>) -> Task<Msg> {
    chats[0].active = true;
    app.ssh.links.clear();
    app.tabs.truncate(1);
    app.active = 0;
    app.list = Default::default();
    app.toast = None;
    app.page = Page::Chat;
    // With HUDDLEMUX_KEEP the question before the end says what comes back.
    let store = app.keep.store.take();
    app.keep = Keep {
        store,
        ..Keep::default()
    };
    let log = dir("kargo-takip").join("show-0.jsonl");
    let here = dir("kargo-takip").to_string_lossy().into_owned();
    std::fs::write(&log, LOG.replace("DIR", &here)).unwrap();
    let rows = &mut Arc::make_mut(&mut app.library).rows;
    for e in &chats {
        // A window that was in the back meanwhile has read the archive again,
        // and that of this home is empty.
        if e.id.is_some() && !rows.iter().any(|r| r.chat.id == e.id) {
            rows.push(row(e))
        }
    }
    let here = |r: &&mut Row| r.chat.id.as_deref() == Some("show-0");
    if let Some(row) = rows.iter_mut().find(here) {
        row.chat.source = Some(log)
    }
    let back = app.come_back(Kept {
        chats,
        ..Kept::default()
    });
    app.keep.library = true;
    app.meet_archive();
    Task::batch([back, app.update(Msg::Latest)])
}
fn cargo(words: Words) -> Entry {
    entry(
        Connection::Codex,
        "show-0",
        "Kargo takip hatasını düzelt",
        "kargo-takip",
        words,
    )
}
fn payment() -> Entry {
    let words = Words::default();
    let title = "Ödeme ekranındaki gecikme";
    entry(Connection::Claude, "show-1", title, "web-sitesi", words)
}
fn report() -> Entry {
    let agy = Connection::LocalAcp(Profile::Antigravity);
    let title = "Haftalık rapor taslağı";
    entry(agy, "show-2", title, "notlar", Words::default())
}
fn new(project: &str, text: &str) -> Entry {
    entry(Connection::Claude, "", TITLE, project, words(text, &[]))
}
/// The history of the chat in view has come.
fn read(app: &App) -> bool {
    !app.current().loading && !app.current().docs.is_empty()
}
/// A turn runs in this chat.
fn work(app: &mut App, tab: usize, message: &str) {
    let t = &mut app.tabs[tab];
    t.loading = false;
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(message.into(), None);
    t.attempt().unwrap().step(&Tool {
        id: "1".into(),
        kind: "Edit".into(),
        detail: "src/liste.py".into(),
        status: "Çalışıyor".into(),
        ..Tool::default()
    })
}
/// Every sort of work at once.
fn busy(app: &mut App) -> Task<Msg> {
    let chats = vec![cargo(Words::default()), payment(), report()];
    let _ = start(app, chats);
    app.keep.asleep.clear();
    for i in 0..3 {
        work(app, i, "Aynı düzeltmeyi listeleme ekranına da uygula.")
    }
    let t = &mut app.tabs[2];
    let file = r##"{"file_path":"rapor.md","content":"# Rapor\n"}"##;
    let ask = Request::new(t.id, t.turn, 7, "Write".into(), file.into());
    t.pending.push(ask);
    app.filter();
    app.update(Msg::Latest)
}

pub const SCENES: &[Scene] = &[
    Scene {
        name: "show-keep-back",
        setup: |app| {
            let waiting = [
                "Bitince değişiklikleri kısaca özetle.",
                "Sonra README dosyasına havuz boyutunu ekle.",
            ];
            let words = words("Aynı düzeltmeyi listeleme ekranına da", &waiting);
            let draft = "Ana sayfadaki görselleri küçült";
            start(app, vec![cargo(words), payment(), new("web-sitesi", draft)])
        },
        ready: read,
    },
    Scene {
        name: "show-keep-held",
        setup: |app| {
            let words = words("Aynı düzeltmeyi listeleme ekranına da", &[]);
            let start = start(app, vec![cargo(words)]);
            let held = Look {
                folder: true,
                held: true,
            };
            let id = app.current().id;
            Task::batch([start, app.update(Event::Looked(id, held).into())])
        },
        ready: read,
    },
    Scene {
        name: "show-keep-alone",
        setup: |app| {
            let words = words("Aynı düzeltmeyi", &["Bitince kısaca özetle."]);
            let start = start(app, vec![cargo(words)]);
            let t = &mut app.tabs[app.active];
            t.rights.plan = true;
            app.keep.say(t, super::over::UNFREE);
            start
        },
        ready: read,
    },
    scene("show-keep-homeless", |app| {
        let draft = "Eski sitedeki ödeme formunu yeni tasarıma taşı.";
        start(app, vec![new("eski-site", draft), payment()])
    }),
    scene("show-keep-unanswered", |app| {
        let words = Words {
            sent: true,
            ..words("Ana sayfadaki görselleri küçült ve sonucu ölç.", &[])
        };
        let mut chat = new("web-sitesi", "");
        chat.words = words;
        start(app, vec![chat, payment()])
    }),
    scene("show-keep-undo", |app| {
        let chats = vec![new("web-sitesi", "Ana sayfadaki görselleri küçült")];
        let _ = start(app, chats);
        app.update(Msg::Close(0))
    }),
    scene("show-keep-close", |app| {
        let _ = busy(app);
        app.tab().draft = Content::with_text("Sonra bana kısaca anlat");
        app.update(Msg::Close(0))
    }),
    scene("show-keep-quit", |app| {
        app.ask_answer(false);
        // Nobody counts them again while the picture is taken.
        (app.list.active, app.list.revision) = (2, u64::MAX);
        app.update(Msg::Quit)
    }),
    scene("show-keep-aside", |app| {
        app.ask_answer(false);
        for t in &mut app.tabs {
            t.busy = false;
            t.pending.clear()
        }
        app.list = Default::default();
        let _ = start(app, vec![new("web-sitesi", "")]);
        let words = "Son oturumdan saklananlar okunamadı. Dosya silinmedi, kenara ayrıldı.";
        app.toast(Toast::error(words).action("Klasörü göster", Msg::Seen))
    }),
    scene("show-keep-setting", |app| {
        app.toast = None;
        app.keep.trouble = "Diskte yer kalmadı, biraz yer aç.".into();
        app.update(Msg::Preferences(SettingsTab::General))
    }),
    scene("show-keep-setting-off", |app| {
        app.update(Set::Resume(false).into())
    }),
];
