use super::*;
use crate::{
    app::{Doc, Popup},
    git::tests::Project,
    testing::{Window, run},
};
use iced::Size;

const LAPTOP: Size = Size::new(1366., 768.);

fn sees(a: &App, words: &str) -> bool {
    let size = Size::new(a.width, a.height);
    let texts = Window::of(size).texts(a);
    texts.iter().any(|t| t.contains(words))
}
/// Sends a message and does the work it asks for, with all that follows.
fn send(a: &mut App, msg: impl Into<Msg>) {
    let task = a.update(msg.into());
    let own = |msg: &Msg| {
        matches!(
            msg,
            Msg::Repo(_) | Msg::Worked(..) | Msg::Ssh(_) | Msg::Panel(_)
        )
    };
    run(a, task, own)
}
fn sized(a: &mut App, size: Size) {
    let _ = a.update(Msg::Size(size));
    a.left = true;
}
/// A chat that has worked in this folder, in a window of a laptop.
fn app(p: &Project) -> App {
    let mut a = p.app();
    a.prefs = Default::default();
    sized(&mut a, LAPTOP);
    a.tab().add_doc(Doc::new(true, "Düzelt".into()));
    a
}
/// The same, and nobody looks at the folder.
fn plain() -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.tab().chat.cwd = "/srv/proje".into();
    a.tab().add_doc(Doc::new(true, "Düzelt".into()));
    sized(&mut a, LAPTOP);
    a
}

