//! Pictures of the panel with the jobs, of the cards before one starts, and of
//! the details of a chat that has much to tell.
use super::showcase::{Scene, scene};
use crate::{
    app::{App, Msg, Page},
    tasks::{Act, Kind},
    work::{Action, Approval, TaskList},
};
use huddlemux_core::{
    connection::Connection,
    git::worktree::Worktree,
    jobs::{Brief, Plan, State},
    model::Provider,
    stream::CommandInfo,
};
use iced::Task;

const OUTPUT: &str =
    "============================= test session starts ==============================
platform darwin -- Python 3.13.1, pytest-8.3.4
rootdir: /Users/deniz/projeler/kargo-takip
collected 14 items

tests/test_takip.py ........                                             [ 57%]
tests/test_liste.py ..F...                                               [100%]

=================================== FAILURES ===================================
____________________________ test_yavas_sunucu ____________________________

    def test_yavas_sunucu(havuz):
        havuz.gecikme = 5
>       assert liste.getir(havuz, sinir=2) == []
E       TimeoutError: 2 saniye içinde yanıt gelmedi

tests/test_liste.py:41: TimeoutError
=========================== short test summary info ============================
FAILED tests/test_liste.py::test_yavas_sunucu - TimeoutError: 2 saniye içinde
========================= 1 failed, 13 passed in 6.02s =========================
";
const ANSWER: &str = "`liste.getir` zaman aşımını yakalamıyor. Üç yer etkileniyor:

1. `src/liste.py` içinde `getir` hatayı olduğu gibi yukarı veriyor.
2. `src/takip.py` aynı çağrıyı yapıyor ama `None` döndürüyor.
3. Testler yalnızca ikinci durumu deniyor.

Önerim, süre sınırını havuza taşımak:

```python
def getir(havuz, sinir=2):
    with havuz.baglan(zaman_asimi=sinir) as b:
        return b.sorgula(LISTE)
```

Böylece iki çağrı da aynı hatayı görür.";
const REVIEW: &str = "src/liste.py:41 · Bağlantı hata durumunda havuza geri verilmiyor. Uzun süren bir kesintide havuz boşalır.

src/takip.py:18 · Zaman aşımı `None` olarak dönüyor, çağıran bunu boş liste sanıyor.

tests/test_liste.py · Yavaş sunucu için bir test var, kopan bağlantı için yok.";

