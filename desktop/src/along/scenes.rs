//! Pictures of what goes with a message. Never compiled into the shipped app.
use super::{Act, Kept, Paste, talk};
use crate::{
    app::{App, Doc, Msg, focus},
    composer::Listing,
    palette::{Level, Move},
    visual::{
        desk::home,
        showcase::{Scene, scene},
    },
};
use huddlemux_core::connection::Connection;
use iced::widget::text_editor::{Action, Content, Edit};
use std::sync::Arc;

const LINE: &str =
    "2026-03-14 09:12:41 HATA havuz: 2 saniye içinde yanıt gelmedi, istek yeniden denenecek";

fn fill(app: &mut App) {
    home(app);
    (app.menu, app.toast, app.popup) = (None, None, None);
    let t = app.tab();
    t.unload();
    t.draft = Content::with_text("Bu kayıtta hata ilk nerede başlıyor?");
    for lines in [1240, 180] {
        t.along.lay(Paste::new(&vec![LINE; lines].join("\n")))
    }
}

const TALK: &[&str] = &[
    "Takip sorgusu için süre sınırı kaç olsun?",
    "3 saniye öneriyorum. Kargo sunucusu 2,4 saniyede yanıt veriyor, 5 saniye ise sayfayı bekletir.",
    "Tamam, 3 saniye. Bir kez de yeniden denesin.",
    "Yaptım: `havuz.baglanti(timeout=3.0)` ve tek yeniden deneme. İkisi de `ayar.py` içinde.",
    "password=ornek ile dene",
    "Deneme geçti, 14 test yeşil.",
];
/// A box with earlier chats beside its words.
fn talks(app: &mut App, words: &str, long: bool) {
    fill(app);
    app.mention = None;
    let t = app.tab();
    t.unload();
    t.draft = Content::with_text(words);
    let said = |i: usize, text: &str| (i.is_multiple_of(2), text.to_owned());
    let short: Vec<_> = TALK.iter().enumerate().map(|(i, t)| said(i, t)).collect();
    let more: Vec<_> = (0..40).map(|i| said(i, &LINE.repeat(40))).collect();
    let limit = talk::sample(
        "Zaman aşımı sınırını kararlaştır",
        Connection::Claude,
        &short,
    );
    let log = talk::sample("Sunucu kayıtlarını incele", Connection::Codex, &more);
    t.along
        .take_in(if long { vec![limit, log] } else { vec![limit] });
}
/// The logs of the chats are here, as far as the lists can tell.
fn logged(app: &mut App) {
    home(app);
    (app.menu, app.toast, app.popup) = (None, None, None);
    let mut library = (*app.library).clone();
    for row in &mut library.rows {
        row.chat.source = Some("/proje.jsonl".into())
    }
    app.library = Arc::new(library);
    app.arrange();
    let dir = app.current().chat.cwd.clone();
    let files = [
        "docs/",
        "src/",
        "tests/",
        "README.md",
        "src/depo.py",
        "src/kargo.py",
    ];
    let more = ["src/takip.py", "tests/test_takip.py"];
    app.files = Listing::of(dir, &[&files[..], &more].concat());
    let t = app.tab();
    t.unload();
    t.draft = Content::new();
}
fn types(app: &mut App, words: &str) -> iced::Task<Msg> {
    let paste = Edit::Paste(Arc::new(words.into()));
    app.update(Msg::Edit(Action::Edit(paste)))
}

pub(crate) const SCENES: &[Scene] = &[
    // More than one message takes, which is said before it is sent.
    scene("show-paste-long", |app| {
        fill(app);
        focus()
    }),
    scene("show-paste", |app| {
        fill(app);
        let along = &mut app.tab().along;
        along.pastes.remove(0);
        along.lay(Paste::new(&vec!["kargo;Ankara;yolda;3"; 1240].join("\n")));
        focus()
    }),
    scene("show-paste-window", |app| {
        let key = app.current().along.pastes[1].key;
        app.update(Act::Paste(key, Kept::Show(true)).into())
    }),
    scene("show-talk-any", |app| {
        logged(app);
        types(app, "@")
    }),
    scene("show-talk-found", |app| {
        logged(app);
        types(app, "Oradaki kararla sürdür: @kar")
    }),
    scene("show-talk-palette", |app| {
        logged(app);
        app.update(Move::Open(Level::Talks, String::new()).into())
    }),
    scene("show-talk", |app| {
        talks(app, "Aynı sınırı rapor sorgusuna da ekle.", false);
        focus()
    }),
    scene("show-talk-window", |app| {
        let key = app.current().along.talks[0].key;
        app.update(talk::Do::Show(key, true).into())
    }),
    // More than one message takes: the longest of them gives way.
    scene("show-talk-cut", |app| {
        talks(
            app,
            &"Aynı sınırı rapor sorgusuna da ekle. ".repeat(1900),
            true,
        );
        focus()
    }),
    scene("show-talk-cut-window", |app| {
        let key = app.current().along.talks[1].key;
        app.update(talk::Do::Show(key, true).into())
    }),
    scene("show-talk-sent", |app| {
        talks(app, "Aynı sınırı rapor sorgusuna da ekle.", false);
        let t = app.tab();
        let raw = t.written().text;
        t.unload();
        t.draft = Content::new();
        t.add_doc(Doc::new(true, raw));
        t.follow = true;
        focus()
    }),
    scene("show-paste-over", |app| {
        app.tab().pasted = None;
        app.tab().unload();
        app.tab().draft = Content::new();
        focus()
    }),
];
