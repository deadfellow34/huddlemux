//! Render the real launcher and dialogs without activating any provider or network job.
use super::{Act, App, Card, DialogKind, Msg, launcher::Change};
use crate::{lang::Language, testing::Window};
use iced::{Rectangle, Size};

fn screen(size: Size, language: Language) -> (App, Window) {
    let mut app = App::new().0;
    app.prefs.language = language;
    app.tab().chat.cwd = std::env::temp_dir().join("suite-first");
    let _ = app.update(Msg::Size(size));
    (app, Window::of(size))
}

fn visible(w: &mut Window, app: &App, size: Size, label: &str) -> Rectangle {
    let rect = w
        .spot(app, label)
        .unwrap_or_else(|| panic!("Missing {label}: {:?}", w.texts(app)));
    assert!(
        rect.width > 0.
            && rect.height > 0.
            && rect.x >= 0.
            && rect.y >= 0.
            && rect.x + rect.width <= size.width + 1.
            && rect.y + rect.height <= size.height + 1.,
        "{label} at {rect:?} outside {size:?}",
    );
    rect
}

/// The title, the search, the way out and the column stay where they are.
#[test]
fn another_tool_changes_nothing_but_the_page() {
    for size in [
        Size::new(608., 416.),
        Size::new(760., 520.),
        Size::new(1366., 728.),
        Size::new(2560., 1240.),
    ] {
        for (language, home, edit, close) in [
            (Language::Turkish, "Tüm araçlar", "Düzenle", "Kapat"),
            (Language::English, "All tools", "Edit", "Close"),
        ] {
            let (mut app, mut w) = screen(size, language);
            let _ = app.suite_act(Act::Open(DialogKind::Hub));
            let head = crate::lang::say(super::HUB_TITLE).into_owned();
            let mut frame = |app: &App| {
                [head.as_str(), home, edit, close].map(|label| {
                    let at = visible(&mut w, app, size, label);
                    [at.x, at.y, at.width].map(|side| (side * 10.).round() as i32)
                })
            };
            let before = frame(&app);
            for &kind in DialogKind::ALL {
                let _ = app.suite_act(Act::Open(kind));
                if size.width < 700. && kind != DialogKind::Hub {
                    // Without room for the column a button leads back.
                    let _ = app.suite_act(Act::Open(DialogKind::Hub));
                }
                assert_eq!(frame(&app), before, "{kind:?} at {size:?}");
            }
        }
    }
    crate::lang::choose(Language::Turkish);
}
#[test]
fn every_tool_names_itself_over_its_page() {
    for width in [608., 1366.] {
        let size = Size::new(width, 700.);
        let (mut app, mut w) = screen(size, Language::Turkish);
        for tool in super::hub::tools() {
            let _ = app.suite_act(Act::Open(tool.kind));
            let texts = w.texts(&app);
            let titles = texts.iter().filter(|t| *t == tool.kind.title()).count();
            // In the column and over the page, or over the page alone.
            let wanted = if width > 700. { 2 } else { 1 };
            assert!(titles >= wanted, "{:?}: {titles}", tool.kind);
            assert!(texts.iter().any(|t| t == tool.note), "{:?}", tool.kind);
        }
    }
}
#[test]
fn a_family_of_the_column_opens_and_closes() {
    let size = Size::new(1366., 728.);
    let (mut app, mut w) = screen(size, Language::Turkish);
    let _ = app.suite_act(Act::Open(DialogKind::Xray));
    let family = super::hub::FAMILIES
        .iter()
        .find(|family| {
            family
                .tools
                .iter()
                .any(|tool| tool.kind == DialogKind::Xray)
        })
        .unwrap();
    let title = DialogKind::Xray.title();
    let count = |w: &mut Window, app: &App| w.texts(app).iter().filter(|t| *t == title).count();
    assert_eq!(count(&mut w, &app), 2);
    w.settle_on(&mut app, family.title);
    assert_eq!(count(&mut w, &app), 1);
    w.settle_on(&mut app, family.title);
    assert_eq!(count(&mut w, &app), 2);
}
#[test]
fn a_window_that_opens_anew_opens_the_family_of_its_tool_alone() {
    let size = Size::new(1366., 728.);
    let (mut app, _) = screen(size, Language::Turkish);
    for kind in [DialogKind::Xray, DialogKind::Resources] {
        let _ = app.suite_act(Act::Open(kind));
    }
    app.extra.card = None;
    let _ = app.suite_act(Act::Open(DialogKind::Xray));
    let titles = [DialogKind::Xray, DialogKind::Resources].map(DialogKind::title);
    let texts = Window::of(size).texts(&app);
    assert_eq!(texts.iter().filter(|t| *t == titles[0]).count(), 2);
    assert!(!texts.iter().any(|t| t == titles[1]), "{texts:?}");
}
/// Five tabs with long names take a second line in a small window.
#[test]
fn the_pages_of_the_guide_stay_inside_a_small_window() {
    for size in [Size::new(608., 416.), Size::new(760., 520.)] {
        let (mut app, mut w) = screen(size, Language::English);
        let _ = app.guide_page(super::guide::Page::Learn);
        // The air around the window and the edge of the page.
        let right = size.width - 24. - 20.;
        for label in ["First steps", "Version and connection", "What's new"] {
            let at = visible(&mut w, &app, size, label);
            assert!(at.x + at.width <= right, "{label}: {at:?}");
        }
    }
    crate::lang::choose(Language::Turkish);
}
#[test]
fn a_held_back_message_is_a_question_and_not_a_tool() {
    let size = Size::new(1366., 728.);
    let (mut app, mut w) = screen(size, Language::Turkish);
    let _ = app.slash("/secrets");
    assert!(w.spot(&app, super::HUB_TITLE).is_some());
    app.tab().draft =
        iced::widget::text_editor::Content::with_text("host: my-box.tail99999.ts.net");
    assert!(app.suite_check_secrets(super::SendRoute::Send));
    assert!(w.spot(&app, super::HUB_TITLE).is_none());
    visible(&mut w, &app, size, "Vazgeç");
}

