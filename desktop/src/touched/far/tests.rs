use super::*;
use crate::{
    git::tests::Project,
    ssh::stub::far_home,
    testing::{Window, run},
};
use huddlemux_core::{
    connection::Connection,
    git::snapshot::Store,
    turns::{Shelf, Watch},
};
use std::{fs, sync::Arc};

/// A turn that runs over there in this folder, as the program there keeps it.
fn ran(p: &Project, session: &str, work: impl FnOnce()) -> Turn {
    let home = far_home(&p.dir);
    let store = Store::open(&home.join("kayıt")).map(Arc::new);
    let watch = Watch::with(Shelf::of(&home), store, &p.dir).unwrap();
    work();
    watch.end("claude", session).0
}
fn app(p: &Project) -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.left = false;
    a.far("Ofis", p.dir.clone());
    a
}
/// All that follows from the end of a turn, or from a press.
fn follow(a: &mut App, task: Task<Msg>) {
    run(a, task, |m| matches!(m, Msg::Touched(_)))
}
fn act(a: &mut App, act: Act) {
    let task = a.touched_act(act);
    follow(a, task)
}
fn sees(a: &App, what: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(what))
}
/// A turn of the open chat whose end names what it changed.
fn turn(a: &mut App, p: &Project, work: impl FnOnce()) -> At {
    let t = a.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Teslim edilenleri gizle".into(), None);
    let at = At {
        tab: t.id,
        turn: t.turn,
    };
    let id = ran(p, "s-1", work).id;
    let end = a.far_tells_of(false, json!({"turn":id,"changed":2}));
    follow(a, end);
    at
}
fn two(p: &Project) {
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.write("yeni.txt", "merhaba\n")
}

