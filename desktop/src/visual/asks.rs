//! Pictures of everything an assistant can ask while a turn runs.
use super::showcase::{Scene, live, scene};
use crate::{
    app::{App, Msg, Page},
    permit::Act,
    worker::{PATIENCE, Request},
};
use huddlemux_core::{
    connection::{Connection, Profile},
    stream::{Answer, Ask, Choice, Question},
};
use iced::{
    Task,
    widget::text_editor::{Action, Content, Edit},
};
use std::{sync::Arc, time::Duration};

pub(crate) const SCENES: &[Scene] = &[
    scene("show-ask-session", |app| {
        ask(app, Connection::Claude, vec![command(), read()])
    }),
    scene("show-ask-note", |app| {
        let _ = ask(app, Connection::Claude, vec![command()]);
        let _ = app.update(act(app, Act::Note(Some(String::new()))));
        let words = "Önce yalnızca başarısız testi çalıştır".to_owned();
        app.update(act(app, Act::Note(Some(words))))
    }),
    scene("show-ask-lasting", |app| {
        ask(
            app,
            Connection::LocalAcp(Profile::Antigravity),
            vec![lasting()],
        )
    }),
    scene("show-ask-server", |app| {
        ask(app, Connection::Codex, vec![server()])
    }),
    scene("show-ask-host", |app| {
        ask(app, Connection::Codex, vec![host()])
    }),
    scene("show-ask-one", |app| {
        let _ = ask(
            app,
            Connection::Claude,
            vec![Ask::with_questions("Soru", vec![store()])],
        );
        app.update(act(app, Act::Pick(1)))
    }),
    scene("show-ask-fresh", |app| {
        ask(
            app,
            Connection::Claude,
            vec![Ask::with_questions("Soru", vec![store()])],
        )
    }),
    scene("show-ask-many", |app| {
        let list = vec![store(), targets(), name()];
        let _ = ask(
            app,
            Connection::Claude,
            vec![Ask::with_questions("Soru", list)],
        );
        let _ = app.update(act(app, Act::Pick(0)));
        let _ = app.update(act(app, Act::Go));
        let _ = app.update(act(app, Act::Pick(0)));
        let _ = app.update(act(app, Act::Pick(2)));
        write(app, "Bir de FreeBSD, ama paket olmadan")
    }),
    scene("show-ask-last", |app| {
        let last = app.update(act(app, Act::Turn(2)));
        Task::batch([last, write(app, "takip-havuzu")])
    }),
    scene("show-ask-secret", |app| {
        let secret = Question {
            free: true,
            secret: true,
            ..Question::new("a", "Anahtar", "Test sunucusunun erişim anahtarı nedir?")
        };
        let seat = ask(
            app,
            Connection::Codex,
            vec![Ask::with_questions("Soru", vec![secret])],
        );
        seat.chain(app.update(act(app, Act::Secret("gizli-anahtar-42".into()))))
    }),
    scene("show-ask-far", |app| {
        let _ = ask(
            app,
            Connection::Claude,
            vec![Ask::with_questions("Soru", vec![store()])],
        );
        let r = &mut app.tab().pending[0];
        r.limit = Some(PATIENCE);
        r.at -= Duration::from_secs(97);
        app.update(Msg::Window(true))
    }),
    scene("show-ask-told", |app| {
        let list = vec![store(), targets()];
        let list = Ask::with_questions("Soru", list);
        let _ = ask(app, Connection::Claude, vec![list, command()]);
        let picked = [vec!["PostgreSQL"], vec!["Windows", "macOS"]];
        let picked = picked.map(|row| row.into_iter().map(str::to_owned).collect());
        app.tab().settle(0, &Answer::Choices(picked.to_vec()));
        // The program tells the step before it asks, and that it was refused after.
        let step = |status| {
            let line = "pytest -q tests/test_takip.py --maxfail=1";
            super::showcase::tool("9", "Bash", line, status)
        };
        let turn = |app: &mut App, status| {
            if let Some(a) = app.tab().attempt() {
                a.step(&step(status))
            }
        };
        turn(app, "Çalışıyor");
        let note = "Önce yalnızca başarısız testi çalıştır";
        app.tab().settle(0, &Answer::DenyWith(note.into()));
        turn(app, "Reddedildi");
        app.update(Msg::Latest)
    }),
];

