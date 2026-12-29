//! Pictures of the page about the settings that stay the same.
//! HUDDLEMUX_FROM=show-alike begins here.
use super::*;
use crate::visual::showcase::{Scene, scene};
use serde_json::json;

fn state(app: &App) -> State {
    State {
        last: time::now() - 140,
        doc: "a".into(),
        ..State::fresh(true, app.alike_first().unwrap_or_default())
    }
}
fn kept() -> Kept {
    let one = |name: &str| (key(DESKTOP, name), json!({}));
    Kept {
        at: time::now() - 3 * 86_400,
        here: true,
        items: ["colors", "keys", "density", "clock"].map(one).into(),
    }
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-alike", |app| {
        app.extra.card = None;
        app.ssh_saved();
        app.far("Ofis", "/srv/proje".into());
        for link in app.ssh.links.values_mut() {
            link.features = vec![FEATURE.into()]
        }
        let _ = app.update(Msg::Preferences(SettingsTab::Sync));
        let state = state(app);
        let own = &mut app.extra.alike;
        (own.state, own.met) = (Some(state), true);
        own.came = vec!["Tema ve renkler".into(), "Kısayollar".into()];
        Task::none()
    }),
    scene("show-alike-asks", |app| {
        let names = [
            "Tema ve renkler",
            "Mesaj yoğunluğu",
            "Saatleri göster",
            "Kısayollar",
            "Yanıt bitince daralt",
            "Bildirim sesi",
            "Kota uyarı eşiği",
        ];
        app.extra.alike.asks = Some(names.map(String::from).into());
        Task::none()
    }),
    scene("show-alike-back", |app| {
        let own = &mut app.extra.alike;
        (own.asks, own.kept) = (None, Some(kept()));
        own.left.insert(list::prompt_key("yayın"), Why::Secret);
        own.failure = "Eşitlenen ayarların dosyası kullanılamıyor.".into();
        Task::none()
    }),
    scene("show-alike-off", |app| {
        app.extra.alike = Own {
            state: Some(State::default()),
            ..Own::default()
        };
        Task::none()
    }),
    scene("show-alike-toast", |app| {
        let _ = app.update(Msg::Page(Page::Chat));
        app.toast = None;
        app.toast(Toast::note("Öbür bilgisayardan 3 ayar geldi."))
    }),
];
