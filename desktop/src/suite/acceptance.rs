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

#[test]
fn small_and_regular_windows_keep_the_tool_actions_separate_in_both_languages() {
    for size in [Size::new(560., 460.), Size::new(1280., 800.)] {
        for (language, history, resources, inbox, open, close) in [
            (
                Language::Turkish,
                "Zaman Makinesi",
                "Kaynaklar ve süreçler",
                "Gelen kutusu",
                "Aç",
                "Kapat",
            ),
            (
                Language::English,
                "Time Machine",
                "Resources and processes",
                "Inbox",
                "Open",
                "Close",
            ),
        ] {
            let (mut app, mut w) = screen(size, language);
            let _ = app.slash("/tools /historypoints");
            let labels = w.texts(&app);
            assert_eq!(
                labels.iter().filter(|s| s.as_str() == history).count(),
                1,
                "{labels:?}"
            );
            assert!(!labels.iter().any(|s| s.contains("/inbox")));
            let title = visible(&mut w, &app, size, history);
            let star = visible(&mut w, &app, size, "☆");
            let launch = visible(&mut w, &app, size, open);
            assert!(
                title.x + title.width <= star.x && star.x + star.width <= launch.x,
                "{title:?}, {star:?}, {launch:?}"
            );
            for (cmd, label) in [
                ("/historypoints", history),
                ("/inbox", inbox),
                ("/resources", resources),
                ("/xray", "Context X-Ray"),
            ] {
                let _ = app.slash(cmd);
                let heading = visible(&mut w, &app, size, label);
                let dismiss = visible(&mut w, &app, size, close);
                assert!(
                    heading.y + heading.height < dismiss.y,
                    "{cmd}: {heading:?} / {dismiss:?}"
                );
            }
        }
    }
}

#[test]
fn tool_commands_use_a_separate_column_only_when_there_is_room() {
    for (language, note) in [
        (
            Language::Turkish,
            "İzinler, hatalar ve çalışan görevler (/inbox)",
        ),
        (
            Language::English,
            "Requests, errors and running tasks (/inbox)",
        ),
    ] {
        for width in [560., 1080.] {
            let size = Size::new(width, 600.);
            let (mut app, mut w) = screen(size, language);
            let _ = app.slash("/tools");
            if width < 600. {
                visible(&mut w, &app, size, note);
            } else {
                let label = note.strip_suffix(" (/inbox)").unwrap();
                assert!(w.texts(&app).iter().any(|s| s == label));
                let summary = visible(&mut w, &app, size, label);
                let cmd = visible(&mut w, &app, size, "/inbox");
                let star = visible(&mut w, &app, size, "☆");
                assert!(summary.x + summary.width <= cmd.x && cmd.x + cmd.width <= star.x);
            }
        }
    }
}

