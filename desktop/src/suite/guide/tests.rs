use super::*;
use crate::{
    app::Doc,
    extra::Card,
    platform::Prefs,
    testing::{WINDOW, Window},
    turn::{Attempt, Phase},
};
use iced::widget::text_editor;

#[test]
fn sandbox_and_search_never_change_the_current_chat() {
    let mut a = App::new().0;
    a.tab().draft = text_editor::Content::with_text("private");
    let _ = a.slash("/guide");
    assert!(matches!(a.extra.card, Some(Card::Suite(DialogKind::Guide))));
    for (index, lesson) in LESSONS.iter().enumerate() {
        let _ = a.guide_act(Action::Lesson(index));
        for choice in 0..lesson.answers.len() {
            let _ = a.guide_act(Action::Choose(choice));
            assert_eq!(a.extra.suite.guide.choice, Some(choice));
        }
    }
    assert!(LESSONS.iter().any(|l| l.matches("kota")));
    assert!(LESSONS.iter().any(|l| l.matches("quota")));
    assert_eq!(a.tabs.len(), 1);
    assert_eq!(a.current().draft.text().trim(), "private");
    assert!(!a.current().busy);
}

#[test]
fn layout_and_mode_survive_a_restart_and_are_independent() {
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(WINDOW));
    let _ = a.slash("/simple");
    for layout in Layout::ALL {
        let _ = a.guide_act(Action::Arrange(layout));
        let pref = Prefs::parse(a.prefs.encode().as_bytes());
        assert_eq!(pref.layout, Some(layout));
        assert!(pref.simple);
    }
    assert!(a.tasks);
    let _ = a.slash("/expert");
    assert!(!a.prefs.simple);
    assert!(Prefs::parse(br#"{"layout":"unknown"}"#).layout.is_none());
}

#[test]
fn interrupted_answers_and_drafts_are_both_recoverable() {
    let mut a = App::new().0;
    let t = a.tab();
    assert!(reasons(t).is_empty());
    let mut doc = Doc::new(false, String::new());
    let mut attempt = Attempt::queued(1, 2, t.chat.connection, String::new(), None, None);
    attempt.status = Phase::Interrupted;
    doc.attempt = Some(Box::new(attempt));
    t.add_doc(doc);
    t.draft = text_editor::Content::with_text("private");
    assert_eq!(reasons(t).len(), 2);
    let id = t.id;
    let _ = a.slash("/recovery");
    let _ = a.guide_act(Action::Focus(id));
    assert_eq!(a.current().draft.text().trim(), "private");
    assert!(!a.current().busy);
    assert!(a.extra.card.is_none());
}

#[test]
fn pages_are_reachable_even_without_an_ssh_connection() {
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(WINDOW));
    let mut w = Window::new();
    for (cmd, page) in [
        ("/guide", Page::Learn),
        ("/health", Page::Health),
        ("/layout", Page::Layout),
        ("/whatsnew", Page::News),
        ("/recovery", Page::Recovery),
    ] {
        let _ = a.slash(cmd);
        assert_eq!(a.extra.suite.guide.page, page);
        assert!(w.texts(&a).iter().any(|s| s.contains(TITLE)), "{cmd}");
    }
    assert_eq!(a.prefs.read_news, EDITION);
}

#[test]
fn click_through_a_lesson_from_settings_without_sending() {
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(WINDOW));
    a.page = crate::app::Page::Settings;
    let mut w = Window::new();
    let _ = a.slash("/guide");
    w.settle_on(&mut a, "İlk sohbet");
    w.settle_on(&mut a, "Model menüsü");
    assert_eq!(a.extra.suite.guide.choice, Some(0));
    w.settle_on(&mut a, "Bana göster");
    assert_eq!(a.page, crate::app::Page::Chat);
    assert!(a.extra.card.is_none() && a.menu.is_some());
    assert!(!a.current().busy);
}

#[test]
fn health_uses_the_current_link_and_remote_runs_need_write_access() {
    assert_eq!(release("0.22.0+abc123"), release("0.22.0"));
    assert_ne!(release("0.22.0-rc.1+123"), release("0.22.0"));
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(WINDOW));
    a.far("Studio", "/tmp".into());
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.push("persistent-v1".into());
    link.version = "0.9.3".into();
    link.write = false;
    assert!(!a.can_open_runs());
    let _ = a.slash("/health");
    let texts = Window::new().texts(&a);
    assert!(texts.iter().any(|s| s.contains("0.9.3")));
    a.ssh.links.values_mut().next().unwrap().write = true;
    assert!(a.can_open_runs());
    a.tab().ssh.as_mut().unwrap().lost = true;
    assert!(!a.can_open_runs());
}

