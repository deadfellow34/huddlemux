//! Pictures of messages with pictures. Never compiled into the shipped app.
use super::{Act, Shot, Source, next};
use crate::{
    app::{App, Doc, Msg},
    git::scenes::dir,
    visual::{
        desk::home,
        shot,
        showcase::{Scene, scene},
    },
    worker::{Message, Output},
};
use huddlemux_core::{chat, connection::Connection, picture::Picture, time};
use iced::{Task, widget::text_editor::Content};
use image::{Rgb, RgbImage};
use std::{path::PathBuf, time::Duration};

const PAPER: [u8; 3] = [246, 247, 249];
const INK: [u8; 3] = [52, 60, 72];
const FAINT: [u8; 3] = [214, 219, 226];
const TEAL: [u8; 3] = [32, 140, 128];
const AMBER: [u8; 3] = [226, 158, 52];

/// A sheet of paper to draw simple shapes on.
struct Sheet(RgbImage);
impl Sheet {
    fn new(width: u32, height: u32, color: [u8; 3]) -> Self {
        Self(RgbImage::from_pixel(width, height, Rgb(color)))
    }
    fn bar(&mut self, x: u32, y: u32, width: u32, height: u32, color: [u8; 3]) {
        for down in y..(y + height).min(self.0.height()) {
            for right in x..(x + width).min(self.0.width()) {
                self.0.put_pixel(right, down, Rgb(color))
            }
        }
    }
    fn save(self, name: &str) -> PathBuf {
        let at = dir("ekran-goruntuleri");
        std::fs::create_dir_all(&at).unwrap();
        let path = at.join(name);
        self.0.save(&path).unwrap();
        path
    }
}
/// A list of parcels, as a browser shows it.
fn list() -> PathBuf {
    let mut s = Sheet::new(1280, 800, PAPER);
    s.bar(0, 0, 1280, 64, INK);
    s.bar(32, 22, 180, 20, PAPER);
    for row in 0..8 {
        let y = 120 + row * 78;
        s.bar(48, y, 1184, 62, [255, 255, 255]);
        s.bar(72, y + 22, 150 + (row * 37) % 90, 16, INK);
        s.bar(420, y + 22, 260 - (row * 53) % 120, 16, FAINT);
        let color = if row % 3 == 1 { AMBER } else { TEAL };
        s.bar(1060, y + 16, 140, 30, color);
    }
    s.save("kargo-listesi.png")
}
/// The same on a phone.
fn phone() -> PathBuf {
    let mut s = Sheet::new(780, 1600, PAPER);
    s.bar(0, 0, 780, 130, INK);
    s.bar(48, 60, 260, 30, PAPER);
    for row in 0..6 {
        let y = 180 + row * 226;
        s.bar(40, y, 700, 196, [255, 255, 255]);
        s.bar(76, y + 40, 300 + (row * 71) % 160, 26, INK);
        s.bar(76, y + 92, 420, 20, FAINT);
        s.bar(76, y + 132, 160, 36, if row == 2 { AMBER } else { TEAL });
    }
    s.save("telefon.png")
}
/// How many parcels were late, by day.
fn chart() -> PathBuf {
    let mut s = Sheet::new(1000, 560, [255, 255, 255]);
    for (i, high) in [180, 240, 150, 320, 420, 260, 90].into_iter().enumerate() {
        let color = if high > 400 { AMBER } else { TEAL };
        s.bar(90 + i as u32 * 122, 480 - high, 78, high, color);
    }
    s.bar(60, 480, 880, 3, INK);
    s.save("gecikenler.png")
}
fn shots(paths: Vec<PathBuf>) -> (Vec<Shot>, Task<Msg>) {
    let open = |path: PathBuf| Shot::new(next(), Picture::open(&path).unwrap());
    let shots: Vec<_> = paths.into_iter().map(open).collect();
    let look = Task::batch(shots.iter().map(Shot::look));
    (shots, look)
}
/// Every picture in view has been read.
fn seen(app: &App) -> bool {
    let t = app.current();
    let sent = t.docs.iter().flat_map(|d| &d.pictures);
    let large = t.viewer.as_ref().is_none_or(|v| v.large.get().is_some());
    large && t.pictures.iter().chain(sent).all(|s| s.seen().is_some())
}
/// The chat of the other pictures, with nothing open over it.
fn chat(app: &mut App) {
    home(app);
    app.menu = None;
    app.toast = None;
    let t = app.tab();
    t.side = None;
    t.carry = None;
    t.transfer = None;
    t.error.clear();
    t.notice.clear();
    t.chat.connection = Connection::Claude;
}
/// A finished turn that began with these pictures.
fn turn(app: &mut App, text: &str, pictures: Vec<Shot>, answer: &str) {
    let t = app.tab();
    t.turn += 1;
    t.busy = true;
    let text = text.into();
    t.begin_attempt(Message { text, pictures }, None);
    t.apply_output(Output::Delta(answer.into()));
    if let Some(a) = t.attempt() {
        a.finish(false, true, false);
        a.start -= Duration::from_secs(41);
        a.started = Some(time::now() - 41);
        a.ended = Some(time::now())
    }
    t.busy = false;
    t.response = None;
}
fn act(app: &mut App, act: Act) -> Task<Msg> {
    app.update(act.into())
}
/// A picture that waits in the message box, for the drawing editor.
pub(crate) fn boxed(app: &mut App) -> Task<Msg> {
    chat(app);
    let (shots, look) = shots(vec![list()]);
    app.tab().pictures = shots;
    app.tab().draft = Content::with_text("Geciken kargolar neden sarı?");
    Task::batch([look, app.update(Msg::Latest)])
}
/// HUDDLEMUX_CASE=pictures: pictures that are dropped on the window reach the stand-in
/// Codex, and one that is gone keeps its message here. scripts/turn_smoke.py looks at
/// what was sent.
pub(crate) fn live(app: &mut App) -> Task<Msg> {
    let at = app.current().chat.cwd.clone();
    let over = !app.current().busy;
    match app.visual.stage {
        0 => {
            app.visual.stage = 1;
            let files = ["ekran.png", "ikinci.png", "notlar.txt"];
            app.update(Msg::Dropped(files.map(|name| at.join(name)).to_vec()))
        }
        1 if app.current().pictures.len() == 2 && seen(app) => {
            let words = app.current().draft.text();
            assert_eq!(words.trim(), "@notlar.txt");
            app.tab().draft = Content::with_text("Bunları karşılaştır.");
            shot(app, "pictures-box")
        }
        2 => {
            app.visual.stage = 3;
            app.update(Msg::Send)
        }
        3 if over => {
            assert!(app.current().pictures.is_empty());
            shot(app, "pictures-sent")
        }
        4 => {
            app.visual.stage = 5;
            app.update(Msg::Dropped(vec![at.join("ekran.png")]))
        }
        5 if app.current().pictures.len() == 1 && seen(app) => {
            app.visual.stage = 6;
            std::fs::remove_file(at.join("ekran.png")).unwrap();
            app.update(Msg::Send)
        }
        6 if over => {
            let last = app.current().docs.last().and_then(|d| d.attempt.as_ref());
            assert!(last.is_some_and(|a| a.refusal.is_some()));
            shot(app, "pictures-gone")
        }
        7 => app.update(Msg::Quit),
        _ => Task::none(),
    }
}
/// The last message of the user.
fn asked(app: &App) -> usize {
    app.current().docs.iter().rposition(|d| d.user).unwrap()
}

