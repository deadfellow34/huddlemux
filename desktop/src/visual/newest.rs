//! Pictures of two chats beside each other, and of the windows for work that goes on by
//! itself. Never compiled into the shipped app.
use super::{
    desk,
    showcase::{Scene, scene},
};
use crate::{
    app::{App, Msg},
    labels, pair, rounds,
    sidebar::act::Which,
    timed,
};

fn home(app: &mut App) {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    desk::home(app);
    let full = |t: &crate::app::Tab| t.ssh.is_none() && t.docs.len() > 1;
    app.active = app.tabs.iter().position(full).unwrap_or(app.active);
    app.left = app.width >= 990.;
}
pub(super) const SCENES: &[Scene] = &[
    scene("show-pair", |app| {
        home(app);
        let id = app.current().id;
        let other = |t: &&crate::app::Tab| t.id != id && t.ssh.is_none() && t.docs.len() > 1;
        let tab = app.tabs.iter().rev().find(other).map(|t| t.id);
        app.update(pair::Act::Open(Which { tab, row: None }).into())
    }),
    scene("show-pair-list", |app| {
        app.update(pair::Act::Another.into())
    }),
    scene("show-console", |app| {
        home(app);
        app.console_shown(false);
        app.update(crate::panel::Act::Show(crate::panel::Tab::Console).into())
    }),
    scene("show-console-end", |app| {
        home(app);
        app.console_shown(true);
        app.update(crate::panel::Act::Show(crate::panel::Tab::Console).into())
    }),
    // A real program in it, over the whole page.
    scene("show-console-full", |app| {
        home(app);
        app.console_filled(&std::env::temp_dir());
        let _ = app.update(crate::panel::Act::Show(crate::panel::Tab::Console).into());
        app.update(crate::panel::Act::Whole.into())
    }),
    scene("show-timed-form", |app| {
        home(app);
        let _ = app.update(timed::Act::Open.into());
        app.update(timed::Act::New.into())
    }),
    scene("show-rounds", |app| {
        home(app);
        app.update(rounds::Act::Open.into())
    }),
    scene("show-labels", |app| {
        home(app);
        let which = Which {
            tab: Some(app.current().id),
            row: None,
        };
        app.update(labels::Act::Open(which).into())
    }),
    // An answer that broke off, with where it stood.
    scene("show-broken", |app| {
        home(app);
        let t = app.tab();
        t.pending.clear();
        t.turn += 1;
        t.busy = true;
        t.begin_attempt("Posta kutularını tarat".into(), None);
        let a = t.attempt().expect("a turn");
        a.model = "gemini-4-neon".into();
        a.step(&huddlemux_core::stream::Tool {
            id: "1".into(),
            name: "Komut".into(),
            kind: "execute".into(),
            input: "py .scratch/hydra/parse_pmfw_exact_mailboxes.py".into(),
            status: "Çalışıyor".into(),
            ..Default::default()
        });
        a.failure = Some(huddlemux_core::failure::Failure::of(
            huddlemux_core::failure::Kind::Silent,
        ));
        a.finish(true, false, false);
        a.details = true;
        t.busy = false;
        iced::Task::none()
    }),
    scene("show-board", |app| {
        home(app);
        let dir = app.current().chat.cwd.to_string_lossy().into_owned();
        let one = |id: u64, text: &str, state: u8, computer: &str| {
            serde_json::json!({"id":id,"text":text,"state":state,"dir":dir,"space":computer,
                "computer":computer,"key":"","moved":id})
        };
        let all = vec![
            one(1, "Faturanın KDV toplamını düzelt, testini de yaz", 0, ""),
            one(2, "Stok sayfasına arama ekle", 0, ""),
            one(3, "Giriş ekranını sadeleştir", 1, ""),
            one(4, "Eski raporları arşive taşı", 2, ""),
            one(5, "Gece yedeğini denetle", 1, "Ofis"),
        ];
        let _ = app.update(crate::board::Act::Read(Ok((all, vec![]))).into());
        let _ = app.update(crate::board::Act::Open.into());
        app.update(crate::board::Act::Every(true).into())
    }),
    scene("show-timed-past", |app| {
        home(app);
        let now = huddlemux_core::time::now();
        let one = |id: u64, title: &str, state: &str, words: &str| {
            let at = now - id as i64 * 40_000;
            serde_json::json!({"id":id,"title":title,"at":at,"end":at + 340,"state":state,
                "words":words,"computer":"","key":"codex:a"})
        };
        let all = vec![
            one(
                1,
                "Testleri çalıştır, sonucu özetle",
                "done",
                "248 test geçti. Kalan yok.",
            ),
            one(
                2,
                "Bağımlılıkları denetle",
                "failed",
                "Bugünkü harcama sınırı doldu.",
            ),
        ];
        let _ = app.update(timed::Act::Past.into());
        let _ = app.update(timed::Act::PastRead(Ok((all, vec![]))).into());
        app.update(timed::Act::Show(1).into())
    }),
    scene("show-week", |app| {
        use huddlemux_core::{
            allowance::{Dashboard, Part},
            archive::week::Week,
            model::Provider,
            time,
        };
        home(app);
        let _ = app.update(crate::usage::week::Act::Open(true).into());
        let at = time::now();
        let part = |name: &str, cost| Part {
            name: name.into(),
            tokens: 9,
            cost,
            ..Part::default()
        };
        let day = |back, tokens| (time::since(at, back), Provider::Claude, tokens);
        let used = Dashboard {
            at,
            cost: 41.2,
            split: [Some(86_400_000), None, None, None],
            daily: vec![
                day(7, 9_000_000),
                day(5, 21_000_000),
                day(3, 14_000_000),
                day(1, 32_000_000),
            ],
            parts: [
                vec![],
                vec![],
                vec![
                    part("Faturanın toplamı yanlış", 22.4),
                    part("Stok araması", 18.8),
                ],
            ],
            ..Dashboard::default()
        };
        let week = Week {
            used,
            before: 55.,
            commits: vec!["fix: KDV toplamı doğru".into(), "feat: stokta arama".into()],
            count: 12,
        };
        app.update(crate::usage::week::Act::Told(app.extra.tries, Ok(Box::new(week))).into())
    }),
    scene("show-author", |app| {
        use huddlemux_core::archive::author::{Author, Commit, Wrote};
        home(app);
        let _ = app.update(crate::author::Act::Open.into());
        let _ = app.update(crate::author::Act::Typed("src/fatura.rs:42".into()).into());
        let at = huddlemux_core::time::now() - 90_000;
        let told = Author {
            text: "let kdv = toplam * oran;".into(),
            commit: Some(Commit {
                id: "810f7b7a21".into(),
                name: "Deniz".into(),
                at,
                subject: "fix: KDV toplamı doğru".into(),
            }),
            chat: Some(Wrote {
                provider: "claude".into(),
                session: "a1".into(),
                title: "Faturanın toplamı yanlış".into(),
                at: at - 600,
            }),
            short: false,
        };
        app.update(crate::author::Act::Told(0, Ok(told)).into())
    }),
    scene("show-cheaper", |app| {
        home(app);
        let t = app.tab();
        t.pending.clear();
        (t.approval, t.busy) = (None, false);
        t.state.context = Some(9_000);
        t.state.model = "claude-opus-5-6".into();
        t.chat.connection = huddlemux_core::connection::Connection::Claude;
        t.draft = iced::widget::text_editor::Content::with_text("Bu dosyayı kısaca açıkla");
        iced::Task::none()
    }),
    // The page of the small window, in a large one.
    scene("show-mini", |app| {
        home(app);
        for (i, t) in app.tabs.iter_mut().filter(|t| t.docs.len() > 1).enumerate() {
            (t.busy, t.fresh) = (i == 0, i == 1)
        }
        app.update(crate::mini::Act::Seen(false, None).into())
    }),
];