#[test]
fn delivery_practice_keeps_selection_and_search_resumes_from_disk() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.tab().draft = text_editor::Content::with_text("private");
    a.tab().draft.perform(text_editor::Action::SelectAll);
    let selection = a.current().draft.selection().unwrap();
    let _ = a.update(delivery_lesson());
    let id = a.extra.suite.guide.lesson;
    assert_eq!(LESSONS[id].command, "/recovery");
    let _ = a.guide_act(Action::Choose(0));
    let _ = a.extra_act(crate::extra::Act::Leave);
    assert_eq!(a.current().draft.selection(), Some(selection));
    assert_eq!(a.current().draft.text().trim(), "private");
    assert!(!a.current().busy);
    let mut b = App::new().0;
    b.prefs = Prefs::parse(a.prefs.encode().as_bytes());
    let _ = b.guide_home();
    assert!(b.prefs.guide.done[id]);
    assert_eq!(b.extra.suite.guide.lesson, id);
    let _ = b.guide_act(Action::Lesson(0));
    let _ = b.guide_act(Action::Choose(0));
    let _ = b.guide_act(Action::Search("SSH".into()));
    assert_eq!(b.extra.suite.guide.lesson, id);
    assert_eq!(b.extra.suite.guide.choice, None);
    let _ = b.guide_act(Action::Lesson(0));
    assert_eq!(b.extra.suite.guide.lesson, id);
    let _ = b.guide_act(Action::Search("mesaj".into()));
    let matches = results("mesaj");
    assert!(matches.len() > 1);
    let _ = b.guide_act(Action::Lesson(matches[1]));
    assert_eq!(b.extra.suite.guide.filter, "mesaj");
}

#[test]
fn upgrade_notes_exclude_seen_versions_even_after_reopening() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.prefs.read_news = "0.16.1-guide1".into();
    let _ = a.guide_page(Page::News);
    a.prefs = Prefs::parse(a.prefs.encode().as_bytes());
    let _ = a.guide_page(Page::News);
    let versions: Vec<_> = skipped(&a.prefs.guide.since).map(|v| v.0).collect();
    assert_eq!(versions, ["0.21.0", "0.18.0", "0.17.0"]);
    assert_eq!(skipped("0.21.0-guide1").count(), 0);
}

#[test]
fn a_chosen_layout_is_still_there_after_a_restart_in_a_project_without_its_own() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    let _ = a.update(Msg::Size(iced::Size::new(1800., 1000.)));
    a.tab().chat.cwd = "/project-a".into();
    let _ = a.guide_act(Action::Arrange(Layout::Agents));
    let _ = a.guide_act(Action::SaveLayout);
    a.tab().chat.cwd = "/project-b".into();
    let _ = a.guide_act(Action::Arrange(Layout::Review));
    let mut b = App::new().0;
    b.prefs = Prefs::parse(a.prefs.encode().as_bytes());
    b.tab().chat.cwd = "/project-b".into();
    let _ = b.update(Msg::Size(iced::Size::new(1800., 1000.)));
    b.restore_panel_layout();
    assert_eq!(b.prefs.layout, Some(Layout::Review));
}

#[test]
fn project_layouts_restore_only_in_the_matching_window_and_reset_independently() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    let large = iced::Size::new(1800., 1000.);
    let small = iced::Size::new(880., 650.);
    let _ = a.update(Msg::Size(large));
    a.tab().chat.cwd = "/project-a".into();
    let _ = a.guide_act(Action::Arrange(Layout::Agents));
    a.prefs.left = 375.;
    a.prefs.right = 510.;
    a.prefs.details_folded = vec!["tools".into()];
    let _ = a.guide_act(Action::First(Panel::Console));
    let _ = a.guide_act(Action::SaveLayout);
    a.prefs = Prefs::parse(a.prefs.encode().as_bytes());
    let _ = a.update(Msg::Size(small));
    assert!(!a.chat_covered() && !a.tasks);
    assert_eq!(a.panel_tools(), Panel::ALL);
    let _ = a.guide_act(Action::SaveLayout);
    let _ = a.update(Msg::Size(large));
    assert!(a.tasks);
    assert_eq!(a.prefs.left, 375.);
    assert_eq!(a.prefs.right, 510.);
    assert_eq!(a.prefs.details_folded, ["tools"]);
    assert_eq!(a.panel_tools()[0], Panel::Console);
    a.tab().chat.cwd = "/project-b".into();
    a.restore_panel_layout();
    assert_eq!(a.panel_tools(), Panel::ALL);
    a.tab().chat.cwd = "/project-a".into();
    a.restore_panel_layout();
    assert_eq!(a.panel_tools()[0], Panel::Console);
    let _ = a.guide_act(Action::ResetLayout);
    let _ = a.update(Msg::Size(small));
    let _ = a.update(Msg::Size(large));
    assert_eq!(a.panel_tools(), Panel::ALL);
    assert_eq!(a.prefs.right, 340.);
}

#[test]
fn translated_questions_and_show_queue_are_available_in_the_guide() {
    let mut a = App::new().0;
    crate::lang::choose(crate::lang::Language::English);
    assert!(LESSONS[0].matches("sample project"));
    crate::lang::choose(crate::lang::Language::Turkish);
    for _ in 0..2 {
        let _ = a.guide_act(Action::Show("/queue"));
        assert!(a.current().followups.show);
    }
}
