//! Language, theme and size. The page itself shows what they do.
use super::frame::rows;
use crate::{
    app::App,
    kit::{segmented, setting},
    lang::{Language, say},
    preferences::{Set, ZOOMS},
    theme::{Ink, weight},
    view::{El, small},
};
use iced::{font::Weight, widget::column};

pub(super) fn view(a: &App, c: Ink) -> El<'_> {
    let zoom = a.prefs.zoom;
    let sizes = [
        ("%90", ZOOMS[0]),
        ("%100", ZOOMS[1]),
        ("%110", ZOOMS[2]),
        ("%125", ZOOMS[3]),
        ("%150", ZOOMS[4]),
    ]
    .map(|(title, n)| (title, n == zoom, Set::Zoom(n).into()));
    let theme = column![
        crate::lang::text("Renk modu")
            .size(14)
            .font(weight(Weight::Medium))
            .color(c.fg),
        small(
            "Sistem seçiliyken Windows’la birlikte değişir. Daha çok tema Ayarlar → Görünüm’de.",
            c.muted
        ),
        a.mode_cards(c)
    ];
    rows(
        [
            Some(language(a, c)),
            Some(theme.spacing(8).into()),
            Some(setting(
                "Arayüz boyutu",
                "Yazılar, düğmeler ve boşluklar birlikte büyür.",
                segmented(sizes, c),
                c,
            )),
        ],
        c,
    )
}
fn language(a: &App, c: Ink) -> El<'_> {
    let all = [
        ("Türkçe", Language::Turkish),
        ("English", Language::English),
    ];
    let now = a.prefs.language;
    let all = all.map(|(title, one)| (title, one == now, Set::Language(one).into()));
    let hint = "Pencerenin dili. Asistanın yanıt dili bundan bağımsızdır.";
    setting("Uygulama dili", hint, segmented(all, c), c)
}
pub(super) fn said(a: &App) -> String {
    let p = &a.prefs;
    let mode = match (p.theme, p.dark(a.system_dark)) {
        (0, _) => "Sistem",
        (_, true) => "Koyu",
        _ => "Açık",
    };
    format!("{} · {} · %{}", p.language, say(mode), p.zoom)
}