#[test]
fn pinning_from_search_deduplicates_recent_items_and_shortcuts_stay_project_local() {
    let (mut app, mut w) = screen(Size::new(900., 680.), Language::English);
    let _ = app.slash("/inbox");
    let _ = app.slash("/tools /inbox");
    w.settle_on(&mut app, "☆");
    assert_eq!(app.launch_choices().nth(1), Some(DialogKind::Inbox));
    let _ = app.slash("/tools");
    let labels = w.texts(&app);
    assert!(labels.iter().any(|s| s.contains("Favorites")));
    assert_eq!(labels.iter().filter(|s| s.as_str() == "Inbox").count(), 1);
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
fn category_browsing_keeps_pinned_items_and_search_still_reaches_other_categories() {
    let size = Size::new(560., 530.);
    let (mut app, mut w) = screen(size, Language::English);
    let _ = app.slash("/tools");
    let _ = app.suite_act(Act::Launcher(Change::Favorite(DialogKind::Xray)));
    w.settle_on(&mut app, "Context");
    let labels = w.texts(&app);
    assert_eq!(
        labels
            .iter()
            .filter(|s| s.as_str() == "Context X-Ray")
            .count(),
        1
    );
    assert!(!labels.iter().any(|s| s == "Inbox"));
    let _ = app.suite_act(Act::FilterTools("/inbox".into()));
    visible(&mut w, &app, size, "Inbox");
    let _ = app.suite_act(Act::FilterTools(String::new()));
    assert!(!w.texts(&app).iter().any(|s| s == "Inbox"));
    w.settle_on(&mut app, "All");
    assert!(w.texts(&app).iter().any(|s| s == "Inbox"));
}

#[test]
fn enter_only_launches_an_unambiguous_search_result() {
    use iced::keyboard::{Modifiers, key::Named};
    let (mut app, mut w) = screen(Size::new(900., 680.), Language::Turkish);
    let _ = app.slash("/tools");
    w.texts(&app);
    w.next(&app);
    for filter in ["ssh", "/inbox"] {
        let _ = app.suite_act(Act::FilterTools(filter.into()));
        assert_eq!(
            w.texts(&app).iter().any(|s| s == "Enter"),
            filter == "/inbox"
        );
        for msg in w.key(&app, Named::Enter, Modifiers::empty()) {
            let _ = app.update(msg);
        }
        let kind = if filter == "ssh" {
            DialogKind::Hub
        } else {
            DialogKind::Inbox
        };
        assert!(matches!(app.extra.card, Some(Card::Suite(current)) if current == kind));
    }
}

#[test]
fn on_small_screens_edit_actions_sit_below_the_clickable_description() {
    let size = Size::new(560., 520.);
    let (mut app, mut w) = screen(size, Language::English);
    let _ = app.slash("/tools /inbox");
    let _ = app.suite_act(Act::Launcher(Change::Manage));
    let title = visible(&mut w, &app, size, "Inbox");
    let hide = visible(&mut w, &app, size, "Hide");
    let star = visible(&mut w, &app, size, "☆");
    let open = visible(&mut w, &app, size, "Open");
    assert!(title.y + title.height < hide.y);
    assert!(hide.x + hide.width <= star.x && star.x + star.width <= open.x);
    w.settle_on(&mut app, "Inbox");
    assert!(matches!(
        app.extra.card,
        Some(Card::Suite(DialogKind::Inbox))
    ));
}

#[test]
fn tool_dialog_blocks_the_focused_settings_search_and_its_tab_stops() {
    use crate::{app::SettingsTab, extra::Act as Extra};
    use iced::{
        advanced::widget::operation::focusable,
        keyboard::{Modifiers, key::Named},
    };

    let (mut app, mut w) = screen(Size::new(1280., 800.), Language::Turkish);
    let _ = app.update(Msg::Preferences(SettingsTab::Tools));
    w.settle_on(&mut app, "Araç merkezi");
    let _ = app.suite_act(Act::FilterTools("/inbox".into()));
    let mut focus = focusable::focus::<()>("suite-tools-filter".into());
    w.operate(&app, &mut focus);
    let filters = |msg: &Msg| matches!(msg, Msg::Extra(Extra::Suite(Act::FilterTools(_))));
    assert!(w.press(&app, "x", Modifiers::empty()).iter().any(filters));
    for msg in w.key(&app, Named::Enter, Modifiers::empty()) {
        let _ = app.update(msg);
    }
    assert!(matches!(
        app.extra.card,
        Some(Card::Suite(DialogKind::Inbox))
    ));
    assert!(!w.press(&app, "y", Modifiers::empty()).iter().any(filters));
    let stops = w.stops(&app);
    assert!(
        stops
            .iter()
            .any(|msg| matches!(msg, Msg::Extra(Extra::Leave)))
    );
    assert!(!stops.iter().any(|msg| matches!(
        msg,
        Msg::Tools(_)
            | Msg::Preferences(_)
            | Msg::Extra(Extra::Suite(Act::Open(DialogKind::Inbox)))
    )));
    let _ = app.update(Extra::Leave.into());
    assert!(w.texts(&app).iter().any(|s| s == "Araç merkezi"));
    assert_eq!(app.extra.suite.hub_filter, "/inbox");
}

#[test]
fn tools_filter_stays_visible_and_a_category_change_starts_at_the_top() {
    let size = Size::new(560., 530.);
    let (mut app, mut w) = screen(size, Language::Turkish);
    let _ = app.slash("/tools");
    let before = visible(&mut w, &app, size, "Otomasyon");
    let inbox = visible(&mut w, &app, size, "Gelen kutusu");
    let next = app.update(Msg::Further(crate::dialog::BODY));
    w.carry(&app, next);
    assert!(w.spot(&app, "Gelen kutusu").unwrap().y < inbox.y);
    assert_eq!(visible(&mut w, &app, size, "Otomasyon"), before);
    for action in w.clicked(&app, "Otomasyon") {
        let reset = app.update(action);
        w.carry(&app, reset);
    }
    assert_eq!(visible(&mut w, &app, size, "Gelen kutusu").y, inbox.y);
    let close = visible(&mut w, &app, size, "Kapat");
    let edit = visible(&mut w, &app, size, "Düzenle");
    for filter in ["/inbox", "xyz-no-such-tool"] {
        let _ = app.suite_act(Act::FilterTools(filter.into()));
        assert_eq!(visible(&mut w, &app, size, "Kapat").y, close.y);
        assert_eq!(visible(&mut w, &app, size, "Düzenle").y, edit.y);
    }
}

#[test]
fn terminal_controls_and_last_tab_fit_above_the_command_row() {
    for size in [
        Size::new(608., 416.),
        Size::new(760., 520.),
        Size::new(900., 640.),
    ] {
        for (language, run, clear, tmux) in [
            (Language::Turkish, "Çalıştır", "Temizle", "Kalıcı tmux"),
            (Language::English, "Run", "Clean", "Persistent tmux"),
        ] {
            let (mut a, mut w) = screen(size, language);
            let _ = a.suite_act(Act::Open(DialogKind::Terminal));
            for _ in 0..5 {
                let _ = a.suite_act(Act::TermNew);
            }
            for on in [false, true] {
                let _ = a.suite_act(Act::TermTmux(on));
                let last = visible(&mut w, &a, size, "6");
                let toggle = visible(&mut w, &a, size, tmux);
                let clear = visible(&mut w, &a, size, clear);
                let run = visible(&mut w, &a, size, run);
                assert!(last.x + last.width <= toggle.x && toggle.x + toggle.width <= clear.x);
                assert!(clear.y + clear.height < run.y);
            }
        }
    }
}

#[test]
fn symbols_only_report_no_matches_after_the_current_search_finishes() {
    let (mut a, mut w) = screen(Size::new(608., 416.), Language::Turkish);
    let _ = a.suite_act(Act::Open(DialogKind::Context));
    let _ = a.pro_act(Act::CtxTab(0));
    let first = a.extra.suite.sym_request.as_ref().unwrap().key;
    let empty = "Eşleşen sembol bulunamadı.";
    assert!(w.spot(&a, "Semboller aranıyor…").is_some());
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
