//! Pictures of the files a turn changed, over a real repository. Never compiled
//! into the shipped app.
use super::{Act, At, Records, Touched, Watch};
use crate::{
    app::{App, Msg, Popup},
    git::scenes::{dir, git, write},
    visual::{
        desk::home,
        shot,
        showcase::{Scene, scene},
    },
    worker::Output,
};
use huddlemux_core::{connection::Connection, time};
use iced::{Task, widget::text_editor::Content};
use std::{fs, path::Path, time::Duration};

const TRACK: &str = "from dataclasses import dataclass\nfrom datetime import date\n\nBEKLEYEN = {\"hazırlanıyor\", \"yolda\"}\n\n\n@dataclass\nclass Kargo:\n    no: str\n    durum: str\n    tarih: date\n\n\ndef listele(kargolar, arama=\"\"):\n    \"\"\"Aranan kargoları en yenisi önde olacak şekilde verir.\"\"\"\n    bulunan = [k for k in kargolar if arama in k.no]\n    return sorted(bulunan, key=lambda k: k.tarih, reverse=True)\n\n\ndef say(kargolar):\n    return len(kargolar)\n\n\ndef geciken(kargolar, bugun):\n    return [k for k in kargolar if (bugun - k.tarih).days > 5]\n";
const PAGE: &str = "<main>\n  <h1>Kargolar</h1>\n  <input id=\"arama\" placeholder=\"Takip numarası\">\n  <ul id=\"liste\"></ul>\n</main>\n";
const STYLE: &str = "#liste {\n  display: grid;\n  gap: 8px;\n}\n";
const GUIDE: &str = "# Kurulum\n\n1. `pip install -r requirements.txt`\n2. `python -m kargo`\n3. Tarayıcıda 8000 numaralı kapıyı aç.\n";