#[test]
fn a_tool_is_pinned_from_the_search_and_shortcuts_stay_project_local() {
    let (mut app, mut w) = screen(Size::new(900., 680.), Language::English);
    let _ = app.slash("/inbox");
    let _ = app.slash("/tools /inbox");
    w.settle_on(&mut app, "☆");
    assert_eq!(app.launch_choices().nth(1), Some(DialogKind::Inbox));
    let _ = app.slash("/tools");
    let labels = w.texts(&app);
    assert!(labels.iter().any(|s| s == "Favorites"));
    // On top of the column, in its family and on the first page.
    assert_eq!(labels.iter().filter(|s| s.as_str() == "Inbox").count(), 3);
    let _ = app.slash("/tools 1");
    assert!(matches!(
        app.extra.card,
        Some(Card::Suite(DialogKind::Inbox))
    ));

    let first = app.current().chat.cwd.clone();
    app.tab().chat.cwd = std::env::temp_dir().join("suite-other");
    let _ = app.slash("/tools");
    assert!(app.launch_choices().nth(1).is_none());
    app.tab().chat.cwd = first;
    assert_eq!(app.launch_choices().nth(1), Some(DialogKind::Inbox));
    let _ = app.suite_act(Act::Launcher(Change::Hide(DialogKind::Inbox)));
    assert!(app.launch_choices().nth(1).is_none());
    assert!(!w.texts(&app).iter().any(|s| s == "Inbox"));
    let _ = app.slash("/tools /inbox");
    assert!(w.texts(&app).iter().any(|s| s == "Inbox"));
}