fn act(app: &App, act: Act) -> Msg {
    let t = app.current();
    let r = &t.pending[0];
    Msg::Permit((t.id, r.turn, r.key), act)
}
fn write(app: &mut App, text: &str) -> Task<Msg> {
    let paste = Edit::Paste(Arc::new(text.to_owned()));
    app.update(Msg::Edit(Action::Edit(paste)))
}
/// The first chat runs and asks for all of this.
fn ask(app: &mut App, who: Connection, asks: Vec<Ask>) -> Task<Msg> {
    let first = app.tabs[0].id;
    let _ = app.update(Msg::Page(Page::Chat));
    let _ = app.update(Msg::Focus(first));
    if !app.current().busy {
        let _ = live(app);
    }
    let t = app.tab();
    let model = super::showcase::model(who);
    if let Some(a) = t.attempt() {
        a.connection = who;
        a.model = model.into()
    }
    t.chat.connection = who;
    t.state.model = model.into();
    t.draft = Content::new();
    t.followups = Default::default();
    let (id, turn) = (t.id, t.turn);
    // Never the number of an earlier scene.
    let next = t.pending.first().map_or(40, |r| r.key + 10);
    let each = asks.into_iter().zip(next..);
    t.pending = each
        .map(|(ask, key)| Request::of(id, turn, key, ask, None))
        .collect();
    let task = app.update(Msg::Latest);
    app.tab().reply.rest();
    task
}

fn command() -> Ask {
    Ask {
        session: Some(
            "Bu sohbet kapanana kadar “pytest” ile başlayan komutlar için izin istenmez.".into(),
        ),
        ..Ask::new(
            "Bash",
            r#"{"command":"pytest -q tests/test_takip.py --maxfail=1","description":"Takip testlerini çalıştırır"}"#,
        )
    }
}
fn read() -> Ask {
    Ask::new("Read", r#"{"file_path":"/Users/deniz/.ssh/config"}"#)
}
fn lasting() -> Ask {
    Ask {
        session: Some("Asistanın “Always allow” seçeneği kullanılır. Neler için yeniden sorulmayacağına o karar verir. Bu izin sohbet kapandıktan sonra da geçerli kalabilir.".into()),
        lasting: true,
        ..Ask::new(
            "execute",
            "Testleri çalıştır\n{\"command\":\"npm test\"}\n",
        )
    }
}
fn server() -> Ask {
    Ask::new(
        "MCP aracı",
        r#"{"Sunucu":"github","Araç":"create_issue","Girdi":{"repo":"kargo/takip","title":"Boş numara","labels":["hata"]},"Mesaj":"Allow github to run tool create_issue?","Aracın adı":"Create issue"}"#,
    )
}
/// It takes effect in another folder than that of the chat.
fn host() -> Ask {
    Ask {
        session: Some(
            "Bu sohbet kapanana kadar aynı sunucuya aynı protokolle bağlanmak için izin istenmez."
                .into(),
        ),
        ..Ask::new(
            "Ağ erişimi",
            r#"{"itemId":"i","threadId":"t","turnId":"u","networkApprovalContext":{"host":"pypi.org","protocol":"https"},"cwd":"/opt/paketler","reason":"Paketin son sürümü okunacak."}"#,
        )
    }
}
fn store() -> Question {
    Question {
        free: true,
        options: vec![
            Choice::new(
                "SQLite",
                "Tek dosya, kurulum istemez. Aynı anda tek kişi yazabilir.",
            ),
            Choice::new(
                "PostgreSQL",
                "Ayrı bir sunucu ister. Birden çok kişi aynı anda yazabilir ve yedekleme hazır gelir.",
            ),
            Choice::new("Olduğu gibi kalsın", ""),
        ],
        ..Question::new(
            "a",
            "Veritabanı",
            "Kargo kayıtları için hangi veritabanını kullanayım? Seçimin göç betiğini de belirler.",
        )
    }
}
fn targets() -> Question {
    Question {
        free: true,
        many: true,
        options: vec![
            Choice::new("Windows", "Kurulum paketi ve zip"),
            Choice::new("Linux", "AppImage"),
            Choice::new("macOS", "Yalnızca Apple silicon"),
        ],
        ..Question::new("b", "Sistemler", "Hangi sistemler için paket hazırlayayım?")
    }
}
fn name() -> Question {
    Question {
        free: true,
        ..Question::new("c", "Paket adı", "Yeni paketin adı ne olsun?")
    }
}