/// The project before the turn.
pub(crate) fn before(at: &Path) {
    fs::create_dir_all(at).unwrap();
    git(at, 0, &["init", "-q", "-b", "main"]);
    write(at, "src/takip.py", TRACK);
    write(at, "src/ayar.py", "GECIKME = 5\nSAYFA = 20\n");
    write(at, "web/liste.html", PAGE);
    write(at, "web/stil.css", STYLE);
    write(at, "web/eski_liste.js", "ciz(kargolar);\n".repeat(38));
    write(at, "docs/kurulum.md", GUIDE);
    write(at, "README.md", "# Kargo takip\n\nKargoları listeler.\n");
    write(at, "web/logo.png", [0u8, 1, 2, 3]);
    git(at, 90, &["add", "-A"]);
    git(at, 90, &["commit", "-q", "-m", "İlk sürüm"]);
}
pub(crate) fn during(at: &Path) {
    let track = TRACK
        .replace("BEKLEYEN = {\"hazırlanıyor\", \"yolda\"}\n", "BEKLEYEN = {\"hazırlanıyor\", \"yolda\", \"dağıtımda\"}\nBITEN = {\"teslim edildi\", \"iade edildi\"}\n")
        .replace("def listele(kargolar, arama=\"\"):\n    \"\"\"Aranan kargoları en yenisi önde olacak şekilde verir.\"\"\"\n    bulunan = [k for k in kargolar if arama in k.no]\n", "def listele(kargolar, arama=\"\", bitenler=False):\n    \"\"\"Aranan kargoları en yenisi önde olacak şekilde verir.\n\n    Teslim edilenler yalnızca `bitenler` istendiğinde listeye girer.\n    \"\"\"\n    bulunan = [k for k in kargolar if arama in k.no]\n    if not bitenler:\n        bulunan = [k for k in bulunan if k.durum not in BITEN]\n")
        .replace("def say(kargolar):\n    return len(kargolar)\n", "def say(kargolar):\n    return sum(k.durum in BEKLEYEN for k in kargolar)\n");
    write(at, "src/takip.py", track);
    write(
        at,
        "tests/test_takip.py",
        "from datetime import date\n\nfrom src.takip import Kargo, listele, say\n\nYOLDA = Kargo(\"TR-1\", \"yolda\", date(2026, 12, 20))\nBITTI = Kargo(\"TR-2\", \"teslim edildi\", date(2026, 12, 21))\n\n\ndef test_teslim_edilen_listede_yok():\n    assert listele([YOLDA, BITTI]) == [YOLDA]\n\n\ndef test_istenince_gelir():\n    assert listele([YOLDA, BITTI], bitenler=True) == [BITTI, YOLDA]\n\n\ndef test_sayi_bekleyenleri_sayar():\n    assert say([YOLDA, BITTI]) == 1\n",
    );
    let page = "  <label><input type=\"checkbox\" id=\"bitenler\"> Teslim edilenleri göster</label>\n  <ul id=\"liste\"></ul>\n";
    write(
        at,
        "web/liste.html",
        PAGE.replace("  <ul id=\"liste\"></ul>\n", page),
    );
    write(at, "web/stil.css", STYLE.replace("8px", "12px"));
    write(at, "web/logo.png", [0u8, 9, 8, 7, 6]);
    write(at, "src/ayar.py", "GECIKME = 5\nSAYFA = 50\n");
    fs::remove_file(at.join("web/eski_liste.js")).unwrap();
    fs::rename(at.join("docs/kurulum.md"), at.join("docs/baslangic.md")).unwrap();
    write(
        at,
        "README.md",
        "# Kargo takip\n\nBekleyen kargoları listeler. Teslim edilenler istenince görünür.\n",
    );
}
/// A finished turn that did this. The chat keeps the folder it shows.
pub(crate) fn turn(app: &mut App, ask: &str, answer: &str, touched: Touched) -> At {
    let t = app.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(ask.into(), None);
    t.apply_output(Output::Delta(answer.into()));
    if let Some(a) = t.attempt() {
        a.finish(false, true, false);
        a.start -= Duration::from_secs(154);
        a.started = Some(time::now() - 154);
        a.ended = Some(time::now())
    }
    t.busy = false;
    t.response = None;
    let at = At {
        tab: t.id,
        turn: t.turn,
    };
    t.learn(at.turn, touched);
    at
}
/// The last turn of the open chat.
fn last(app: &App) -> At {
    let t = app.current();
    At {
        tab: t.id,
        turn: t.turn,
    }
}
fn act(app: &mut App, act: Act) -> Task<Msg> {
    app.update(act.into())
}
pub(crate) fn read(app: &App) -> bool {
    let lines = app.current().lines.as_ref();
    lines.is_some_and(|l| l.file.is_some())
}
fn asked(app: &App) -> bool {
    app.current().restore.is_some()
}
/// No file is being put back.
fn still(app: &App) -> bool {
    let docs = app.current().docs.iter();
    let mut known = docs.filter_map(|d| d.attempt.as_ref()?.touched.as_ref());
    known.all(|t| !t.busy)
}