#[test]
fn the_list_makes_room_for_the_changes_and_comes_back() {
    let mut a = plain();
    let _ = a.update(Act::Show(Tab::Details).into());
    assert!(a.left_width() > 0. && a.docked() && a.right_width() < 400.);
    let _ = a.update(Act::Show(Tab::Changes).into());
    assert!(a.left && a.left_width() == 0. && a.docked());
    assert!(a.right_width() > 500. && a.pane_width() >= CHAT);
    // Its key lays it over the page, and Escape takes only the list away.
    let _ = a.update(Msg::ToggleLeft);
    assert!(a.list_over() && a.left && a.left_width() == 0.);
    let _ = a.update(Msg::Escape);
    assert!(!a.list_over() && a.panel_open());
    let _ = a.update(Msg::ToggleRight);
    assert!(!a.panel_open() && a.left_width() > 0.);
    // A large window has room for all three.
    sized(&mut a, Size::new(1920., 1080.));
    let _ = a.update(Msg::ToggleRight);
    assert!(a.panel_shows(Tab::Changes) && a.left_width() > 0. && a.docked());
}
#[test]
fn a_narrow_window_lays_the_changes_over_the_chat() {
    let mut a = plain();
    a.left = false;
    let _ = a.update(Msg::Size(Size::new(800., 600.)));
    let _ = a.update(Act::Show(Tab::Changes).into());
    assert!(a.panel_open() && !a.docked() && a.right_width() == 0.);
    assert!(a.panel_width() >= 600. && a.panel_width() <= 800. - REST);
    // Whatever leads back to the chat closes it.
    let _ = a.activate();
    assert!(!a.panel_open());
}
#[test]
fn the_panel_is_drawn_to_more_than_half_and_remembers_it() {
    let mut a = plain();
    let _ = a.update(Act::Show(Tab::Changes).into());
    a.draw_panel(400.);
    assert!(a.right_width() > 0.6 * a.width && a.pane_width() >= CHAT - HANDLE);
    a.draw_panel(10.);
    assert!(a.pane_width() >= CHAT - HANDLE);
    a.draw_panel(1300.);
    assert_eq!(a.right_width(), LEAST + HANDLE);
    a.draw_panel(600.);
    let kept = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!((kept.tab, kept.beside), (Tab::Changes, 766.));
    // The details have a width of their own.
    let _ = a.update(Act::Show(Tab::Details).into());
    assert_eq!(a.right_width(), 340. + HANDLE);
    // Files of older versions know neither.
    let old = crate::platform::Prefs::parse(br#"{"right":360,"panel":"?"}"#);
    assert_eq!((old.tab, old.beside, old.right), (Tab::Details, 0., 360.));
}
#[test]
fn the_whole_page_goes_back_step_by_step() {
    let mut a = plain();
    let _ = a.update(Act::Show(Tab::Changes).into());
    let _ = a.update(Act::Turn(Vec::new()).into());
    assert!(a.panel_whole() && sees(&a, "Depo okunuyor…"));
    // The places of the lists are asked for before the page goes back.
    let back = a.update(Msg::Escape);
    for msg in Window::of(LAPTOP).carry(&a, back) {
        let _ = a.update(msg);
    }
    assert!(!a.panel_whole() && a.panel_open());
    // The details stand there again, unless somebody has closed them.
    a.ready = true;
    let _ = a.update(Msg::Escape);
    assert!(a.panel_shows(Tab::Details));
    let _ = a.update(Msg::Escape);
    assert!(a.panel_shows(Tab::Details));
    let _ = a.update(Act::Toggle(Tab::Details).into());
    let _ = a.update(Act::Show(Tab::Changes).into());
    let _ = a.update(Msg::Escape);
    assert!(!a.panel_open());
    // A request of the assistant is in front of it.
    let _ = a.update(Act::Show(Tab::Changes).into());
    let _ = a.update(Act::Turn(Vec::new()).into());
    let id = a.current().id;
    let ask = crate::worker::Request::new(id, 0, 4, "Bash".into(), r#"{"command":"ls"}"#.into());
    a.tab().pending.push(ask);
    assert!(!a.panel_whole() && a.panel_open());
}
#[test]
fn the_keys_open_and_close_a_tab_and_say_why_not() {
    let mut a = plain();
    let _ = a.perform(Do::Changes);
    assert!(a.panel_shows(Tab::Changes));
    let _ = a.perform(Do::Details);
    assert!(a.panel_shows(Tab::Details));
    let _ = a.perform(Do::Details);
    assert!(!a.panel_open());
    // From the page they lead to the chat.
    a.page = Page::Git;
    let _ = a.perform(Do::Changes);
    assert!(a.page == Page::Chat && a.panel_shows(Tab::Changes));
    let (mut a, _) = App::new();
    let _ = a.perform(Do::Changes);
    assert!(!a.panel_open() && sees(&a, "Önce klasör aç."));
}
#[test]
fn the_changes_stand_beside_the_chat() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.write("yeni.txt", "dört\n");
    let mut a = app(&p);
    send(&mut a, Act::Show(Tab::Changes));
    assert!(a.page == Page::Chat);
    for words in [
        "1 dosya değişti, 1 yeni",
        "a.txt",
        "Tüm farklar",
        "iki buçuk",
    ] {
        assert!(sees(&a, words), "{words}")
    }
    // The boxes for a commit belong to the page.
    assert!(!sees(&a, "Önce bir mesaj yaz") && !sees(&a, "seçili"));
    // A file that an answer names is opened there.
    let whole = p.dir.join("a.txt").display().to_string();
    send(&mut a, Act::File(whole));
    assert!(sees(&a, "iki buçuk") && !sees(&a, "dört") && a.page == Page::Chat);
    // What is committed meanwhile leaves, and no commit takes its place.
    p.commit("İkinci");
    send(&mut a, Act::Look);
    assert!(sees(&a, "Commit edilecek değişiklik yok.") && !sees(&a, "iki buçuk"));
    send(&mut a, Act::File("a.txt".into()));
    assert!(sees(&a, "Bu dosya son commit ile aynı."));
}
#[test]
fn a_file_waits_until_git_has_told_what_changed() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.write("yeni.txt", "dört\n");
    let mut a = app(&p);
    send(&mut a, Act::File("a.txt".into()));
    assert!(sees(&a, "iki buçuk") && !sees(&a, "dört"));
}
#[test]
fn a_folder_that_nobody_worked_in_waits_for_a_press() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = plain();
    let _ = a.update(Act::Show(Tab::Changes).into());
    let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
    a.tab().chat.cwd = p.dir.clone();
    send(&mut a, Msg::Seen);
    assert!(!a.repos.contains_key(&p.dir));
    assert!(sees(&a, "Değişiklikleri oku"));
    send(&mut a, Act::Look);
    assert!(sees(&a, "iki buçuk"));
}
#[test]
fn the_changes_of_another_computer_stand_there_too() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = p.app();
    a.prefs = Default::default();
    sized(&mut a, LAPTOP);
    a.far_from("Ofis", p.dir.clone(), false);
    send(&mut a, Act::Show(Tab::Changes));
    assert!(a.page == Page::Chat && a.repos.is_empty());
    assert!(sees(&a, "1 dosya değişti") && sees(&a, "iki buçuk"));
    p.write("a.txt", "bir\nüç\n");
    send(&mut a, Act::Look);
    assert!(a.page == Page::Chat && !sees(&a, "iki buçuk"));
}
#[test]
fn a_file_is_not_taken_for_another_one_of_the_same_name() {
    let p = Project::new();
    let both = |root: &str, inner: &str| {
        p.write("paket.json", root);
        p.write("arayuz/paket.json", inner)
    };
    both("bir\n", "bir\n");
    p.commit("İkinci");
    both("kökteki\n", "içteki\n");
    let mut a = app(&p);
    send(&mut a, Act::Show(Tab::Changes));
    send(&mut a, Act::File("paket.json".into()));
    assert!(sees(&a, "kökteki") && !sees(&a, "içteki"));
    // Only the inner one differs now.
    both("bir\n", "içteki\n");
    send(&mut a, Act::Look);
    assert_eq!(a.changed_file("paket.json"), None);
    send(&mut a, Act::File("paket.json".into()));
    assert!(sees(&a, "Bu dosya son commit ile aynı."));
    // What Git was asked about before is an old answer.
    p.write("sonra.txt", "yeni yazıldı\n");
    send(&mut a, Act::File("sonra.txt".into()));
    assert!(sees(&a, "yeni yazıldı"));
    // The project can be a part of the repository, and an assistant can write beside it.
    both("kökteki\n", "içteki\n");
    a.tab().chat.cwd = p.dir.join("arayuz");
    send(&mut a, Act::Look);
    let named = |path: &str| a.changed_file(path);
    assert_eq!(named("paket.json").as_deref(), Some("arayuz/paket.json"));
    // Git can expand the Windows temporary directory's short name.
    let top = p.git(&["rev-parse", "--show-toplevel"]);
    let root = std::path::Path::new(&top)
        .join("paket.json")
        .display()
        .to_string();
    assert_eq!(named(&root).as_deref(), Some("paket.json"));
}
#[test]
fn a_request_from_another_computer_is_in_front_of_the_panel() {
    let p = Project::shared();
    let mut a = p.app();
    a.prefs = Default::default();
    a.far_from("Ofis", p.dir.clone(), false);
    a.tab().add_doc(Doc::new(true, "Düzelt".into()));
    let _ = a.update(Msg::Size(Size::new(700., 700.)));
    let _ = a.update(Act::Show(Tab::Changes).into());
    assert!(a.panel_open() && !a.docked());
    let _ = a.far_asks();
    assert!(a.current().waiting() && !a.panel_open());
    // Whoever wants to read the changes before a yes can open them again.
    let _ = a.update(Act::Show(Tab::Changes).into());
    let _ = a.far_asks();
    assert!(a.panel_open());
    // Beside the chat the panel covers nothing.
    a.tab().pending.clear();
    let _ = a.update(Msg::Size(LAPTOP));
    let _ = a.far_asks();
    assert!(a.panel_open() && a.docked());
}
#[test]
fn escape_is_for_what_lies_in_front_of_a_request() {
    let p = Project::shared();
    let mut a = app(&p);
    let ask = |a: &mut App| {
        let ask = huddlemux_core::stream::Ask::new("Komut", r#"{"command":"ls"}"#);
        let t = a.tab();
        t.pending = vec![crate::worker::Request::of(t.id, t.turn, 1, ask, None)];
        let _ = a.update(Msg::Release);
    };
    // A field for a note stands beside the chat.
    send(&mut a, Act::Show(Tab::Changes));
    ask(&mut a);
    assert!(a.panel_shows(Tab::Changes) && a.docked() && a.notable());
    a.tab().along = crate::along::sample("Neden iki?");
    let key = a.current().along.written().next().unwrap().key;
    let _ = a.update(crate::along::Act::Change(key).into());
    assert!(a.current().noting.is_some());
    let _ = a.update(Msg::Escape);
    let t = a.current();
    assert!(t.noting.is_none() && t.pending.len() == 1 && a.panel_shows(Tab::Changes));
    // In a small window the panel covers the request.
    let _ = a.update(Msg::Size(Size::new(700., 700.)));
    let _ = a.update(Act::Show(Tab::Changes).into());
    assert!(a.panel_open() && !a.docked());
    let _ = a.update(Msg::Escape);
    assert!(!a.panel_open() && a.current().pending.len() == 1);
    assert!(!a.clear_view(), "the next one means the request");
}
#[test]
fn a_file_waits_for_another_computer_and_for_no_other_chat() {
    let p = Project::shared();
    let q = Project::new();
    for p in [&p, &q] {
        p.write("a.txt", "bir\niki buçuk\nüç\n");
        p.write("yeni.txt", "dört\n");
    }
    let mut a = app(&q);
    let near = a.current().id;
    a.far_from("Ofis", p.dir.clone(), false);
    let far = a.current().id;
    send(&mut a, Act::File("a.txt".into()));
    assert!(sees(&a, "iki buçuk") && !sees(&a, "dört"));
    // The answer never comes, and meanwhile another chat shows its own changes.
    a.tab().far = Default::default();
    let _ = a.update(Act::File("a.txt".into()).into());
    send(&mut a, Msg::Focus(near));
    assert!(a.panel_shows(Tab::Changes));
    send(&mut a, Act::Look);
    assert!(sees(&a, "iki buçuk") && sees(&a, "dört"));
    assert!(a.current().id != far);
}
#[test]
fn a_typed_command_is_not_lost_while_the_panel_looks() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = p.app();
    a.prefs = Default::default();
    sized(&mut a, LAPTOP);
    a.far_from("Ofis", p.dir.clone(), false);
    send(&mut a, Act::Show(Tab::Changes));
    // A turn there has ended, so the panel looks again.
    let look = a.far_ends();
    // The fixture requires Git on the simulated host. Cargo may be
    // installed only on the machine that built these tests.
    let typed = "/run git status";
    a.tab().draft = iced::widget::text_editor::Content::with_text(typed);
    let _ = a.update(Msg::Send);
    let t = a.current();
    assert_eq!(t.draft.text().trim_end(), typed);
    assert_eq!(t.error, "Önceki istek sürüyor. Bitince yeniden dene.");
    assert!(t.git_error.is_empty());
    let own = |msg: &Msg| matches!(msg, Msg::Worked(..) | Msg::Ssh(_));
    run(&mut a, look, own);
    send(&mut a, Msg::Send);
    let t = a.current();
    assert!(
        t.approval
            .as_ref()
            .is_some_and(|(_, request)| request.detail.contains("status")),
        "expected approval for the retried command, error: {}",
        t.error
    );
    assert!(t.draft.text().trim().is_empty());
    assert_eq!(t.error, "");
}
#[test]
fn what_opens_in_the_chat_is_not_left_under_the_panel() {
    let whole = |a: &mut App| {
        let _ = a.update(Act::Show(Tab::Changes).into());
        let _ = a.update(Act::Turn(Vec::new()).into());
        assert!(a.panel_whole())
    };
    let mut a = plain();
    whole(&mut a);
    let _ = a.update(Msg::Do(Do::Rename));
    assert!(a.naming.is_some() && !a.panel_whole() && a.panel_open());
    a.naming = None;
    whole(&mut a);
    let _ = a.update(Msg::Do(Do::Tasks));
    assert!(a.tasks_shown() && !a.panel_whole());
    // They are open and under it: the key shows them.
    whole(&mut a);
    let _ = a.update(Msg::Do(Do::Tasks));
    assert!(a.tasks_shown() && !a.panel_whole());
    let _ = a.update(Msg::Do(Do::Tasks));
    assert!(!a.tasks_shown() && a.panel_open());
    // A panel that lies over the chat covers them as well.
    let _ = a.update(Msg::Size(Size::new(700., 700.)));
    let _ = a.update(Act::Show(Tab::Changes).into());
    assert!(a.panel_open() && !a.docked());
    let _ = a.update(Msg::Do(Do::Tasks));
    assert!(a.tasks_shown() && !a.panel_open());
    // A chat without a message has its name in the list, which had stepped aside.
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.tab().chat.cwd = "/srv/proje".into();
    sized(&mut a, LAPTOP);
    whole(&mut a);
    assert!(a.current().welcome() && !a.list_over());
    let _ = a.update(Msg::Do(Do::Rename));
    assert!(a.naming.is_some() && a.list_over());
}
#[test]
fn the_page_keeps_its_place_while_the_panel_shows_the_changes() {
    use crate::git::{Call, Pane};
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.commit("Yazıyı düzelt");
    p.write("a.txt", "bir\niki buçuk\nüç\ndört\n");
    let first = p.git(&["rev-list", "--max-parents=0", "HEAD"]);
    for far in [false, true] {
        let mut a = app(&p);
        if far {
            a.far_from("Ofis", p.dir.clone(), false)
        }
        send(&mut a, Act::Show(Tab::Changes));
        let history = |a: &mut App| {
            send(a, Msg::Page(Page::Git));
            send(a, Call::Pane(Pane::Past));
            send(a, Call::Commit(first.clone()));
            assert!(sees(a, "Yazıyı düzelt") && sees(a, "b.txt"), "{far}")
        };
        history(&mut a);
        send(&mut a, Msg::Page(Page::Chat));
        assert!(a.panel_shows(Tab::Changes) && sees(&a, "dört"), "{far}");
        send(&mut a, Msg::Page(Page::Git));
        assert!(sees(&a, "Yazıyı düzelt") && sees(&a, "b.txt"), "{far}");
        assert!(!sees(&a, "dört"), "{far}");
        // Whoever asks for something else gets that, and the old place is forgotten.
        send(&mut a, Msg::Page(Page::Chat));
        send(&mut a, Call::Pane(Pane::Changes));
        assert!(a.page == Page::Git && sees(&a, "dört"), "{far}");
        send(&mut a, Call::Look);
        assert!(sees(&a, "dört") && !sees(&a, "b.txt"), "{far}");
    }
}
#[test]
fn a_request_closes_what_is_only_read_and_leaves_the_palette() {
    let mut a = plain();
    let ask = |a: &mut App, key| {
        let ask = huddlemux_core::stream::Ask::new("Komut", r#"{"command":"ls"}"#);
        let t = a.tab();
        t.busy = true;
        t.pending = vec![crate::worker::Request::of(t.id, t.turn, key, ask, None)];
        let _ = a.update(Msg::Release);
    };
    a.tab().full_code = Some((0, 0));
    assert!(a.sheet());
    ask(&mut a, 1);
    assert!(!a.sheet());
    // Whoever types in the palette is told, and no letter goes elsewhere.
    a.tab().pending.clear();
    let _ = a.perform(crate::shortcuts::Do::Palette);
    let _ = a.update(crate::palette::Move::Typed("kar".into()).into());
    a.toast = None;
    ask(&mut a, 2);
    assert!(a.palette_open() && a.palette.typed == "kar");
    assert!(sees(&a, "izin bekliyor"));
    let _ = a.update(Msg::TypeOn("g".into()));
    assert!(a.current().draft.is_empty());
}

#[test]
fn the_head_always_has_its_cross_and_a_menu_for_the_other_tabs() {
    let mut a = plain();
    let _ = a.update(Act::Show(Tab::Details).into());
    for width in [300., 340., 520.] {
        a.prefs.right = width;
        let (named, rest) = a.head_tabs(width);
        assert!(named.contains(&Tab::Details), "{named:?}");
        // Whatever comes to the tabs stands in one of the two.
        for tab in Tab::ALL.into_iter().filter(|tab| a.has_tab(*tab)) {
            assert!(named.contains(&tab) != rest.contains(&tab), "{tab:?}");
        }
        let mut w = Window::of(LAPTOP);
        let msgs = w.stops(&a);
        assert!(msgs.iter().any(|m| matches!(m, Msg::ToggleRight)));
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Msg::Popup(Some(Popup::Tabs))))
        );
    }
    a.prefs.right = 340.;
    let (named, rest) = a.head_tabs(340.);
    assert_eq!(named, [Tab::Details, Tab::Changes, Tab::Files]);
    assert!(rest.contains(&Tab::Console) && !rest.contains(&Tab::Pair));
    // The menu names them, and the one that was opened stands in the head as well.
    let _ = a.update(Msg::Popup(Some(Popup::Tabs)));
    assert!(sees(&a, crate::console::TITLE));
    let _ = a.update(Act::Show(Tab::Console).into());
    assert!(a.popup.is_none());
    let (named, rest) = a.head_tabs(a.panel_room());
    assert!(named.contains(&Tab::Console) && !rest.contains(&Tab::Console));
}

#[test]
fn the_simple_window_shows_fewer_tabs_and_no_tools() {
    let mut a = App::new().0;
    sized(&mut a, LAPTOP);
    a.tab().chat.cwd = std::env::temp_dir();
    a.tab().add_doc(Doc::new(true, "Merhaba".into()));
    a.prefs.tab = Tab::Details;
    let named = |a: &App| {
        let all = [Tab::Details, Tab::Files, Tab::Console, Tab::Team];
        all.map(|tab| a.has_tab(tab) && a.names_tab(tab))
    };
    assert_eq!(named(&a), [true; 4]);
    assert!(sees(&a, "/tools"));
    let _ = a.slash("/simple");
    assert_eq!(named(&a), [true, true, false, false]);
    assert!(!sees(&a, "/tools"));
    // What was opened with a command stays reachable.
    a.prefs.tab = Tab::Console;
    assert_eq!(named(&a), [true, true, true, false]);
}
