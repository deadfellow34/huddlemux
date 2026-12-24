//! Pictures of a chat that is summarised or that another one grows out of. Never
//! compiled into the shipped app.
use super::{
    desk::home,
    showcase::{Scene, scene},
};
use crate::app::{App, Doc, Msg};
use crate::{branch::Act, side, touched::Touched, worker::Output};
use huddlemux_core::{
    actions::{Action as Wanted, Approval},
    connection::Connection,
    fork::{self, Fork},
    git::snapshot::{FileChange, Kind},
    model::Provider,
    stream::CommandInfo,
    subscription::UNSUMMED,
};
use iced::widget::text_editor::{Action, Content, Edit};

const TALK: [(bool, &str); 4] = [
    (
        true,
        "Kargo listesi yavaş açılıyor. Nedenini bul ve düzelt.",
    ),
    (
        false,
        "Liste her satır için ayrı sorgu atıyor. Sorguları tek seferde toplayıp sonucu iki dakika saklayan bir önbellek ekledim. Sayfa artık yarım saniyede açılıyor.",
    ),
    (true, "Önbellek yerine havuz kullanalım."),
    (
        false,
        "Önbelleği kaldırdım, bağlantıları bir havuzda tuttum. Testler geçiyor.",
    ),
];
/// A Codex chat in the folder of the repository.
fn codex(app: &mut App) {
    let _ = app.update(Msg::Escape);
    home(app);
    (app.menu, app.toast, app.popup) = (None, None, None);
    let dir = app.current().chat.cwd.clone();
    let _ = app.update(Msg::New(Connection::Codex));
    let info = |name: &str, description: &str| CommandInfo {
        name: name.into(),
        description: description.into(),
        hint: String::new(),
    };
    let t = app.tab();
    t.docs.clear();
    t.heights.clear();
    t.chat.cwd = dir;
    t.chat.id = Some("0199f3a2-6c1e-7a40-9d51-2f0b7c1e88aa".into());
    t.title = "Kargo listesini hızlandır".into();
    t.commands = vec![
        info("compact", "Konuşmayı özetler ve bağlamda yer açar"),
        info("pdf", "PDF dosyalarını okur, birleştirir ve doldurur"),
        info("surum-notu", "Commit’lerden sürüm notu yazar"),
    ];
    for (user, text) in TALK {
        t.add_doc(Doc::new(user, text.into()))
    }
    t.draft = Content::new();
}
/// The same chat, whose second turn has changed a file.
fn changed(app: &mut App) {
    codex(app);
    let t = app.tab();
    for (d, turn) in t.docs.iter_mut().zip([1, 1, 2, 2]) {
        d.mark = Fork::new("0199f3a2", Some(&format!("t{turn}")))
    }
    t.docs.pop();
    t.reflow();
    t.turn = 7;
    t.begin_attempt("".into(), Some(7));
    t.docs[3].append(TALK[3].1);
    let mut touched = Touched::default();
    touched.files.push(FileChange {
        path: "src/kargo.rs".into(),
        from: None,
        kind: Kind::Modified,
        added: Some(18),
        removed: Some(31),
    });
    t.attempt().unwrap().finish(false, false, false);
    t.learn(7, touched);
    t.response = None;
    t.docs[3].mark = Fork::new("0199f3a2", Some("t2"));
}

/// The last message ended so, with these words of Ortak.
fn refused(app: &mut App, words: &str, why: &str) -> iced::Task<Msg> {
    let t = app.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(words.to_owned().into(), None);
    t.notice = why.into();
    t.apply_output(Output::Done(Box::new(t.chat.clone()), Err(why.into())));
    crate::app::bottom()
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-codex-commands", |app| {
        codex(app);
        app.tab().draft = Content::with_text("/su");
        crate::app::focus()
    }),
    scene("show-codex-summary", |app| {
        codex(app);
        let t = app.tab();
        t.turn += 1;
        t.busy = true;
        t.begin_attempt("/compact".into(), None);
        t.attempt().unwrap().phase = "Konuşma özetleniyor".into();
        crate::app::bottom()
    }),
    scene("show-codex-summary-done", |app| {
        codex(app);
        let t = app.tab();
        t.add_doc(Doc::new(true, "/compact".into()));
        t.add_doc(Doc::new(
            false,
            "Konuşma özetlendi, bağlamda yer açıldı.".into(),
        ));
        t.state.context = Some(14_300);
        t.state.capacity = Some(272_000);
        app.right = true;
        crate::app::bottom()
    }),
    scene("show-branch-menu", |app| {
        changed(app);
        app.update(Msg::Popup(Some(crate::app::Popup::Message(2))))
    }),
    scene("show-branch-card", |app| {
        changed(app);
        let _ = app.update(Act::From(2, true).into());
        app.update(Act::sure(app, 2))
    }),
    scene("show-branch-quotes", |app| {
        changed(app);
        app.tab().docs[1].mark = None;
        app.update(Act::From(2, true).into())
    }),
    scene("show-branch-lost", |app| {
        changed(app);
        let _ = app.update(Act::From(2, true).into());
        let _ = app.update(Act::sure(app, 2));
        app.tab().draft = Content::new();
        refused(app, TALK[2].1, fork::LOST)
    }),
    scene("show-branch-lost-quotes", |app| {
        let input = app.current().turn;
        app.update(Act::Quotes(input).into())
    }),
    scene("show-codex-summary-failed", |app| {
        codex(app);
        refused(app, "/compact", UNSUMMED)
    }),
    scene("show-side-knows", |app| {
        codex(app);
        let _ = app.update(side::Act::Know.into());
        let words = "Havuz yerine önbelleği tutsak ne kaybederdik?".to_owned();
        app.update(side::Act::Text(Action::Edit(Edit::Paste(words.into()))).into())
    }),
    scene("show-side-knows-sure", |app| {
        let chat = app.current().chat.clone();
        let from = fork::whole(&chat, Provider::Codex).unwrap();
        let asked = "Soru: Havuz yerine önbelleği tutsak ne kaybederdik?\n\nBu bir yan soru. Yalnızca yanıtla, önceki işi sürdürme ve hiçbir şeyi değiştirme.";
        let _ = app.update(side::Act::Leave.into());
        app.tab().approval = Some((
            1,
            Approval {
                title: "Yan soru".into(),
                detail: asked.into(),
                action: Wanted::Aside(Provider::Codex, from, asked.into()),
            },
        ));
        iced::Task::none()
    }),
    scene("show-side-knows-not", |app| {
        app.tab().approval = None;
        let _ = app.update(side::Act::Open(None).into());
        app.update(side::Act::To(Provider::Claude).into())
    }),
];