/// HUDDLEMUX_CASE=touched: a turn of the stand-in Codex, the files it changed and the way
/// back. scripts/turn_smoke.py looks at the folder afterwards.
pub(crate) fn live(app: &mut App) -> Task<Msg> {
    let over = !app.current().busy && app.tab().touched(1).is_some();
    match app.visual.stage {
        0 => {
            app.visual.stage = 1;
            app.tab().draft = Content::with_text("Listeyi düzelt.");
            app.update(Msg::Send)
        }
        1 if over => {
            let files = &app.tab().touched(1).unwrap().files;
            let names: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
            assert_eq!(names, ["eski/not.txt", "liste.txt", "yeni dosya.txt"]);
            shot(app, "touched-card")
        }
        2 => {
            app.visual.stage = 3;
            let at = last(app);
            act(app, Act::Undo(at, None))
        }
        3 if asked(app) => shot(app, "touched-question"),
        4 => {
            app.visual.stage = 5;
            act(app, Act::Answer(true))
        }
        5 if still(app) => {
            assert!(app.tab().touched(1).unwrap().all_back());
            shot(app, "touched-undone")
        }
        6 => app.update(Msg::Quit),
        _ => Task::none(),
    }
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-turn-files", |app| {
        home(app);
        app.menu = None;
        app.toast = None;
        let work = dir("kargo-panel");
        before(&work);
        app.records = Records::at(&dir("kayit"));
        let t = app.tab();
        t.side = None;
        t.carry = None;
        t.transfer = None;
        t.error.clear();
        t.chat.connection = Connection::Claude;
        let mut chat = t.chat.clone();
        chat.cwd = work.clone();
        let mut watch = Watch::begin(&app.records, &chat).unwrap();
        during(&work);
        watch.end();
        let answer = "Liste artık yalnızca bekleyen kargoları gösteriyor. Teslim edilenler için sayfaya bir seçenek ekledim ve üç test yazdım.";
        turn(
            app,
            "Teslim edilen kargolar listede görünmesin.",
            answer,
            watch.compare(&chat),
        );
        app.update(Msg::Latest)
    }),
    scene("show-turn-files-all", |app| {
        let at = last(app);
        let _ = act(app, Act::Whole(at));
        app.update(Msg::Latest)
    }),
    Scene {
        name: "show-turn-lines",
        setup: |app| {
            let at = last(app);
            let _ = act(app, Act::Whole(at));
            act(app, Act::Show(at, "src/takip.py".into()))
        },
        ready: read,
    },
    Scene {
        name: "show-turn-lines-new",
        setup: |app| {
            let at = last(app);
            act(app, Act::Show(at, "tests/test_takip.py".into()))
        },
        ready: read,
    },
    Scene {
        name: "show-turn-back-refused",
        setup: |app| {
            write(&dir("kargo-panel"), "src/ayar.py", "GECIKME = 7\n");
            let at = last(app);
            act(app, Act::Undo(at, Some("src/ayar.py".into())))
        },
        ready: asked,
    },
    Scene {
        name: "show-turn-back-one",
        setup: |app| {
            let _ = act(app, Act::Answer(false));
            let at = last(app);
            act(app, Act::Undo(at, Some("web/stil.css".into())))
        },
        ready: asked,
    },
    Scene {
        name: "show-turn-lines-undone",
        setup: |app| {
            let at = last(app);
            let write = act(app, Act::Answer(true));
            let show = act(app, Act::Show(at, "web/stil.css".into()));
            Task::batch([write, show])
        },
        ready: |app| still(app) && read(app),
    },
    scene("show-turn-files-part", |app| {
        app.toast = None;
        let _ = act(app, Act::Close);
        app.update(Msg::Latest)
    }),
    Scene {
        name: "show-turn-back",
        setup: |app| {
            let at = last(app);
            act(app, Act::Undo(at, None))
        },
        ready: asked,
    },
    Scene {
        name: "show-turn-back-all",
        setup: |app| {
            write(
                &dir("kargo-panel"),
                "src/ayar.py",
                "GECIKME = 5\nSAYFA = 50\n",
            );
            let _ = act(app, Act::Answer(false));
            let at = last(app);
            act(app, Act::Undo(at, None))
        },
        ready: asked,
    },
    Scene {
        name: "show-turn-undone",
        setup: |app| act(app, Act::Answer(true)),
        ready: still,
    },
    Scene {
        name: "show-turn-again",
        setup: |app| {
            app.toast = None;
            let at = last(app);
            act(app, Act::Redo(at, None))
        },
        ready: asked,
    },
    scene("show-turn-unknown", |app| {
        let _ = act(app, Act::Answer(false));
        let why = super::BARE;
        let touched = Touched {
            unknown: Some(why.into()),
            ..Touched::default()
        };
        let answer = "Notları `notlar.md` dosyasına yazdım.";
        turn(app, "Bunları not al.", answer, touched);
        let last = app.current().docs.len() - 1;
        let show = app.update(Msg::Latest);
        show.chain(app.update(Msg::Popup(Some(Popup::Message(last)))))
    }),
    scene("show-turn-files-far", |app| {
        let _ = app.update(Msg::Popup(None));
        app.far("Ofis", dir("kargo-panel"));
        app.tab().title = "Stok uyarısı".into();
        let answer = "Stok beşin altına inince ürünün yanında bir uyarı çıkıyor.";
        turn(app, "Stok azalınca uyar.", answer, Touched::default());
        if let Some(far) = &mut app.tab().ssh {
            far.changed = 4
        }
        app.update(Msg::Latest)
    }),
];