const SUMMARY: &str = "This session is being continued from a previous conversation that ran out of context. The summary below covers the earlier portion of the conversation.

Summary:

1. **Primary Request and Intent**: The filter of the parcel list drops rows whose date is empty. Fix it, then run the tests.
2. **Files and Code**: `src/kargo/liste.py` (the filter), `tests/kargo_test.py`
3. **Pending Tasks**: Run all tests and report what is still broken.";
pub(crate) const SCENES: &[Scene] = &[
    Scene {
        name: "show-picture-box",
        setup: |app| {
            chat(app);
            let (shots, look) = shots(vec![list(), phone(), chart()]);
            let t = app.tab();
            t.pictures = shots;
            t.draft = Content::with_text("Telefonda liste neden bu kadar uzun görünüyor?");
            Task::batch([look, app.update(Msg::Latest)])
        },
        ready: seen,
    },
    scene("show-picture-api", |app| {
        app.tab().chat.connection = Connection::Anthropic;
        app.tab().draft = Content::new();
        app.tab().pictures.truncate(1);
        Task::none()
    }),
    Scene {
        name: "show-picture-sent",
        setup: |app| {
            chat(app);
            app.tab().pictures.clear();
            let (shots, look) = shots(vec![list(), phone(), chart()]);
            let ask = "Telefonda liste neden bu kadar uzun görünüyor?";
            let answer = "Telefonda her kargo kendi kartında duruyor ve kartların arasında çok boşluk var. İki satırı tek satıra indirirsem ekrana iki kat daha fazla kargo sığar.";
            turn(app, ask, shots, answer);
            Task::batch([look, app.update(Msg::Latest)])
        },
        ready: seen,
    },
    Scene {
        name: "show-picture-view",
        setup: |app| {
            let doc = Source::Doc(asked(app));
            act(app, Act::Show(doc, 0))
        },
        ready: seen,
    },
    Scene {
        name: "show-picture-view-tall",
        setup: |app| act(app, Act::Step(true)),
        ready: seen,
    },
    Scene {
        name: "show-picture-view-broken",
        setup: |app| {
            let _ = act(app, Act::Close);
            // The first bytes say what it is, and then it ends.
            let path = dir("ekran-goruntuleri").join("yarim.png");
            std::fs::write(&path, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
            let (shots, look) = shots(vec![path]);
            app.tab().pictures = shots;
            Task::batch([look, act(app, Act::Show(Source::Box, 0))])
        },
        ready: seen,
    },
    Scene {
        name: "show-picture-one",
        setup: |app| {
            let _ = act(app, Act::Close);
            app.tab().pictures.clear();
            let (shots, look) = shots(vec![chart()]);
            let answer =
                "En çok gecikme cuma günü olmuş: 42 kargo. Pazar günü yalnızca 9 kargo gecikmiş.";
            turn(app, "Ekteki görsele bak.", shots, answer);
            Task::batch([look, app.update(Msg::Latest)])
        },
        ready: seen,
    },
    Scene {
        name: "show-picture-queue",
        setup: |app| {
            let (one, first) = shots(vec![phone()]);
            let (many, second) = shots(vec![list(), phone(), chart(), list()]);
            let t = app.tab();
            t.turn += 1;
            t.busy = true;
            t.begin_attempt("Kartları birleştir.".into(), None);
            t.apply_output(Output::Delta("Önce karttaki boşluklara bakıyorum.".into()));
            t.followups.can_steer = true;
            for (text, pictures) in [
                ("Bitince şu ekranla karşılaştır.", one.clone()),
                ("Sonra bunların hepsini dene.", many.clone()),
                ("En son özet yaz.", Vec::new()),
            ] {
                let t = app.tab();
                t.pictures = pictures;
                t.draft = Content::with_text(text);
                let _ = app.queue_action(crate::follow::Action::Add);
            }
            app.tab().pictures = one;
            app.tab().draft = Content::with_text("Bunu da ekle.");
            Task::batch([first, second, app.update(Msg::Latest)])
        },
        ready: seen,
    },
    scene("show-picture-menu", |app| {
        let t = app.tab();
        t.busy = false;
        t.response = None;
        t.followups = Default::default();
        t.pictures.clear();
        t.draft = Content::new();
        if let Some(a) = t.attempt() {
            a.finish(false, true, false)
        }
        app.update(Msg::Menu(crate::app::Menu::Add))
    }),
    scene("show-picture-drop", |app| {
        let _ = app.update(Msg::Escape);
        act(app, Act::Over(true))
    }),
    scene("show-picture-old", |app| {
        let _ = act(app, Act::Over(false));
        let t = app.tab();
        let old = |user, text: &str, pictures| chat::Message {
            user,
            text: text.into(),
            pictures,
            at: Some(time::now() - 86_400),
            ..Default::default()
        };
        t.docs = vec![
            Doc::from_message(old(true, "Bu iki ekranı karşılaştır.", 2)),
            Doc::from_message(old(
                false,
                "İkinci ekranda arama kutusu listenin altında kalmış.",
                0,
            )),
            Doc::from_message(old(true, "[Görsel]", 0)),
            Doc::from_message(old(false, "Burada da aynı sorun var.", 0)),
        ];
        t.reflow();
        app.update(Msg::Latest)
    }),
    // The context was full in between.
    scene("show-recap", |app| {
        let old = |user, text: &str| {
            Doc::from_message(chat::Message {
                user,
                text: text.into(),
                at: Some(time::now() - 86_400),
                ..Default::default()
            })
        };
        app.tab().docs = vec![
            old(
                true,
                "Kargo listesindeki süzgeci düzelt, sonra testleri çalıştır.",
            ),
            old(false, "Süzgeç düzeldi. Şimdi testleri çalıştırıyorum."),
            old(true, SUMMARY),
            old(
                false,
                "Kaldığım yerden sürdürüyorum: 42 testin hepsi geçti.",
            ),
        ];
        app.tab().reflow();
        app.update(Msg::Latest)
    }),
    scene("show-recap-open", |app| app.update(Msg::Unfold(2))),
    Scene {
        name: "show-picture-gone",
        setup: |app| {
            let (shots, look) = shots(vec![list()]);
            let why = "kargo-listesi.png okunamadı. Taşınmış ya da silinmiş olabilir.";
            let t = app.tab();
            t.turn += 1;
            t.busy = true;
            let text = "Bu ekranda ne eksik?".into();
            t.begin_attempt(
                Message {
                    text,
                    pictures: shots,
                },
                None,
            );
            if let Some(a) = t.attempt() {
                a.finish(true, false, false);
                a.refusal = Some(why.into())
            }
            t.busy = false;
            t.response = None;
            Task::batch([look, app.update(Msg::Latest)])
        },
        ready: seen,
    },
    // Files for a chat on another computer, before they go and on their way.
    Scene {
        name: "show-far-files",
        setup: |app| {
            app.far("Ofis", "/srv/proje".into());
            let at = dir("ekran-goruntuleri");
            let plain = ["kargo-raporu-aralik-2026.pdf", "gecikenler.xlsx"].map(|n| at.join(n));
            for path in &plain {
                std::fs::write(path, "Kargo").unwrap()
            }
            app.tab().draft = Content::with_text("Rapordaki sayılar bu ekranla uyuyor mu?");
            app.update(Msg::Dropped([vec![list()], plain.to_vec()].concat()))
        },
        ready: |app| app.current().pictures.len() == 3 && seen(app),
    },
    scene("show-far-files-menu", |app| {
        app.update(Msg::Menu(crate::app::Menu::Add))
    }),
    scene("show-far-files-model", |app| {
        let models = huddlemux_core::catalog::Catalog::default().models(&app.current().chat);
        let model = |m: &huddlemux_core::catalog::Choice| serde_json::json!({"name":m.id,"levels":m.levels.join(" "),"both":true});
        let models: Vec<_> = models.iter().map(model).collect();
        for link in app.ssh.links.values_mut() {
            link.providers[0]["models"] = serde_json::json!(models)
        }
        app.update(Msg::Menu(crate::app::Menu::Model))
    }),
    scene("show-far-files-go", |app| {
        let _ = app.update(Msg::Escape);
        app.far_brings(38);
        Task::none()
    }),
    Scene {
        name: "show-far-files-sent",
        setup: |app| {
            app.tab().ssh.as_mut().unwrap().bringing = None;
            let sent = std::mem::take(&mut app.tab().pictures);
            let answer = "Üç satır uyuşmuyor. Raporda 42 geciken kargo var, ekranda 39.";
            turn(app, "Rapordaki sayılar bu ekranla uyuyor mu?", sent, answer);
            app.tab().draft = Content::new();
            app.update(Msg::Latest)
        },
        ready: seen,
    },
    scene("show-far-files-old", |app| {
        app.far_from("Ofis", "/srv/proje".into(), true);
        app.update(Msg::Attach(false))
    }),
];
