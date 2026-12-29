//! Pictures of the preview. Never compiled into the shipped app. No browser runs, unless
//! HUDDLEMUX_PAGE names a page: then the last scenes show that one.
use super::{
    Act, Blocked, Card, Element, Engine, Hand, Live, Picture, Size, Why, element,
    engine::{Line, View},
    faults::Fault,
};
use crate::{
    app::{App, Msg},
    mosaic::Mosaic,
    panel::{self, Tab},
    visual::{
        setting,
        showcase::{Scene, scene},
    },
};
use iced::{Task, widget::image::Handle};
use image::{Rgba, RgbaImage};
use serde_json::json;
use std::{collections::HashMap, sync::Arc};

const PAGE: &str = "http://localhost:5173/kargolar";
const INK: [u8; 3] = [38, 50, 66];
const FAINT: [u8; 3] = [221, 226, 233];
const TEAL: [u8; 3] = [32, 140, 128];

/// A plain page with a list, as large as the view.
fn drawn(view: &View) -> RgbaImage {
    let by = view.zoom * view.scale;
    let side = |long: u32| (long as f32 * by).round().max(1.) as u32;
    let mut page = RgbaImage::from_pixel(
        side(view.size.0),
        side(view.size.1),
        Rgba([246, 248, 250, 255]),
    );
    let wide = view.size.0 as f32;
    let mut bar = |x: f32, y: f32, w: f32, h: f32, [r, g, b]: [u8; 3]| {
        for down in side(y as u32)..side((y + h) as u32).min(page.height()) {
            for right in side(x as u32)..side((x + w) as u32).min(page.width()) {
                page.put_pixel(right, down, Rgba([r, g, b, 255]))
            }
        }
    };
    bar(0., 0., wide, 56., INK);
    bar(20., 20., 130., 16., [246, 248, 250]);
    for row in 0..9 {
        let y = 80. + row as f32 * 74.;
        bar(20., y, wide - 40., 60., [255, 255, 255]);
        bar(36., y + 16., 120. + (row * 37 % 60) as f32, 12., INK);
        bar(36., y + 36., 170., 9., FAINT);
        bar(wide - 126., y + 16., 90., 28., TEAL);
    }
    page
}
/// The page of this size, in the room that the panel has.
fn fill(app: &mut App, size: Size) {
    let scale = crate::graphics::scale();
    let p = &mut app.extra.preview;
    p.size = size;
    let room = p.shared.view.get().map_or((600, 600), |view| view.size);
    let room = iced::Size::new(room.0 as f32, room.1 as f32);
    let view = size.view(room, scale);
    let page = drawn(&view);
    p.picture = Mosaic::new(page.as_raw(), page.dimensions()).map(|mosaic| Picture {
        mosaic,
        view: (view.size.0 as f32, view.size.1 as f32),
    });
}
fn picked(app: &App) -> Element {
    let wide = app
        .extra
        .preview
        .picture
        .as_ref()
        .map_or(600., |p| p.view.0);
    let seen = json!({"name": "button.durum.gecikti", "x": wide - 126., "y": 170, "w": 90, "h": 28,
        "text": "Gecikti", "html": "<button class=\"durum gecikti\">Gecikti</button>",
        "style": {"color": "rgb(255, 255, 255)", "background-color": "rgb(32, 140, 128)"}});
    element::element(&seen, &json!({"file": "src/Liste.tsx:42"}), PAGE).unwrap()
}
fn fault(words: &str, place: &str, times: u32) -> Fault {
    Fault {
        words: words.into(),
        place: place.into(),
        times,
    }
}
/// A page that is there, without a browser behind it.
fn there(app: &mut App) {
    let p = &mut app.extra.preview;
    p.engine = Some(Engine::sample(Line::sample().0, None));
    (p.ended, p.rests, p.card, p.picks) = (None, false, None, false);
    p.typed = "localhost:5173/kargolar".into();
    p.live = Live {
        url: PAGE.into(),
        back: true,
        ..Live::default()
    };
    // Every scene begins another chat, and the page of this one stays.
    p.pages = HashMap::new();
}
/// The page that HUDDLEMUX_PAGE names, in a real browser.
fn real(app: &mut App) -> Task<Msg> {
    let Ok(url) = setting("PAGE") else {
        return Task::none();
    };
    app.extra.preview.engine = None;
    app.update(super::show(url))
}
fn come(app: &App) -> bool {
    let p = &app.extra.preview;
    setting("PAGE").is_err() || (p.picture.is_some() && !p.live.loads)
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-preview-empty", |app| {
        panel::scenes::here(app);
        app.toast = None;
        app.tasks = false;
        let begun = app.update(Act::Begin.into());
        app.extra.preview.near = vec![5173, 8000];
        begun
    }),
    scene("show-preview-loads", |app| {
        there(app);
        app.extra.preview.live.loads = true;
        app.update(panel::Act::Show(Tab::Preview).into())
    }),
    scene("show-preview-page", |app| {
        app.extra.preview.live.loads = false;
        fill(app, Size::Panel);
        let faults = &mut app.extra.preview.live.faults;
        faults.add(fault("TypeError: Cannot read properties of undefined (reading 'durum')\n    at satir (Liste.tsx:42)", "/src/Liste.tsx:42", 1));
        for _ in 0..3 {
            faults.add(fault("404 (Not Found)", "/api/kargolar", 1))
        }
        Task::none()
    }),
    scene("show-preview-picks", |app| {
        let mark = picked(app).mark;
        let p = &mut app.extra.preview;
        (p.picks, p.live.over, p.live.hand) = (true, Some(mark), Hand::Arrow);
        Task::none()
    }),
    scene("show-preview-element", |app| {
        let own = picked(app);
        let picture = RgbaImage::from_pixel(180, 56, Rgba([32, 140, 128, 255]));
        let seen = Handle::from_rgba(180, 56, picture.as_raw().clone());
        let p = &mut app.extra.preview;
        (p.picks, p.live.over) = (false, None);
        p.card = Some(Card::Element {
            own,
            picture: Some((Arc::new(picture), seen)),
            wish: "Gecikenler kırmızı olsun".into(),
        });
        Task::none()
    }),
    Scene {
        name: "show-preview-message",
        setup: |app| app.update(Act::Add.into()),
        ready: |app| app.current().pictures.iter().any(|shot| shot.drawn()),
    },
    scene("show-preview-faults", |app| app.update(Act::Faults.into())),
    scene("show-preview-elsewhere", |app| {
        app.extra.preview.card = None;
        app.update(super::show("https://ornek.com/fiyatlar"))
    }),
    scene("show-preview-blocked", |app| {
        let p = &mut app.extra.preview;
        (p.live.leaves, p.live.blocked) = (None, Some(Blocked::Download));
        fill(app, Size::Phone);
        Task::none()
    }),
    scene("show-preview-refused", |app| {
        app.extra.preview.live.blocked = None;
        app.extra.preview.live.failed = Some("net::ERR_CONNECTION_REFUSED".into());
        Task::none()
    }),
    scene("show-preview-missing", |app| {
        let p = &mut app.extra.preview;
        (p.engine, p.ended, p.live.failed) = (None, Some(Why::Missing), None);
        p.size = Size::Panel;
        Task::none()
    }),
    Scene {
        name: "show-preview-real",
        setup: real,
        ready: come,
    },
    Scene {
        name: "show-preview-real-desktop",
        setup: |app| app.update(Act::Size(Size::Desktop).into()),
        ready: come,
    },
];