#[test]
fn enter_opens_the_first_of_the_found_tools() {
    use iced::keyboard::{Modifiers, key::Named};
    for (filter, kind) in [
        ("/inbox", Some(DialogKind::Inbox)),
        (
            "ssh",
            super::hub::found("ssh").first().map(|tool| tool.kind),
        ),
        ("xyz-no-such-tool", None),
    ] {
        let (mut app, mut w) = screen(Size::new(900., 680.), Language::Turkish);
        let _ = app.slash("/tools");
        w.texts(&app);
        w.next(&app);
        let _ = app.suite_act(Act::FilterTools(filter.into()));
        assert_eq!(w.texts(&app).iter().any(|s| s == "Enter"), kind.is_some());
        for msg in w.key(&app, Named::Enter, Modifiers::empty()) {
            let _ = app.update(msg);
        }
        let kind = kind.unwrap_or(DialogKind::Hub);
        assert!(matches!(app.extra.card, Some(Card::Suite(current)) if current == kind));
    }
}

#[test]
fn a_tool_over_the_settings_blocks_their_tab_stops() {
    use crate::{app::SettingsTab, extra::Act as Extra};

    let (mut app, mut w) = screen(Size::new(1280., 800.), Language::Turkish);
    let _ = app.update(Msg::Preferences(SettingsTab::Tools));
    let behind = |msg: &Msg| matches!(msg, Msg::Tools(_) | Msg::Preferences(_));
    assert!(w.stops(&app).iter().any(behind));
    let _ = app.suite_act(Act::Open(DialogKind::Inbox));
    let stops = w.stops(&app);
    let leaves = |msg: &Msg| matches!(msg, Msg::Extra(Extra::Leave));
    assert!(stops.iter().any(leaves));
    assert!(!stops.iter().any(behind));
    let _ = app.update(Extra::Leave.into());
    assert!(w.stops(&app).iter().any(behind));
}

#[test]
fn the_search_stays_visible_while_the_families_scroll() {
    let size = Size::new(560., 530.);
    let (mut app, mut w) = screen(size, Language::Turkish);
    let _ = app.slash("/tools");
    let edit = visible(&mut w, &app, size, "Düzenle");
    let close = visible(&mut w, &app, size, "Kapat");
    let inbox = visible(&mut w, &app, size, "Gelen kutusu");
    let next = app.update(Msg::Further(crate::dialog::BODY));
    w.carry(&app, next);
    assert!(w.spot(&app, "Gelen kutusu").unwrap().y < inbox.y);
    assert_eq!(visible(&mut w, &app, size, "Düzenle"), edit);
    for filter in ["/inbox", "xyz-no-such-tool"] {
        let _ = app.suite_act(Act::FilterTools(filter.into()));
        assert_eq!(visible(&mut w, &app, size, "Kapat").y, close.y);
        assert_eq!(visible(&mut w, &app, size, "Düzenle").y, edit.y);
    }
}

#[test]
fn symbols_only_report_no_matches_after_the_current_search_finishes() {
    let (mut a, mut w) = screen(Size::new(608., 416.), Language::Turkish);
    let _ = a.suite_act(Act::Open(DialogKind::Context));
    let _ = a.pro_act(Act::CtxTab(0));
    let first = a.extra.suite.sym_request.as_ref().unwrap().key;
    let empty = "Bu adla bir işlev veya sınıf bulunamadı.";
    assert!(w.spot(&a, "Kodda aranıyor…").is_some());
    assert!(w.spot(&a, empty).is_none());
    let _ = a.pro_act(Act::SymQuery("abc".into()));
    let _ = a.pro_act(Act::SymLoaded(first, Ok(Default::default())));
    assert!(w.spot(&a, empty).is_none());
    let _ = a.pro_act(Act::SymSearch);
    let next = a.extra.suite.sym_request.as_ref().unwrap().key;
    let _ = a.pro_act(Act::SymLoaded(next, Err("offline".into())));
    assert!(w.spot(&a, "offline").is_some());
    assert!(w.spot(&a, empty).is_none());
    let _ = a.pro_act(Act::SymSearch);
    let last = a.extra.suite.sym_request.as_ref().unwrap().key;
    let _ = a.pro_act(Act::SymLoaded(last, Ok(Default::default())));
    assert!(w.spot(&a, empty).is_some());
}