/// The chat whose folder is a repository.
pub(crate) fn home(app: &mut App) {
    let ours = |t: &crate::app::Tab| {
        t.ssh.is_none() && !t.docs.is_empty() && t.chat.cwd.ends_with("kargo-takip")
    };
    let mut place = app.tabs.iter().position(ours);
    if place.is_none() {
        // A scene before this one has taken it away. Any other of this computer will do.
        let near = |t: &crate::app::Tab| t.ssh.is_none();
        place = app.tabs.iter().position(near)
    }
    if place.is_none() {
        let (claude, dir) = (
            huddlemux_core::connection::Connection::Claude,
            app.prefs.dir.clone(),
        );
        let chat = app.fresh_chat(claude, dir);
        let _ = app.new_tab(chat, "Kargo takip hatasını düzelt".into());
        place = Some(app.active)
    }
    app.active = place.unwrap_or_default();
    app.page = Page::Chat;
    app.right = false;
    let t = app.tab();
    t.approval = None;
    t.pending.clear();
}
fn jobs(app: &mut App, selected: usize, output: &str) {
    use State::*;
    let all = [
        (6, "Yerel", "npm run dev", Running, "Çalışıyor", 734),
        (
            5,
            "Claude",
            "Zaman aşımı hatasının nedenini bul",
            Done,
            "Bitti",
            48,
        ),
        (
            4,
            "Yerel",
            "pytest -q tests --maxfail=1",
            Failed,
            "Hata 1",
            6,
        ),
        (3, "Codex", "Kod incelemesi", Done, "Bitti", 131),
        (2, "Yerel", "git fetch --all", Stopped, "Durduruldu", 3),
    ];
    let briefs = all.map(|(id, who, title, state, told, seconds)| Brief {
        id,
        who: who.into(),
        title: title.into(),
        line: if who == "Yerel" { title } else { "" }.into(),
        state,
        told: told.into(),
        seconds,
        dir: "/Users/deniz/projeler/kargo-takip".into(),
    });
    app.list = TaskList {
        revision: app.list.revision + 1,
        briefs: briefs.into(),
        output: output.into(),
        selected: Some(selected),
        ..Default::default()
    };
}
fn ask(app: &mut App, action: Action, detail: &str) -> Task<Msg> {
    app.tab().approval = Some((
        900,
        Approval {
            title: String::new(),
            detail: detail.into(),
            action,
        },
    ));
    Task::none()
}
fn run(app: &mut App, line: &str) -> Task<Msg> {
    let dir = app.current().chat.cwd.clone();
    match Plan::new(&dir, line) {
        Ok(plan) => ask(app, Action::Run(plan), ""),
        Err(_) => Task::none(),
    }
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-tasks-empty", |app| {
        home(app);
        app.list = TaskList {
            revision: app.list.revision + 1,
            ..Default::default()
        };
        app.tasks = false;
        app.update(Msg::Tasks)
    }),
    scene("show-tasks-running", |app| {
        let dir = app.current().chat.cwd.clone();
        let known = [
            "npm run dev",
            "npm run build",
            "npm run test",
            "npm run lint",
        ];
        let known = known.map(String::from).to_vec();
        app.prefs.commands = vec![(
            dir.to_string_lossy().into_owned(),
            "pytest -q tests --maxfail=1".into(),
        )];
        jobs(
            app,
            6,
            "> kargo-takip@1.4.0 dev\n> vite --port 5180\n\n  VITE v7.0.4  ready in 412 ms\n\n  ➜  Local:   http://localhost:5180/\n  ➜  Network: use --host to expose\n",
        );
        app.update(Act::Found(dir, known).into())
    }),
    scene("show-ask-shell", |app| {
        let _ = app.update(Act::Shell(true).into());
        run(
            app,
            "!npm run test -- --reporter=dot | tee test.log && echo $?",
        )
    }),
    scene("show-tasks-shell", |app| {
        app.tab().approval = None;
        app.work_input = "npm test | Select-String hata".into();
        Task::none()
    }),
    scene("show-tasks-failed", |app| {
        app.work_input.clear();
        let _ = app.update(Act::Shell(false).into());
        jobs(app, 4, OUTPUT);
        Task::none()
    }),
    scene("show-tasks-failed-tall", |app| app.update(Msg::Big)),
    scene("show-tasks-question", |app| {
        let _ = app.update(Msg::OutputQuestion("9-15 Bu test neden kaldı?".into()));
        app.update(Act::Ask.into())
    }),
    scene("show-tasks-answer", |app| {
        let _ = app.update(Act::Ask.into());
        jobs(app, 5, ANSWER);
        app.update(Act::Kind(Kind::Agent(Connection::Codex)).into())
    }),
    scene("show-tasks-review", |app| {
        jobs(app, 3, REVIEW);
        let _ = app.update(Msg::Big);
        app.update(Msg::ActionText("Havuz boyutunu ölç ve öneri yaz".into()))
    }),
    scene("show-tasks-tree", |app| {
        jobs(app, 2, "");
        let _ = app.update(Msg::ActionText(String::new()));
        app.update(Act::Kind(Kind::Tree).into())
    }),
    scene("show-ask-run", |app| {
        let _ = app.update(Act::Kind(Kind::Command).into());
        run(app, "git fetch --all --prune")
    }),
    scene("show-ask-run-shell", |app| {
        run(app, "git log --oneline | head -20")
    }),
    scene("show-ask-agent", |app| {
        let task = "Zaman aşımı hatasının nedenini bul. Yalnızca oku, dosya değiştirme.\n\nBaktığın dosyaları ve bulduğun nedeni kısaca yaz.";
        let action = Action::Agent(Provider::Claude, false, task.into());
        ask(app, action, "")
    }),
    scene("show-ask-tree", |app| {
        let dir = app.current().chat.cwd.clone();
        match Worktree::prepare(&dir, "yeni-tasarim") {
            Ok(tree) => ask(app, Action::Worktree(tree), ""),
            Err(_) => Task::none(),
        }
    }),
    scene("show-details-full", |app| {
        home(app);
        app.tasks = false;
        let t = app.tab();
        t.busy = false;
        t.state.context = Some(164_320);
        t.state.capacity = Some(200_000);
        t.chat.id = Some("0199f3a2-6c1e-7a40-9d51-2f0b7c1e88aa".into());
        t.commands = vec![CommandInfo {
            name: "compact".into(),
            description: "Özetler".into(),
            hint: String::new(),
        }];
        app.update(Msg::ToggleRight)
    }),
];
