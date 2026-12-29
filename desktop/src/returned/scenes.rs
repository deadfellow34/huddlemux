//! Pictures of a chat on another computer that shows, takes back and copies like one here, and
//! of the return to a message. The host is a folder of this computer (ssh/stub.rs). Never
//! compiled into the shipped app.
use super::Act;
use crate::{
    apart::onward,
    app::{App, Menu, Msg, Popup, SettingsTab},
    git::scenes::{dir, write},
    panel, reader,
    ssh::stub::{far_home, far_reach},
    touched::{self, scenes::before},
    visual::{
        desk::home,
        showcase::{Scene, scene},
    },
    worker::Output,
};
use huddlemux_core::{
    fork::Fork,
    git::{copy, snapshot::Store},
    time,
    turns::{Shelf, Watch},
};
use iced::{Task, widget::text_editor::Content};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

const ASKS: [(&str, &str); 2] = [
    (
        "Teslim edilen kargolar listede görünmesin.",
        "Liste artık yalnızca bekleyen kargoları gösteriyor. Teslim edilenler için sayfaya bir seçenek ekledim ve üç test yazdım.",
    ),
    (
        "Boş takip numarasında anlaşılır bir uyarı çıksın.",
        "Boş numara artık sunucuya gitmiyor, kutunun altında kısa bir uyarı çıkıyor.",
    ),
];

fn project() -> PathBuf {
    dir("ofis/kargo-panel")
}
fn second(at: &Path) {
    write(
        at,
        "web/uyari.js",
        "export const BOS = \"Takip numarasını yaz.\";\n\nexport function uyar(kutu) {\n  kutu.nextElementSibling.textContent = kutu.value.trim() ? \"\" : BOS;\n}\n",
    );
    write(at, "src/ayar.py", "GECIKME = 3\nSAYFA = 50\n");
}
/// One turn there. The program on that computer records it, and the window hears its end.
fn turn(app: &mut App, n: usize) -> Task<Msg> {
    let (ask, answer) = ASKS[n];
    let work = project();
    let t = app.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(ask.into(), None);
    let records = far_home(&work);
    let store = Store::open(&records.join("kayıt")).map(Arc::new);
    let watch = Watch::with(Shelf::of(&records), store, &work).unwrap();
    match n {
        0 => touched::scenes::during(&work),
        _ => second(&work),
    }
    let id = watch.end("claude", "ofis-1").0.id;
    t.apply_output(Output::Delta(answer.into()));
    if let Some(a) = t.attempt() {
        let age = 1500 - 1200 * n as i64;
        a.finish(false, true, false);
        a.start -= Duration::from_secs(154);
        a.started = Some(time::now() - age - 154);
        a.ended = Some(time::now() - age)
    }
    let end = app.far_tells_of(false, json!({"turn":id,"changed":1}));
    let t = app.tab();
    t.busy = false;
    t.response = None;
    // Without one the end of the last request would be in doubt.
    t.ssh.as_mut().unwrap().key = 7;
    t.chat.id = Some("ofis-1".into());
    let last = t.docs.len() - 1;
    t.docs[last].mark = Fork::new("ofis-1", Some(&format!("m{n}")));
    end
}
/// A chat on the computer in the office with two answers that changed files.
fn far(app: &mut App) -> Task<Msg> {
    home(app);
    app.menu = None;
    app.toast = None;
    app.popup = None;
    app.panel.whole = false;
    let work = project();
    before(&work);
    app.far("Ofis", work.clone());
    app.apart.reach = Some(far_reach(far_home(&work)));
    let space = app.current().ssh.as_ref().unwrap().space.clone();
    let link = app.ssh.links.get_mut(&space).unwrap();
    link.features.push("fork".into());
    app.tab().title = "Kargo listesi".into();
    let ends = Task::batch([turn(app, 0), turn(app, 1)]);
    Task::batch([ends, app.update(Msg::Latest)])
}
/// Every answer of the open chat knows its files.
fn known(app: &App) -> bool {
    let mut docs = app.current().docs.iter().filter(|d| !d.user);
    let known = |d: &crate::app::Doc| d.attempt.as_ref().is_some_and(|a| a.touched.is_some());
    docs.all(known)
}
/// The answer with this number of the open chat.
fn at(app: &App, turn: u64) -> touched::At {
    touched::At {
        tab: app.current().id,
        turn,
    }
}
fn asked(app: &App) -> bool {
    app.asked_return().is_some_and(|open| !open.looks)
}
fn listed(app: &App) -> bool {
    app.project_files().is_some()
}

