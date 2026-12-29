use super::*;
use crate::{
    app::Page as Side,
    git::tests::Project,
    palette::Move,
    shortcuts::Do,
    testing::{Window, run},
};
use iced::Size;

fn sees(a: &App, words: &str) -> bool {
    let texts = Window::of(Size::new(a.width, a.height)).texts(a);
    texts.iter().any(|t| t.contains(words))
}
fn send(a: &mut App, msg: impl Into<Msg>) {
    let task = a.update(msg.into());
    let own = |msg: &Msg| matches!(msg, Msg::Reader(_) | Msg::Files(..) | Msg::Repo(_));
    run(a, task, own)
}
/// A project with some files, in a window that shows a tree or a file at a time.
fn app(p: &Project) -> App {
    for (name, text) in [
        ("src/ana.rs", "fn ana() {\n    yaz(\"merhaba\");\n}\n"),
        ("src/iç/derin.rs", "// en derinde\n"),
        ("OKU.md", "# Kargo\n\nBir **liste** tutar.\n"),
    ] {
        let path = p.dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap()
    }
    let mut a = p.app();
    a.prefs = Default::default();
    a.tab().add_doc(Doc::new(true, "Düzelt".into()));
    let _ = a.update(Msg::Size(Size::new(1366., 768.)));
    a
}
fn show(a: &mut App) {
    send(a, panel::Act::Show(Tab::Files))
}

