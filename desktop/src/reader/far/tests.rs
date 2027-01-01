use super::*;
use crate::{
    git::tests::Project,
    palette::{Level, Move},
    panel::{self, Tab as Side},
    shortcuts::Do,
    testing::{Window, run},
};
use iced::{Size, widget::text_editor::Action, widget::text_editor::Edit};

fn send(a: &mut App, msg: impl Into<Msg>) {
    let task = a.update(msg.into());
    run(a, task, |msg| matches!(msg, Msg::Reader(_)))
}
fn sees(a: &App, words: &str) -> bool {
    let texts = Window::of(Size::new(a.width, a.height)).texts(a);
    texts.iter().any(|t| t.contains(words))
}
/// A chat on another computer, whose project is this folder.
fn app(p: &Project) -> App {
    p.write("src/ana.rs", "fn ana() {\n    yaz(\"merhaba\");\n}\n");
    p.write("src/iç/derin.rs", "// en derinde\n");
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    // The host registers a canonical root even though Git prints the
    // shorter form of the same Windows path in the worktree list.
    a.far("Ofis", p.dir.canonicalize().unwrap());
    let _ = a.update(Msg::Size(Size::new(1366., 768.)));
    a
}

#[test]
fn the_tree_and_a_file_of_another_computer_look_as_here() {
    let p = Project::new();
    let mut a = app(&p);
    send(&mut a, panel::Act::Show(Side::Files));
    assert!(sees(&a, "magaza") && sees(&a, "src") && !sees(&a, "ana.rs"));
    send(&mut a, Act::Fold("src/".into()));
    assert!(sees(&a, "ana.rs"));
    send(&mut a, Act::Open("src/ana.rs".into()));
    assert!(sees(&a, "yaz(\"merhaba\");") && sees(&a, "3 satır"));
    // Read again only when somebody wrote to it.
    p.write("src/ana.rs", "fn ana() {\n    selam();\n}\n// yeni\n");
    p.write("src/yeni.rs", "\n");
    send(&mut a, Act::Look);
    assert!(sees(&a, "selam();") && sees(&a, "4 satır"));
    send(&mut a, Act::Close);
    assert!(sees(&a, "yeni.rs"));
    assert_eq!(a.whole_path("src/a.rs"), "/home/deniz/magaza/src/a.rs");
}
#[test]
fn a_file_there_is_found_and_named_in_a_message() {
    let p = Project::new();
    let mut a = app(&p);
    send(&mut a, Msg::Do(Do::OpenFile));
    assert!(a.palette_open() && a.palette.level == Level::Files);
    send(&mut a, Move::Typed("derin".into()));
    assert_eq!(a.palette.items[0].id, "src/iç/derin.rs");
    send(&mut a, Move::Enter);
    assert!(a.panel_shows(Side::Files) && sees(&a, "// en derinde"));
    a.files = Default::default();
    let typed = Action::Edit(Edit::Paste(Arc::new("Şuna bak: @der".into())));
    send(&mut a, Msg::Edit(typed));
    assert!(a.picker().is_some());
    let _ = a.update(Msg::MenuEnter);
    let _ = a.update(Msg::Send);
    assert_eq!(a.current().draft.text(), "Şuna bak: @src/iç/derin.rs ");
}
#[test]
fn a_connection_that_is_gone_leaves_what_was_read() {
    let p = Project::new();
    let mut a = app(&p);
    send(&mut a, panel::Act::Show(Side::Files));
    a.ssh_link().unwrap().pipe.close();
    send(&mut a, Act::Look);
    assert!(sees(&a, "src"), "the tree stays");
    send(&mut a, Act::Open("src/ana.rs".into()));
    assert!(sees(&a, "Önce bağlan."));
    a.files = Default::default();
    send(&mut a, Act::Look);
    assert!(sees(&a, "Önce bağlan.") && !sees(&a, "src"));
}
#[test]
fn a_long_file_comes_in_pieces_and_stops_when_nobody_wants_it() {
    let p = Project::new();
    p.write("uzun.txt", &"satır\n".repeat(60_000));
    let a = app(&p);
    let link = a.ssh_link().unwrap();
    let read = |stop: bool| {
        let stop = AtomicBool::new(stop);
        page(&link.pipe, &link.root, "uzun.txt", None, &stop)
    };
    let Page { body, .. } = read(false).expect("read cancelled").expect("remote file");
    let load::Body::Text(text) = body else {
        panic!("{body:?}")
    };
    assert_eq!(text.lines.lines(), 60_000);
    assert!(read(true).is_none());
    let gone = page(
        &link.pipe,
        &link.root,
        "yok.txt",
        None,
        &AtomicBool::new(false),
    );
    assert!(gone.unwrap().unwrap_err().contains("bulunamadı"));
}
#[test]
fn a_strange_list_is_not_taken() {
    let known: Listed = ("1-1".into(), Arc::new(Files::default()));
    let odd = [
        json!({"stamp":"2-1","all":"0 ../gizli"}),
        json!({"stamp":"../x","all":"0 a"}),
        json!({"stamp":"2-1","came":"0 a","went":"0 yok"}),
        json!({"stamp":"2-1","same":true}),
        json!({}),
    ];
    for told in odd {
        assert!(heard(&told, Some(&known)).is_none(), "{told}")
    }
    let since = json!({"stamp":"2-1","came":"0 a","went":""});
    assert_eq!(heard(&since, Some(&known)).unwrap().1.paths, ["a"]);
}
