use super::*;
use crate::{extra::Card, lang::Language, testing::Window};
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
    let places = Place::ALL.into_iter();
    let all = all.chain(places.flat_map(|place| [place.told()[1], place.told()[2]]));
    let missing: Vec<_> = all.filter(|t| !same.contains(t) && say(t) == *t).collect();
    crate::lang::choose(Language::Turkish);
    assert!(missing.is_empty(), "{missing:#?}");
}
#[test]
fn a_line_of_the_first_page_opens_its_tool() {
    let (mut a, mut w) = app(Size::new(1280., 900.));
    let _ = a.slash("/tools");
    let texts = w.texts(&a);
    for family in &FAMILIES {
        // Once in the column and once over its tools.
        assert_eq!(count(&texts, family.title), 2, "{}", family.title);
    }
    for tool in tools() {
        assert_eq!(count(&texts, tool.note), 1, "{:?}", tool.kind);
    }
    w.settle_on(&mut a, FAMILIES[0].tools[0].kind.title());
    let kind = FAMILIES[0].tools[0].kind;
    assert!(matches!(a.extra.card, Some(Card::Suite(shown)) if shown == kind));
}
#[test]
fn what_moved_is_found_and_leads_to_its_place() {
    use crate::panel::Tab;
    let (mut a, mut w) = app(Size::new(1280., 900.));
    // A second chat, or nothing can stand beside this one.
    let mut other = crate::app::Tab::new(77, a.current().chat.clone(), "Başka".into());
    other
        .docs
        .push(crate::app::Doc::new(true, "Merhaba".into()));
    a.tabs.push(other);
    for (command, tab) in [
        ("/files", Some(Tab::Files)),
        ("/term", Some(Tab::Console)),
        ("/split", Some(Tab::Pair)),
        ("/hunks", None),
    ] {
        let _ = a.slash("/tools");
        let _ = a.suite_act(Act::FilterTools(command.into()));
        let place = Place::ALL
            .into_iter()
            .find(|place| place.told()[3].starts_with(command))
            .unwrap();
        w.settle_on(&mut a, place.told()[1]);
        assert!(a.extra.card.is_none(), "{command}");
        assert!(a.extra.suite.hub_filter.is_empty());
        a.right = false;
        let _ = a.slash(command);
        assert!(a.extra.card.is_none(), "{command}");
        match tab {
            Some(tab) => assert!(a.panel_shows(tab), "{command}"),
            None => assert_eq!(a.page, crate::app::Page::Git),
        }
    }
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