#[test]
fn the_tree_shows_the_project_and_a_press_opens_a_file() {
    let p = Project::new();
    let mut a = app(&p);
    show(&mut a);
    assert!(sees(&a, "OKU.md") && sees(&a, "src") && !sees(&a, "ana.rs"));
    send(&mut a, Act::Fold("src/".into()));
    assert!(sees(&a, "ana.rs") && !sees(&a, "derin.rs"));
    let mut w = Window::of(Size::new(a.width, a.height));
    w.texts(&a);
    let pressed = w.clicked(&a, "ana.rs");
    let [msg] = &pressed[..] else {
        panic!("{pressed:?}")
    };
    send(&mut a, msg.clone());
    assert!(a.page == Side::Chat && sees(&a, "yaz(\"merhaba\");") && sees(&a, "3 satır"));
    // There is room for only one of the two.
    assert!(!sees(&a, "OKU.md"));
    send(&mut a, Act::Close);
    assert!(sees(&a, "OKU.md") && !sees(&a, "yaz("));
    // Over the whole page there is for both.
    send(&mut a, Act::Open("src/iç/derin.rs".into()));
    send(&mut a, panel::Act::Turn(Vec::new()));
    assert!(sees(&a, "// en derinde") && sees(&a, "OKU.md") && sees(&a, "derin.rs"));
}
#[test]
fn the_palette_finds_a_file_as_a_mention_does() {
    let p = Project::new();
    let mut a = app(&p);
    send(&mut a, Msg::Do(Do::OpenFile));
    assert!(a.palette_open() && a.palette.level == Level::Files);
    let names = |a: &App| -> Vec<String> { a.palette.items.iter().map(|i| i.id.clone()).collect() };
    assert!(names(&a).contains(&"OKU.md".to_owned()));
    assert!(!names(&a).iter().any(|name| tree::folder(name)));
    send(&mut a, Move::Typed("derin".into()));
    assert_eq!(names(&a), ["src/iç/derin.rs"]);
    assert_eq!(a.palette.items[0].note, "src/iç");
    send(&mut a, Move::Enter);
    assert!(!a.palette_open() && a.panel_shows(Tab::Files) && sees(&a, "// en derinde"));
    // The last one stands on top the next time.
    send(&mut a, Move::Open(Level::Files, String::new()));
    let first = &a.palette.items[0];
    assert_eq!(
        (first.head, &*first.id),
        ("Son açılanlar", "src/iç/derin.rs")
    );
}
#[test]
fn chosen_lines_go_into_the_message_with_their_place() {
    let p = Project::new();
    let mut a = app(&p);
    send(&mut a, Act::Open("src/ana.rs".into()));
    let lines = Chosen {
        from: 1,
        to: 2,
        text: "fn ana() {\n    yaz(\"merhaba\");".into(),
    };
    send(&mut a, Act::Quoted(Some(lines)));
    let text = "`src/ana.rs:1-2`\n```rs\nfn ana() {\n    yaz(\"merhaba\");\n```\n";
    assert_eq!(a.current().draft.text().trim_end(), text.trim_end());
    // Without any the assistant is told which file it is.
    a.tab().draft = Default::default();
    a.tab().chat.connection = huddlemux_core::connection::Connection::Claude;
    send(&mut a, Act::Quoted(None));
    assert_eq!(a.current().draft.text().trim_end(), "@src/ana.rs");
}
#[test]
fn markdown_is_a_page_to_read_until_its_source_is_wanted() {
    let p = Project::new();
    let mut a = app(&p);
    send(&mut a, Act::Open("OKU.md".into()));
    // Only the lines of a file tell the window what they say.
    assert!(!sees(&a, "**liste**") && a.reads().unwrap().prose.is_some());
    send(&mut a, Act::Source);
    assert!(sees(&a, "**liste**"));
}
#[test]
fn a_file_that_was_written_to_is_read_again() {
    let p = Project::new();
    let mut a = app(&p);
    send(&mut a, Act::Open("src/ana.rs".into()));
    assert!(a.reader_pulse().is_none(), "nobody works");
    a.tab().busy = true;
    assert_eq!(a.reader_pulse(), Some(LIVE));
    p.write("src/ana.rs", "fn ana() {\n    selam();\n}\n// yeni\n");
    send(&mut a, Act::Pulse);
    assert!(sees(&a, "selam();") && sees(&a, "4 satır"));
    std::fs::remove_file(p.dir.join("src/ana.rs")).unwrap();
    send(&mut a, Act::Pulse);
    assert!(sees(&a, load::GONE));
}
#[test]
fn another_computer_and_no_folder_are_told() {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    let _ = a.update(Msg::Do(Do::OpenFile));
    assert!(!a.palette_open() && sees(&a, "Önce klasör aç."));
    // An older one there cannot tell its files, but it has its plain list.
    a.far_from("Ofis", "/home/deniz/magaza".into(), true);
    let _ = a.update(Msg::Size(Size::new(1366., 768.)));
    show(&mut a);
    assert!(sees(&a, "Dosyalar burada açılamıyor"));
    let _ = a.update(Msg::Do(Do::OpenFile));
    assert!(!a.palette_open());
}
#[test]
fn every_project_keeps_its_own_file() {
    let (p, q) = (Project::new(), Project::new());
    let mut a = app(&p);
    send(&mut a, Act::Open("src/ana.rs".into()));
    q.write("b.txt", "öbür proje\n");
    let first = a.current().id;
    let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
    a.tab().chat.cwd = q.dir.clone();
    send(&mut a, Msg::Seen);
    assert!(sees(&a, "b.txt") && !sees(&a, "yaz("));
    send(&mut a, Msg::Focus(first));
    assert!(sees(&a, "yaz(\"merhaba\");"));
}
/// The place of a button in the head of the open file. Its sign is no text.
fn button(a: &App, own: fn(&Msg) -> bool) -> iced::Point {
    use iced::{Event, Point, mouse};
    let mut w = Window::of(Size::new(a.width, a.height));
    let head = w.spot(a, " satır").expect("the head").center();
    let mut row = (head.x as u32..a.width as u32).step_by(8);
    let answers = |x| {
        let at = Point::new(x as f32, head.y);
        let over = mouse::Cursor::Available(at);
        let left = mouse::Button::Left;
        let down = Event::Mouse(mouse::Event::ButtonPressed(left));
        let up = Event::Mouse(mouse::Event::ButtonReleased(left));
        w.send(a, &down, over);
        w.send(a, &up, over).iter().any(own).then_some(at)
    };
    row.find_map(answers).expect("the button")
}
#[test]
fn the_changes_of_the_open_file_are_a_press_away() {
    let p = Project::new();
    p.write("alt/b.txt", "bir\niki buçuk\nüç\n");
    p.write("b.txt", "başka\n");
    let mut a = app(&p);
    // The project is only a part of the repository.
    a.tab().chat.cwd = p.dir.join("alt");
    send(&mut a, Act::Open("b.txt".into()));
    let task = a.look_here();
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    let at = button(&a, |msg| matches!(msg, Msg::Panel(_)));
    let mut w = Window::of(Size::new(a.width, a.height));
    w.texts(&a);
    let over = iced::mouse::Cursor::Available(at);
    let left = iced::mouse::Button::Left;
    let events = [
        iced::mouse::Event::ButtonPressed(left),
        iced::mouse::Event::ButtonReleased(left),
    ];
    let said = events.map(|e| w.send(&a, &iced::Event::Mouse(e), over));
    for msg in said.into_iter().flatten() {
        send(&mut a, msg)
    }
    assert!(a.panel_shows(Tab::Changes) && sees(&a, "iki buçuk") && !sees(&a, "başka"));
}
#[test]
fn a_press_on_the_button_takes_the_lines_that_were_chosen() {
    use iced::{Event, Point, mouse};
    let p = Project::new();
    let mut a = app(&p);
    a.tab().chat.connection = huddlemux_core::connection::Connection::Claude;
    send(&mut a, Act::Open("src/ana.rs".into()));
    let mut w = Window::of(Size::new(a.width, a.height));
    let mut mouse = |a: &App, event: mouse::Event, at: Point| {
        w.texts(a);
        w.send(a, &Event::Mouse(event), mouse::Cursor::Available(at))
    };
    let (down, up) = (
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    );
    let mut seen = Window::of(Size::new(a.width, a.height));
    let button = button(&a, |msg| matches!(msg, Msg::Reader(Act::Quote)));
    let lines = seen.spot(&a, "yaz(").unwrap().position();
    let (from, to) = (
        lines + iced::Vector::new(2., 6.),
        lines + iced::Vector::new(90., 26.),
    );
    mouse(&a, down, from);
    mouse(&a, mouse::Event::CursorMoved { position: to }, to);
    mouse(&a, up, to);
    mouse(&a, down, button);
    let said = mouse(&a, up, button);
    let task = a.update(said.into_iter().next().unwrap());
    for msg in w.carry(&a, task) {
        send(&mut a, msg)
    }
    let draft = a.current().draft.text();
    assert!(draft.starts_with("`src/ana.rs:1-2`"), "{draft}");
}
