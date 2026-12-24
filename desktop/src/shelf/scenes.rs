//! Pictures of saved prompts, drafts that wait aside and what else a held key
//! or a new copy shows. Never compiled into the shipped app.
use super::*;
use crate::visual::{
    desk::home,
    showcase::{Scene, scene},
};

fn fill(app: &mut App) {
    home(app);
    (app.menu, app.toast, app.popup) = (None, None, None);
    let prompt = |name: &str, text: &str| Prompt {
        name: name.into(),
        text: text.into(),
    };
    app.saved.kept.prompts = vec![
        prompt(
            "kod-inceleme",
            "Bu dalın farkını incele. Yalnızca gerçek hataları yaz, her biri için dosya ve satır ver.",
        ),
        prompt("özet", "Bugün yaptıklarımızı beş maddede özetle."),
        prompt(
            "sürüm-notu",
            "Son sürümden bu yana gelen commit’lerden kullanıcıya dönük bir sürüm notu yaz.",
        ),
    ];
    let draft = |text: &str, pictures: usize, ago| Draft {
        text: text.into(),
        pictures: vec!["/a.png".into(); pictures],
        along: Default::default(),
        at: time::now() - ago,
    };
    app.saved.kept.drafts = vec![
        draft(
            "Kargo listesinde sayfalama yok, yüzlerce satır birden geliyor. Sayfalama ekle.",
            0,
            7300,
        ),
        draft(
            "Ekrandaki hizalama kaymış, ikinci sütun birinciden aşağıda duruyor.",
            2,
            540,
        ),
    ];
    let t = app.tab();
    t.draft = Content::new();
    t.pictures.clear()
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-prompts", |app| {
        fill(app);
        // The file of the test home would empty the list.
        let _ = app.update(Act::Open.into());
        Task::none()
    }),
    scene("show-prompts-new", |app| {
        fill(app);
        let _ = app.update(Act::Open.into());
        let _ = app.update(Act::New(None).into());
        let _ = app.update(Act::Name("Özet".into()).into());
        let words = Content::with_text("Bu haftanın işlerini üç cümlede özetle.");
        if let Some(Window::Form(form)) = &mut app.saved.open {
            form.text = words
        }
        app.update(Act::Save.into())
    }),
    scene("show-prompts-typed", |app| {
        app.saved.open = None;
        fill(app);
        app.tab().draft = Content::with_text("/");
        focus()
    }),
    scene("show-drafts", |app| {
        fill(app);
        app.update(Msg::Menu(Menu::Drafts))
    }),
    scene("show-drafts-aside", |app| {
        fill(app);
        app.tab().draft = Content::with_text("Yarım kalan bir mesaj");
        app.saved.kept.drafts.pop();
        app.update(Act::Aside.into())
    }),
    scene("show-numbers", |app| {
        fill(app);
        app.numbers.shown = true;
        Task::none()
    }),
    scene("show-setup", |app| {
        app.numbers.shown = false;
        fill(app);
        use crate::apart::setup::Set;
        let _ = app.update(Set::Open.into());
        let _ = app.update(Set::Text("make kur && make dene".into()).into());
        app.update(Set::Keep.into())
    }),
];