pub(crate) const SCENES: &[Scene] = &[
    Scene {
        name: "show-far-card",
        setup: far,
        ready: known,
    },
    Scene {
        name: "show-far-lines",
        setup: |app| {
            let at = at(app, 1);
            app.update(touched::Act::Show(at, "src/takip.py".into()).into())
        },
        ready: touched::scenes::read,
    },
    Scene {
        name: "show-far-undo",
        setup: |app| {
            app.tab().lines = None;
            let at = at(app, 2);
            app.update(touched::Act::Undo(at, None).into())
        },
        ready: |app| app.current().restore.is_some(),
    },
    Scene {
        name: "show-far-files",
        setup: |app| {
            let _ = app.update(touched::Act::Answer(false).into());
            let shown = app.update(panel::Act::Show(panel::Tab::Files).into());
            let _ = app.update(reader::Act::Fold("src/".into()).into());
            let _ = app.update(reader::Act::Fold("web/".into()).into());
            shown
        },
        ready: listed,
    },
    scene("show-far-mention", |app| {
        app.panel.whole = false;
        app.right = false;
        let words = "Bunu da ekle: @li".to_owned();
        app.tab().draft = Content::new();
        let paste = iced::widget::text_editor::Edit::Paste(Arc::new(words));
        app.update(Msg::Edit(iced::widget::text_editor::Action::Edit(paste)))
    }),
    scene("show-return-menu", |app| {
        app.tab().draft = Content::new();
        app.update(Msg::Popup(Some(Popup::Message(0))))
    }),
    Scene {
        name: "show-return",
        setup: |app| {
            app.popup = None;
            app.update(Act::Ask(0).into())
        },
        ready: asked,
    },
    Scene {
        name: "show-return-partly",
        setup: |app| {
            let _ = app.update(Act::Leave.into());
            write(&project(), "web/stil.css", "#liste { display: flex }\n");
            app.update(Act::Ask(0).into())
        },
        ready: asked,
    },
    Scene {
        name: "show-returned",
        setup: |app| app.update(Act::Go(true).into()),
        ready: |app| !app.returning(),
    },
    Scene {
        name: "show-far-place",
        setup: |app| {
            let work = project();
            copy::make(&work, "Rapor sayfası", false, &[], &AtomicBool::new(false)).unwrap();
            app.far("Ofis", work.clone());
            app.tab().draft = Content::with_text("Rapor sayfasına haftalık toplam ekle.");
            let asks = app.update(Msg::Minute);
            Task::batch([asks, app.update(Msg::Menu(Menu::Place))])
        },
        ready: |app| app.picks_place(),
    },
    Scene {
        name: "show-far-onward",
        setup: |app| {
            app.menu = None;
            let begun = |t: &crate::app::Tab| t.ssh.is_some() && !t.docs.is_empty();
            app.active = app.tabs.iter().rposition(begun).unwrap();
            app.update(onward::Do::Ask(None).into())
        },
        ready: |app| app.apart.onward.is_some(),
    },
    Scene {
        name: "show-far-copies",
        setup: |app| {
            app.apart.onward = None;
            app.update(Msg::Preferences(SettingsTab::Copies))
        },
        ready: |app| app.apart.all.settled(),
    },
];
