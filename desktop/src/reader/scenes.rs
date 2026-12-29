//! Pictures of the tab with the files of a project, over the one that the panel showed
//! before. Never compiled into the shipped app.
use super::Act;
use crate::{
    app::{App, Msg, Popup},
    diff,
    git::scenes::dir,
    palette::{Level, Move},
    panel::{self, Tab},
    preferences::Set,
    visual::showcase::{Scene, scene},
};
use iced::Task;
use std::fs;

const GUIDE: &str = "# Kurulum

Kargo takip, **Python 3.12** ile çalışır ve başka bir şey istemez.

## Başlatmak

1. Depoyu klonla ve klasöre gir.
2. Ayarları `src/ayar.py` içinde gözden geçir.
3. Sunucuyu başlat:

```sh
python -m kargo --port 8080 --gecikme 5
```

## Ayarlar

| Ad | Anlamı | Varsayılan |
| --- | --- | --- |
| `GECIKME` | Kaç günden sonra uyarı çıkar | 5 |
| `SAYFA` | Bir sayfadaki kargo sayısı | 50 |

> Sayfa boyunu 200’ün üstüne çıkarma: liste yavaşlar.
";

/// The project that the panel has shown before, with a page and a picture to look at.
fn project(app: &mut App) -> Task<Msg> {
    let work = dir("kargo-yan");
    fs::write(work.join("docs/baslangic.md"), GUIDE).unwrap();
    let picture = include_bytes!("../notify/huddlemux.png");
    fs::write(work.join("web/logo.png"), picture).unwrap();
    crate::panel::scenes::here(app);
    app.toast = None;
    let t = app.tab();
    t.title = "Kurulum yazısı".into();
    t.chat.cwd = work;
    app.reader.source = false;
    app.update(panel::Act::Show(Tab::Files).into())
}
fn open(app: &mut App, path: &str) -> Task<Msg> {
    app.update(Act::Open(path.into()).into())
}
fn listed(app: &App) -> bool {
    app.project_files().is_some()
}
fn read(app: &App) -> bool {
    listed(app) && app.reads().is_some_and(|open| open.page.is_some())
}
const fn file(name: &'static str, setup: fn(&mut App) -> Task<Msg>) -> Scene {
    Scene {
        name,
        setup,
        ready: read,
    }
}

pub(crate) const SCENES: &[Scene] = &[
    Scene {
        name: "show-files-tree",
        setup: |app| {
            let shown = project(app);
            let _ = app.update(Act::Fold("src/".into()).into());
            let _ = app.update(Act::Fold("web/".into()).into());
            shown
        },
        ready: listed,
    },
    file("show-files-code", |app| open(app, "src/takip.py")),
    scene("show-files-chosen", |_| {
        diff::choose("def listele", "bulunan = [k for k in kargolar")
    }),
    file("show-files-markdown", |app| open(app, "docs/baslangic.md")),
    scene("show-files-source", |app| app.update(Act::Source.into())),
    file("show-files-picture", |app| {
        app.reader.source = false;
        open(app, "web/logo.png")
    }),
    file("show-files-whole", |app| {
        let file = open(app, "src/takip.py");
        Task::batch([file, app.update(panel::Act::Whole.into())])
    }),
    scene("show-files-zoomed", |app| {
        app.panel.whole = false;
        app.update(Set::Zoom(125).into())
    }),
    scene("show-files-find", |app| {
        let _ = app.update(Set::Zoom(100).into());
        app.update(Move::Open(Level::Files, String::new()).into())
    }),
    scene("show-files-found", |app| {
        assert_eq!(app.popup, Some(Popup::Palette));
        app.update(Move::Typed("tak".into()).into())
    }),
    file("show-files-far", |app| {
        let _ = app.update(Msg::Popup(None));
        app.far("Ofis", dir("kargo-yan"));
        let shown = app.update(panel::Act::Show(Tab::Files).into());
        let file = open(app, "src/takip.py");
        Task::batch([shown, file, app.update(panel::Act::Whole.into())])
    }),
    scene("show-files-far-old", |app| {
        app.panel.whole = false;
        app.far_from("Ofis", "/home/deniz/magaza".into(), true);
        app.update(panel::Act::Show(Tab::Files).into())
    }),
];
