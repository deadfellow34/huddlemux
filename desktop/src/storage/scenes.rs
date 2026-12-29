//! Pictures of the page about old chats, its question and its hint, and of a search in the
//! messages of another computer. HUDDLEMUX_FROM=show-old-chats begins here.
use super::*;
use crate::{
    app::Page,
    visual::showcase::{Scene, scene},
};
use serde_json::{Value, json};

fn state() -> State {
    State {
        days: 30,
        folder: Some((8 * storage::GB + storage::GB / 2, 1240)),
        soon: 15,
        ..State::default()
    }
}
fn office(app: &App) -> String {
    app.storage_places().pop().map(|p| p.id).unwrap_or_default()
}
fn tell(app: &mut App, place: String, state: State) {
    let _ = app.storage_act(Act::Told(place, Ok(state)));
}
fn hit(n: u64, dir: &str, bin: &str, title: &str, user: bool, text: &str) -> Value {
    let last = huddlemux_core::time::now() - 7 * 3600 * (n * n + 1) as i64;
    json!({"n":n,"project":"kargo","dir":dir,"provider":bin,"session":format!("s{n}"),
        "title":title,"last":last,"at":last,"user":user,"text":text})
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-old-chats", |app| {
        app.extra.card = None;
        app.far("Ofis", "/srv/proje".into());
        for link in app.ssh.links.values_mut() {
            link.features = vec![
                storage::FEATURE.into(),
                huddlemux_core::remote::bridge::search::FEATURE.into(),
            ]
        }
        let _ = app.update(Msg::Preferences(SettingsTab::Storage));
        tell(app, HERE.into(), state());
        let there = State {
            days: 90,
            source: settings::Source::User,
            folder: Some((23 * storage::GB, 3120)),
            limit: 20 * storage::GB,
            archive: true,
            packed: 412,
            early: 38,
            room: 610 << 20,
            raw: 5 * storage::GB,
            ..State::default()
        };
        tell(app, office(app), there);
        Task::none()
    }),
    scene("show-old-chats-typed", |app| {
        let _ = app.storage_act(Act::Days(HERE.into(), Some("45".into())));
        app.storage_act(Act::Limit(HERE.into(), Some("15".into())))
    }),
    scene("show-old-chats-end", |_| {
        iced::widget::operation::snap_to_end(crate::preferences::PREFERENCES)
    }),
    scene("show-old-chats-ask", |app| {
        let plan = Plan {
            chats: 340,
            bytes: 3 * storage::GB,
            over: 0,
        };
        let change = limit(5 * storage::GB);
        app.storage_act(Act::Planned(HERE.into(), change, Ok(plan)))
    }),
    scene("show-old-chats-hint", |app| {
        app.extra.card = None;
        app.prefs.old_chats.clear();
        let _ = app.update(Msg::Page(Page::Chat));
        app.storage_act(Act::Told(office(app), Ok(state())))
    }),
    scene("show-far-search", |app| {
        app.toast = None;
        let hits = [
            hit(
                0,
                "/home/deniz/projeler/kargo-takip",
                "codex",
                "Kargo takip hatasını düzelt",
                true,
                "Kargo ekranında takip numarası boşken sayfa kapanıyor, önce bunu bulalım.",
            ),
            hit(
                1,
                "/home/deniz/magaza",
                "claude",
                "Sipariş özetini sadeleştir",
                false,
                "Takip numarası artık siparişin altında duruyor ve kopyalanabiliyor.",
            ),
            hit(
                3,
                "/home/deniz/notlar",
                "claude",
                "Haftalık rapor taslağı",
                false,
                "Rapora her paketin takip numarası ile teslim günü eklendi.",
            ),
        ];
        app.far_found(
            "takip numarası",
            json!({"hits":hits,"done":412,"failed":0,"more":false}),
        )
    }),
    scene("show-far-search-old", |app| {
        for link in app.ssh.links.values_mut() {
            link.features = vec!["search-log-v1".into()]
        }
        let open =
            crate::palette::Move::Open(crate::palette::Level::Chats, "takip numarası".into());
        app.update(open.into())
    }),
];
