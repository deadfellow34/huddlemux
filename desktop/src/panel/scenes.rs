//! Pictures of the panel beside a chat, over a real repository. Never compiled into the
//! shipped app.
use super::{Act, Tab};
use crate::{
    app::{App, Msg, Page},
    git::{
        Call,
        scenes::{answered, come, dir, git, read},
    },
    preferences::Set,
    touched::{
        Records, Touched, Watch,
        scenes::{before, during, turn},
    },
    visual::{
        showcase::{Scene, scene},
        size,
    },
};
use huddlemux_core::connection::Connection;
use iced::{Size, Task, window};

const ASK: &str = "Teslim edilen kargolar listede görünmesin. İsteyen yine de görebilsin.";
const ANSWER: &str = "Liste artık yalnızca bekleyen kargoları gösteriyor.

- `listele` teslim edilenleri `bitenler` istenmedikçe listeye almıyor.
- `say` yalnızca bekleyenleri sayıyor, başlıktaki sayı da buna uydu.
- Sayfaya “Teslim edilenleri göster” seçeneğini ekledim.

Üç yeni testle birlikte bütün testler geçiyor.";

/// A new chat on this computer.
pub(crate) fn here(app: &mut App) {
    let _ = app.update(Msg::Popup(None));
    let near = app.tabs.iter().find(|t| t.ssh.is_none()).map(|t| t.id);
    if let Some(near) = near.filter(|_| app.current().ssh.is_some()) {
        let _ = app.update(Msg::Focus(near));
    }
    let _ = app.update(Msg::New(Connection::Claude));
    app.page = Page::Chat;
}
/// A chat whose turn has just changed the project.
fn worked(app: &mut App) {
    let work = dir("kargo-yan");
    before(&work);
    app.records = Records::at(&dir("kayit-yan"));
    here(app);
    app.tasks = false;
    app.toast = None;
    let t = app.tab();
    t.title = "Teslim edilenleri gizle".into();
    t.chat.cwd = work.clone();
    let chat = t.chat.clone();
    let mut watch = Watch::begin(&app.records, &chat).unwrap();
    during(&work);
    watch.end();
    turn(app, ASK, ANSWER, watch.compare(&chat));
}
fn show(app: &mut App, tab: Tab) -> Task<Msg> {
    let panel = app.update(Act::Show(tab).into());
    Task::batch([panel, app.update(Msg::Latest)])
}
fn sized(to: Size) -> Task<Msg> {
    window::oldest().and_then(move |id| window::resize(id, to))
}
fn open(app: &mut App, file: &str) -> Task<Msg> {
    app.update(Call::Open(file.into()).into())
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-panel-details", |app| {
        worked(app);
        show(app, Tab::Details)
    }),
    Scene {
        name: "show-panel-changes",
        setup: |app| show(app, Tab::Changes),
        ready: read,
    },
    Scene {
        name: "show-panel-file",
        setup: |app| open(app, "src/takip.py"),
        ready: read,
    },
    scene("show-panel-list", |app| app.update(Msg::ToggleLeft)),
    scene("show-panel-whole", |app| {
        app.panel.list = false;
        app.update(Act::Whole.into())
    }),
    Scene {
        name: "show-panel-split",
        setup: |app| {
            app.panel.whole = true;
            app.update(Act::Split(true).into())
        },
        ready: read,
    },
    Scene {
        name: "show-panel-split-all",
        setup: |app| app.update(Call::All.into()),
        ready: read,
    },
    Scene {
        name: "show-panel-zoomed",
        setup: |app| {
            app.panel.whole = false;
            let one = app.update(Act::Split(false).into());
            let file = open(app, "src/takip.py");
            Task::batch([one, file, app.update(Set::Zoom(125).into())])
        },
        ready: read,
    },
    // It closes when the room for it goes, and lies over the chat when it is opened there.
    Scene {
        name: "show-panel-small",
        setup: |app| {
            let zoom = app.update(Set::Zoom(100).into());
            zoom.chain(sized(Size::new(800., 700.)))
        },
        ready: |app| app.width < 830. && !app.panel_open(),
    },
    Scene {
        name: "show-panel-over",
        setup: |app| show(app, Tab::Changes),
        ready: read,
    },
    Scene {
        name: "show-panel-clean",
        setup: |app| {
            let work = dir("kargo-yan");
            git(&work, 0, &["add", "-A"]);
            git(&work, 0, &["commit", "-q", "-m", "Teslim edilenleri gizle"]);
            let first = size(Size::new(app.width, app.height));
            sized(first).chain(app.update(Act::Look.into()))
        },
        ready: |app| app.width > 830. && come(app),
    },
    Scene {
        name: "show-panel-far",
        setup: |app| {
            let work = dir("kargo-yan");
            git(&work, 0, &["reset", "-q", "HEAD~1"]);
            app.right = false;
            app.far("Ofis", work);
            app.tab().title = "Stok uyarısı".into();
            let answer = "Stok beşin altına inince ürünün yanında bir uyarı çıkıyor.";
            turn(app, "Stok azalınca uyar.", answer, Touched::default());
            show(app, Tab::Changes)
        },
        ready: |app| answered(app) && app.changes_known() > 0,
    },
    scene("show-panel-closed", |app| app.update(Msg::ToggleRight)),
];
