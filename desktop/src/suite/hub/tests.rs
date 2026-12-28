use super::*;
use crate::{lang::Language, testing::Window};
use iced::Size;

fn app(size: Size) -> (App, Window) {
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir().join("tools-hub");
    let _ = a.update(Msg::Size(size));
    (a, Window::of(size))
}
fn count(texts: &[String], label: &str) -> usize {
    texts.iter().filter(|t| t.as_str() == label).count()
}

#[test]
fn every_tool_stands_in_one_family_under_a_name_of_its_own() {
    let kinds: Vec<_> = tools().map(|tool| tool.kind).collect();
    for &kind in DialogKind::ALL {
        let wanted = usize::from(kind != DialogKind::Hub);
        assert_eq!(
            kinds.iter().filter(|k| **k == kind).count(),
            wanted,
            "{kind:?}"
        );
    }
    let mut names: Vec<_> = kinds.iter().map(|kind| kind.title()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), kinds.len());
    assert!(FAMILIES.len() <= 12);
}
#[test]
fn every_command_of_the_table_opens_its_tool() {
    for tool in tools() {
        let (mut a, _) = app(Size::new(900., 700.));
        let _ = a.slash(tool.command);
        let shown = matches!(a.extra.card, Some(Card::Suite(kind)) if kind == tool.kind);
        assert!(shown, "{}", tool.command);
    }
}
#[test]
fn the_table_is_whole_in_english() {
    crate::lang::choose(Language::English);
    // These are the same in both languages.
    let same = ["GitHub"];
    let titles = tools().map(|tool| tool.kind.title());
    let notes = tools().map(|tool| tool.note);
    let all = titles.chain(notes).chain(FAMILIES.iter().map(|f| f.title));
    let missing: Vec<_> = all.filter(|t| !same.contains(t) && say(t) == *t).collect();
    crate::lang::choose(Language::Turkish);
    assert!(missing.is_empty(), "{missing:#?}");
}
#[test]
fn the_families_fit_on_one_page_and_a_button_opens_its_tool() {
    let (mut a, mut w) = app(Size::new(1280., 900.));
    let _ = a.slash("/tools");
    let texts = w.texts(&a);
    for family in &FAMILIES {
        assert_eq!(count(&texts, family.title), 1, "{}", family.title);
        let place = w.spot(&a, family.title).unwrap();
        assert!(place.y + place.height < 900. - 60., "{}", family.title);
    }
    w.settle_on(&mut a, DialogKind::Hunks.title());
    let shown = matches!(a.extra.card, Some(Card::Suite(DialogKind::Hunks)));
    assert!(shown);
}
#[test]
fn a_dialog_offers_the_tools_that_do_something_similar() {
    let (mut a, mut w) = app(Size::new(900., 700.));
    let _ = a.slash("/hunks");
    let texts = w.texts(&a);
    // Once over the dialog and once among the others.
    assert_eq!(count(&texts, DialogKind::Hunks.title()), 2);
    assert_eq!(count(&texts, DialogKind::Pipeline.title()), 0);
    w.settle_on(&mut a, DialogKind::Checkpoints.title());
    let shown = matches!(a.extra.card, Some(Card::Suite(DialogKind::Checkpoints)));
    assert!(shown);
    // A hidden one is not offered there.
    let _ = a.suite_act(Act::Launcher(Change::Hide(DialogKind::History)));
    assert_eq!(count(&w.texts(&a), DialogKind::History.title()), 0);
}
#[test]
fn a_question_and_a_held_back_message_lead_nowhere_else() {
    let (mut a, _) = app(Size::new(900., 700.));
    let c = crate::theme::colors(&a.theme().unwrap());
    let _ = a.slash("/secrets");
    let title = DialogKind::Secrets.title();
    assert!(a.tool_family(title, c).is_some());
    assert!(a.tool_family("Emin misin?", c).is_none());
    a.tab().draft = iced::widget::text_editor::Content::with_text("host: my-box.tail99999.ts.net");
    assert!(a.suite_check_secrets(crate::suite::SendRoute::Send));
    assert!(a.tool_family(title, c).is_none());
}
#[test]
fn a_tool_is_found_by_the_name_it_had_before() {
    for (before, kind) in [
        ("ghost workspace", DialogKind::Ghost),
        ("x-ray", DialogKind::Xray),
        ("zaman makinesi", DialogKind::History),
        ("orkestratör", DialogKind::Pipeline),
        ("gece modu", DialogKind::Sprint),
        ("cerrahi", DialogKind::Prune),
        ("checkpoint", DialogKind::Checkpoints),
        ("fleet", DialogKind::Fleet),
        ("sandbox", DialogKind::Intel),
    ] {
        let found: Vec<_> = found(before).iter().map(|tool| tool.kind).collect();
        assert!(found.contains(&kind), "{before}: {found:?}");
    }
}