#[test]
fn the_card_of_another_computer_works_as_here() {
    let p = Project::new();
    let mut a = app(&p);
    let was = fs::read_to_string(p.dir.join("a.txt")).unwrap();
    let at = turn(&mut a, &p, || two(&p));
    for what in [
        "2 dosya değişti",
        "a.txt",
        "yeni.txt",
        "Geri al",
        "Farkı aç",
    ] {
        assert!(sees(&a, what), "{what}")
    }
    act(&mut a, Act::Show(at, "a.txt".into()));
    assert!(sees(&a, "iki buçuk") && sees(&a, "Bu turda 2 dosya değişti"));
    act(&mut a, Act::Close);
    // One file goes back, then all, and all of it comes again.
    act(&mut a, Act::Undo(at, Some("yeni.txt".into())));
    assert!(sees(&a, "yeni.txt silinsin mi?") && p.dir.join("yeni.txt").exists());
    act(&mut a, Act::Answer(true));
    assert!(!p.dir.join("yeni.txt").exists() && sees(&a, "1 dosya geri alındı"));
    act(&mut a, Act::Undo(at, None));
    act(&mut a, Act::Answer(true));
    let text = |name: &str| fs::read_to_string(p.dir.join(name)).unwrap();
    assert!(text("a.txt") == was && sees(&a, "Yeniden uygula"));
    act(&mut a, Act::Redo(at, None));
    act(&mut a, Act::Answer(true));
    assert_eq!(
        (&*text("yeni.txt"), sees(&a, "2 dosya değişti")),
        ("merhaba\n", true)
    );
}
#[test]
fn nothing_goes_back_there_while_it_works_or_without_the_right() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, &p, || two(&p));
    a.tab().busy = true;
    act(&mut a, Act::Undo(at, None));
    assert!(a.current().restore.is_none());
    a.tab().busy = false;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().write = false;
    assert!(!sees(&a, "Geri al") && sees(&a, "Farkı aç"));
    act(&mut a, Act::Undo(at, None));
    assert!(a.current().restore.is_none() && sees(&a, "yazmayı aç"));
    // The question of a connection that is gone says so.
    a.ssh.links.get_mut(&space).unwrap().write = true;
    act(&mut a, Act::Undo(at, None));
    a.ssh_link().unwrap().pipe.close();
    act(&mut a, Act::Answer(true));
    assert!(sees(&a, "Bağlantı kesildi") && p.dir.join("yeni.txt").exists());
}
#[test]
fn a_file_that_changed_there_since_stays() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, &p, || two(&p));
    p.write("yeni.txt", "kullanıcı\n");
    act(&mut a, Act::Undo(at, None));
    assert!(sees(&a, "1 dosya aynı kalacak: yeni.txt"));
    act(&mut a, Act::Answer(true));
    assert_eq!(
        fs::read_to_string(p.dir.join("yeni.txt")).unwrap(),
        "kullanıcı\n"
    );
}
/// A chat from the log, with one answer for each of these times.
fn from_the_log(t: &mut Tab, times: &[(i64, i64)]) {
    t.chat.connection = Connection::Claude;
    t.chat.id = Some("s-1".into());
    for (from, to) in times {
        let id = crate::turn::past();
        let mut a = Attempt::queued(id, id, Connection::Claude, String::new(), Some(*from), None);
        a.ended = Some(*to);
        t.add_doc(crate::app::Doc::new(true, "Sor".into()));
        let mut answer = crate::app::Doc::new(false, "Yaptım.".into());
        answer.attempt = Some(Box::new(a));
        t.add_doc(answer)
    }
}
#[test]
fn a_chat_that_is_opened_again_knows_its_files() {
    let p = Project::new();
    let mut a = app(&p);
    let turn = ran(&p, "s-1", || two(&p));
    ran(&p, "baska", || p.write("baska.txt", "x\n"));
    // Reading another session can take longer than the clock tolerance.
    // The two times in this transcript belong to the original session.
    from_the_log(
        a.tab(),
        &[
            (turn.began - 900, turn.began - 800),
            (turn.began, turn.ended),
        ],
    );
    let known = a.finds_turns(a.current().id);
    follow(&mut a, known);
    let ids = a.current().docs.iter().filter_map(|d| d.attempt.as_ref());
    let ids: Vec<_> = ids
        .map(|a| a.touched.as_ref().map(|t| t.id.clone()))
        .collect();
    assert_eq!(ids, [None, Some(turn.id)]);
    assert!(sees(&a, "2 dosya değişti") && sees(&a, "Geri al"));
}
#[test]
fn a_chat_of_this_computer_knows_them_too() {
    let p = Project::new();
    let mut a = p.app();
    a.records = crate::touched::Records::at(&p.base.join("kayıt"));
    let chat = &mut a.tab().chat;
    (chat.connection, chat.id) = (Connection::Claude, Some("s-1".into()));
    let mut watch = crate::touched::Watch::begin(&a.records, &a.current().chat).unwrap();
    two(&p);
    watch.end();
    let _ = watch.compare(&a.current().chat);
    let now = huddlemux_core::time::now();
    from_the_log(a.tab(), &[(now, now)]);
    let known = a.finds_turns(a.current().id);
    follow(&mut a, known);
    let at = At {
        tab: a.current().id,
        turn: a.current().docs[1].attempt.as_ref().unwrap().id,
    };
    act(&mut a, Act::Undo(at, Some("yeni.txt".into())));
    act(&mut a, Act::Answer(true));
    assert!(!p.dir.join("yeni.txt").exists() && sees(&a, "1 dosya geri alındı"));
}
#[test]
fn two_short_turns_are_told_apart() {
    let turn = |id: &str, began, ended| Turn {
        id: id.into(),
        began,
        ended,
        ..Turn::default()
    };
    let turns = [turn("a", 100, 103), turn("b", 104, 106)];
    let mut a = Attempt::queued(1, 1, Connection::Claude, String::new(), Some(103), None);
    a.ended = Some(106);
    assert_eq!(belongs(&turns, &a, 103), Some(1));
    assert_eq!(belongs(&turns, &a, 99), Some(0));
    assert_eq!(belongs(&turns, &a, 200), None);
}
#[test]
fn records_without_an_answer_of_their_own_belong_to_the_one_before() {
    let turn = |id: &str, began, ended| Turn {
        id: id.into(),
        dir: "/proje".into(),
        files: vec![huddlemux_core::git::snapshot::FileChange {
            kind: huddlemux_core::git::snapshot::Kind::Created,
            path: format!("{id}.txt"),
            from: None,
            added: Some(1),
            removed: Some(0),
        }],
        kept: true,
        began,
        ended,
        ..Turn::default()
    };
    let (mut a, _) = App::new();
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    // The third one is the second half of an answer that a message came into.
    from_the_log(t, &[(100, 110), (200, 215), (216, 230)]);
    for d in t.docs.iter_mut().filter_map(|d| d.attempt.as_deref_mut()) {
        d.step(&huddlemux_core::stream::Tool {
            id: "1".into(),
            kind: "execute".into(),
            detail: "make".into(),
            status: "completed".into(),
            ..Default::default()
        })
    }
    let all = || {
        vec![
            turn("a", 100, 110),
            // The assistant went on by itself.
            turn("b", 150, 160),
            turn("c", 200, 230),
        ]
    };
    t.turns_found(all(), &Kept::Shelf, None);
    // Another look finds nothing new.
    t.turns_found(all(), &Kept::Shelf, None);
    let since = |t: &Tab, from| {
        let later = t.since(from, Path::new("/proje"));
        let ids: Vec<_> = later.turns.into_iter().map(|turn| turn.id).collect();
        (ids.join(" "), later.missing)
    };
    assert_eq!(since(t, 0), ("a b c".into(), 0));
    assert_eq!(since(t, 2), ("c".into(), 0));
    assert_eq!(since(t, 4), (String::new(), 0));
}
