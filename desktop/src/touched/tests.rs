use super::*;
use crate::{
    app::Popup,
    git::tests::Project,
    panel,
    testing::{Window, run},
    worker::{Handle, Output, Request, Wire},
};
use huddlemux_core::connection::Connection;
use iced::keyboard::{Modifiers, key::Named};
use std::fs;

/// An app with one chat in this folder. Its records lie beside the project.
fn app(p: &Project) -> App {
    let mut a = p.app();
    a.records = Records::at(&p.base.join("kayıt"));
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.worker = Some(Handle::idle().0);
    a
}
/// A turn in which this happens in the folder, as the worker tells about it.
fn turn(a: &mut App, work: impl FnOnce()) -> At {
    let records = a.records.clone();
    let t = a.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Teslim edilenleri gizle".into(), None);
    let at = At {
        tab: t.id,
        turn: t.turn,
    };
    let mut watch = Watch::begin(&records, &t.chat).unwrap();
    work();
    watch.end();
    let who = t.chat.clone();
    let chat = Box::new(who.clone());
    tell(a, at, Output::Done(chat, Ok(())));
    tell(a, at, Output::Touched(Box::new(watch.compare(&who))));
    at
}
fn tell(a: &mut App, at: At, value: Output) {
    let _ = a.update(Msg::Wire(Wire {
        #[cfg(feature = "visual-test")]
        arrived: std::time::Instant::now(),
        id: at.tab,
        turn: at.turn,
        value,
    }));
}
/// Does what is asked and all that follows from it here.
fn act(a: &mut App, act: Act) {
    let task = a.touched_act(act);
    run(a, task, |m| matches!(m, Msg::Touched(_)))
}
fn texts(a: &App) -> Vec<String> {
    Window::new().texts(a)
}
fn sees(a: &App, what: &str) -> bool {
    texts(a).iter().any(|t| t == what)
}
fn holds(a: &App, what: &str) -> bool {
    texts(a).iter().any(|t| t.contains(what))
}
fn press(a: &App, title: &str) -> Vec<Act> {
    let mut w = Window::new();
    w.texts(a);
    let said = w.clicked(a, title).into_iter();
    said.filter_map(|m| match m {
        Msg::Touched(act) => Some(act),
        _ => None,
    })
    .collect()
}
/// Changes one file, deletes one and writes a new one.
fn three(p: &Project) {
    p.write("a.txt", "bir\niki buçuk\nüç\ndört\n");
    fs::remove_file(p.dir.join("alt/b.txt")).unwrap();
    p.write("yeni dosya.txt", "merhaba\n")
}

#[test]
fn a_turn_names_the_files_it_left_different() {
    let p = Project::new();
    let mut a = app(&p);
    p.write("a.txt", "bir\niki\nüç\nbenim satırım\n");
    turn(&mut a, || {
        p.write("a.txt", "bir\nüç\nbenim satırım\n");
        p.write("yeni.txt", "bir\niki\n")
    });
    // What was different before the turn is not part of it.
    let files = a.tab().turn(1).unwrap().touched.as_ref().unwrap();
    let rows: Vec<_> = files.files.iter().collect();
    let line = |f: &FileChange| (f.path.clone(), f.added, f.removed);
    assert_eq!(line(rows[0]), ("a.txt".into(), Some(0), Some(1)));
    assert_eq!(line(rows[1]), ("yeni.txt".into(), Some(2), Some(0)));
    for what in [
        "2 dosya değişti",
        "a.txt",
        "yeni.txt",
        "Geri al",
        "Farkı aç",
    ] {
        assert!(sees(&a, what), "{what}")
    }
}

#[test]
fn a_turn_without_changes_says_nothing() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || {});
    let touched = a.touched_at(at).unwrap();
    assert!(touched.kept.is_none() && touched.unknown.is_none());
    assert!(!holds(&a, "değişti") && !sees(&a, "Geri al"));
}

#[test]
fn a_folder_without_a_repository_has_a_reason() {
    let p = Project::bare();
    let mut a = app(&p);
    let at = turn(&mut a, || p.write("yeni.txt", "bir\n"));
    let why = a.touched_at(at).unwrap().unknown.clone().unwrap();
    assert_eq!(why, BARE);
    assert!(!holds(&a, "değişti"));
    // The menu of the answer tells it, the chat does not.
    let last = a.current().docs.len() - 1;
    let _ = a.update(Msg::Popup(Some(Popup::Message(last))));
    assert!(sees(&a, &why) && sees(&a, "Git sayfasını aç"));
}

#[test]
fn a_direct_api_is_not_recorded() {
    let p = Project::new();
    let mut a = app(&p);
    a.tab().chat.connection = Connection::OpenAI;
    assert!(Watch::begin(&a.records, &a.current().chat).is_none());
}

#[test]
fn a_long_list_opens_and_folds() {
    let p = Project::new();
    let mut a = app(&p);
    let write = |range: std::ops::Range<u32>| {
        for n in range {
            p.write(&format!("çok/{n:02}.txt"), "x\n")
        }
    };
    turn(&mut a, || write(0..6));
    // A sixth row takes the place of the line that would hide it.
    assert!(sees(&a, "05.txt") && !holds(&a, "dosya daha"));
    let at = turn(&mut a, || write(10..18));
    assert!(sees(&a, "14.txt") && !sees(&a, "15.txt"));
    let whole = press(&a, "3 dosya daha").remove(0);
    assert!(matches!(whole, Act::Whole(of) if of == at));
    act(&mut a, whole);
    assert!(sees(&a, "17.txt") && sees(&a, "Daha az göster"));
}

#[test]
fn what_was_deleted_is_not_behind_the_fold() {
    let p = Project::new();
    let name = |n: u32| format!("çok/{n:02}.txt");
    for n in 0..9 {
        p.write(&name(n), "x\n")
    }
    p.write("logo.png", "\0bir");
    let mut a = app(&p);
    turn(&mut a, || {
        for n in 0..7 {
            p.write(&name(n), "y\n")
        }
        for n in 7..9 {
            fs::remove_file(p.dir.join(name(n))).unwrap()
        }
        p.write("logo.png", "\0iki");
    });
    let rows = |a: &App| {
        let all = texts(a);
        let rows = all
            .iter()
            .filter(|t| t.ends_with(".txt") || t.ends_with(".png"));
        rows.cloned().collect::<Vec<_>>()
    };
    // In the order of all files, with the deleted ones among them.
    let first = ["logo.png", "00.txt", "01.txt", "07.txt", "08.txt"];
    let mut shown = rows(&a);
    shown.sort();
    let mut first = first.map(String::from);
    first.sort();
    assert_eq!(shown, first);
    assert!(sees(&a, "5 dosya daha") && !holds(&a, " silindi"));
    assert!(sees(&a, "Görsel değişti"), "a row without numbers says why");
    // More than there is room for are counted.
    turn(&mut a, || {
        for n in 0..7 {
            fs::remove_file(p.dir.join(name(n))).unwrap()
        }
    });
    assert!(sees(&a, "2 dosya daha") && sees(&a, "2 silindi"));
}

#[test]
fn a_row_opens_the_lines_and_the_arrows_go_on() {
    let p = Project::new();
    let mut a = app(&p);
    turn(&mut a, || three(&p));
    let show = press(&a, "a.txt").remove(0);
    act(&mut a, show);
    assert!(sees(&a, "Bu turda 3 dosya değişti"));
    assert!(holds(&a, "iki buçuk"), "{:?}", texts(&a));
    assert!(a.lines_walk() && a.sheet());
    act(&mut a, Act::Next(false));
    assert_eq!(a.current().lines.as_ref().unwrap().path, "a.txt");
    act(&mut a, Act::Next(true));
    assert_eq!(a.current().lines.as_ref().unwrap().path, "alt/b.txt");
    assert!(sees(&a, "Silindi"));
    act(&mut a, Act::Next(true));
    act(&mut a, Act::Next(true));
    assert!(holds(&a, "merhaba"));
    let _ = a.update(Msg::Escape);
    assert!(a.current().lines.is_none());
}

#[test]
fn a_block_goes_into_the_message() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    act(&mut a, Act::Show(at, "a.txt".into()));
    let _ = a.update(Act::Quote(0).into());
    let words = a.current().draft.text();
    assert!(
        words.starts_with("`a.txt:2`") && words.contains("+iki buçuk"),
        "{words}"
    );
    assert!(a.current().lines.is_none());
}

#[test]
fn a_turn_is_taken_back_and_made_again() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || {
        three(&p);
        p.git(&["mv", "a.txt", "ad.txt"]);
    });
    let undo = press(&a, "Geri al").remove(0);
    act(&mut a, undo);
    // Nothing is written before the answer.
    assert_eq!(p.read("yeni dosya.txt"), "merhaba\n");
    for what in ["Silinecek", "Geri gelecek", "Vazgeç"] {
        assert!(sees(&a, what), "{what}: {:?}", texts(&a))
    }
    act(&mut a, Act::Answer(true));
    assert_eq!(p.read("a.txt"), "bir\niki\nüç\n");
    assert_eq!(p.read("alt/b.txt"), "bir\niki\nüç\n");
    assert!(!p.dir.join("yeni dosya.txt").exists() && !p.dir.join("ad.txt").exists());
    let count = a.touched_at(at).unwrap().files.len();
    assert!(sees(&a, &format!("{count} dosya geri alındı")));
    // The card offers the way there again, for every file.
    let redo = press(&a, "Yeniden uygula").remove(0);
    act(&mut a, redo);
    assert!(holds(&a, "yeniden uygulansın mı"));
    act(&mut a, Act::Answer(true));
    assert_eq!(p.read("ad.txt"), "bir\niki buçuk\nüç\ndört\n");
    assert_eq!(p.read("yeni dosya.txt"), "merhaba\n");
    assert!(!p.dir.join("a.txt").exists() && !p.dir.join("alt/b.txt").exists());
    assert!(a.touched_at(at).unwrap().back.is_empty());
    assert!(sees(&a, &format!("{count} dosya değişti")));
}

#[test]
fn no_means_that_nothing_happens() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    act(&mut a, Act::Undo(at, None));
    act(&mut a, Act::Answer(false));
    assert!(a.current().restore.is_none());
    act(&mut a, Act::Undo(at, None));
    let _ = a.update(Msg::Escape);
    assert!(a.current().restore.is_none());
    assert_eq!(p.read("yeni dosya.txt"), "merhaba\n");
    assert!(a.touched_at(at).unwrap().back.is_empty());
}

#[test]
fn one_file_goes_back_alone() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    act(&mut a, Act::Show(at, "a.txt".into()));
    act(&mut a, Act::Undo(at, Some("a.txt".into())));
    // The question names the file, so there is no list with one row.
    assert!(sees(&a, "a.txt bu turdan önceki haline dönsün mü?"));
    assert!(!sees(&a, "Eski haline dönecek"));
    act(&mut a, Act::Answer(true));
    // What changed is in view and says it itself.
    assert!(a.toast.is_none());
    assert_eq!(p.read("a.txt"), "bir\niki\nüç\n");
    assert_eq!(p.read("yeni dosya.txt"), "merhaba\n");
    // The window stays open and says so.
    assert!(a.current().lines.is_some() && sees(&a, "Geri alındı"));
    let _ = a.update(Msg::Escape);
    for what in ["2 dosya değişti", "1 dosya geri alındı", "Geri alındı"] {
        assert!(sees(&a, what), "{what}")
    }
    // The other two follow, and nothing is said about the first any more.
    act(&mut a, Act::Undo(at, None));
    assert!(sees(&a, "2 dosya bu turdan önceki haline dönsün mü?"));
    assert!(!sees(&a, "Aynı kalacak"));
    act(&mut a, Act::Answer(true));
    assert!(!p.dir.join("yeni dosya.txt").exists());
    assert!(sees(&a, "3 dosya geri alındı"));
}

#[test]
fn a_renamed_file_goes_by_both_names() {
    let p = Project::new();
    let text: String = (0..40).map(|n| format!("satır {n}\n")).collect();
    p.write("eski ad.txt", &text);
    let mut a = app(&p);
    let at = turn(&mut a, || {
        fs::rename(p.dir.join("eski ad.txt"), p.dir.join("yeni ad.txt")).unwrap()
    });
    assert!(sees(&a, "1 dosya değişti") && sees(&a, "Eski adı eski ad.txt"));
    act(&mut a, Act::Undo(at, None));
    let ask = "yeni ad.txt yeniden eski ad.txt olsun mu?";
    assert!(sees(&a, ask), "{:?}", texts(&a));
    act(&mut a, Act::Answer(true));
    assert_eq!(p.read("eski ad.txt"), text);
    assert!(!p.dir.join("yeni ad.txt").exists());
    assert!(sees(&a, "1 dosya geri alındı"));
    act(&mut a, Act::Redo(at, Some("yeni ad.txt".into())));
    let ask = "eski ad.txt yeniden yeni ad.txt olsun mu?";
    assert!(sees(&a, ask), "{:?}", texts(&a));
    act(&mut a, Act::Answer(true));
    assert_eq!(p.read("yeni ad.txt"), text);
    assert!(sees(&a, "1 dosya değişti"));
}

#[test]
fn a_file_written_during_the_question_ends_it() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    act(&mut a, Act::Undo(at, None));
    p.write("a.txt", "benim\n");
    act(&mut a, Act::Answer(true));
    assert_eq!(p.read("a.txt"), "benim\n");
    assert_eq!(p.read("yeni dosya.txt"), "merhaba\n");
    assert!(holds(&a, "Dosyalar bu arada değişti"));
    let touched = a.touched_at(at).unwrap();
    assert!(touched.back.is_empty() && !touched.busy);
}

#[test]
fn escape_closes_the_question_before_the_window() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    act(&mut a, Act::Show(at, "a.txt".into()));
    act(&mut a, Act::Undo(at, Some("a.txt".into())));
    // The arrows would change the file behind the question.
    assert!(a.current().restore.is_some() && !a.lines_walk());
    let _ = a.update(Msg::Escape);
    assert!(a.current().restore.is_none() && a.current().lines.is_some());
    assert!(a.lines_walk());
}

#[test]
fn a_name_that_git_escapes_stays_readable() {
    let p = Project::new();
    let mut a = app(&p);
    let name = "şubat/ışık \"son\".txt";
    let name = if cfg!(windows) {
        "şubat/ışık.txt"
    } else {
        name
    };
    let at = turn(&mut a, || p.write(name, "bir\n"));
    act(&mut a, Act::Show(at, name.into()));
    let lines = a.current().lines.as_ref().unwrap();
    let file = lines.file.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(file.path, name);
}

#[test]
fn a_file_that_changed_since_stays() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    p.write("a.txt", "benim\n");
    act(&mut a, Act::Undo(at, None));
    // What stays is said first, over the list and at its top.
    let all = texts(&a);
    let place = |what: &str| all.iter().position(|t| t.starts_with(what)).unwrap();
    assert!(place("1 dosya aynı kalacak: a.txt.") < place("Aynı kalacak"));
    assert!(place("Aynı kalacak") < place("Geri gelecek"), "{all:?}");
    act(&mut a, Act::Answer(true));
    assert_eq!(p.read("a.txt"), "benim\n");
    assert!(p.dir.join("alt/b.txt").exists());
    // Alone it is refused, with the reason.
    act(&mut a, Act::Undo(at, Some("a.txt".into())));
    assert!(sees(&a, "a.txt geri alınamıyor"), "{:?}", texts(&a));
    let why = "Bu turdan sonra yeniden değişti";
    assert!(holds(&a, why), "{:?}", texts(&a));
    assert!(!sees(&a, "Geri al"));
}

#[test]
fn a_sub_agent_in_another_worktree_is_at_work_there() {
    let p = Project::new();
    let mut a = app(&p);
    turn(&mut a, || three(&p));
    // The chat that leads it lies elsewhere, and has answered long ago.
    let mut other = Tab::new(99, a.current().chat.clone(), "Öteki".into());
    other.chat.cwd = p.base.join("proje 2");
    let (worker, _inbox) = crate::worker::Handle::idle();
    (other.worker, other.turn) = (Some(worker), 1);
    other.begin_attempt("İncele".into(), None);
    a.tabs.push(other);
    for (status, place, works) in [
        ("Çalışıyor", None, false),
        ("Çalışıyor", Some(p.dir.clone()), true),
        ("Tamamlandı", Some(p.dir.clone()), false),
    ] {
        let row = format!(
            r#"{{"number":1,"role":"","title":"a","model":"","status":"{status}","tokens":1,"tools":1,"ms":10,"history":[]}}"#
        );
        let row = huddlemux_core::json::parse(row.as_bytes()).unwrap();
        let mut row = huddlemux_core::agents::Agent::decode(&row).unwrap();
        row.place = place;
        let other = a.tabs.last_mut().unwrap();
        other.docs.last_mut().unwrap().agents(vec![row]);
        assert_eq!(a.at_work(&p.dir), works);
        assert_eq!(press(&a, "Geri al").is_empty(), works);
    }
}

#[test]
fn nothing_is_written_while_a_turn_runs_in_the_folder() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    // Another chat of the same project works.
    let mut other = Tab::new(99, a.current().chat.clone(), "Öteki".into());
    other.busy = true;
    a.tabs.push(other);
    assert!(press(&a, "Geri al").is_empty());
    act(&mut a, Act::Undo(at, None));
    assert!(a.current().restore.is_none());
    // So does one that works in a folder inside of it, or around it.
    for dir in [p.dir.join("alt"), p.base.clone()] {
        a.tabs.last_mut().unwrap().chat.cwd = dir;
        assert!(a.at_work(&p.dir))
    }
    a.tabs.last_mut().unwrap().chat.cwd = p.base.join("proje 2");
    assert!(!a.at_work(&p.dir));
    a.tabs.last_mut().unwrap().chat.cwd = p.dir.clone();
    // A sub-agent of it goes on after the answer.
    let (worker, _inbox) = crate::worker::Handle::idle();
    let other = a.tabs.last_mut().unwrap();
    (other.busy, other.worker, other.turn) = (false, Some(worker), 1);
    other.begin_attempt("İncele".into(), None);
    for (status, works) in [("Çalışıyor", true), ("Tamamlandı", false)] {
        let row = format!(
            r#"{{"number":1,"role":"","title":"a","model":"","status":"{status}","tokens":1,"tools":1,"ms":10,"history":[]}}"#
        );
        let row = huddlemux_core::json::parse(row.as_bytes()).unwrap();
        let row = huddlemux_core::agents::Agent::decode(&row).unwrap();
        let other = a.tabs.last_mut().unwrap();
        other.docs.last_mut().unwrap().agents(vec![row]);
        assert_eq!(a.at_work(&p.dir), works);
        assert_eq!(press(&a, "Geri al").is_empty(), works);
    }
    // It begins while the question is open.
    a.tabs.last_mut().unwrap().busy = false;
    act(&mut a, Act::Undo(at, None));
    a.tabs.last_mut().unwrap().busy = true;
    act(&mut a, Act::Answer(true));
    assert_eq!(p.read("yeni dosya.txt"), "merhaba\n");
    assert!(!a.touched_at(at).unwrap().busy);
}

#[test]
fn old_turns_are_read_from_the_disk() {
    let p = Project::new();
    let mut a = app(&p);
    for n in 0..KEPT + 2 {
        turn(&mut a, || p.write("a.txt", &format!("{n}\n")));
    }
    let kept = |a: &mut App, turn: u64| {
        let t = a.tab().turn(turn).unwrap().touched.as_ref().unwrap();
        (t.files.len(), matches!(t.kept, Some(Kept::Here(..))))
    };
    assert_eq!(kept(&mut a, 2), (1, false));
    assert_eq!(kept(&mut a, 3), (1, true));
    let at = At {
        tab: a.current().id,
        turn: 2,
    };
    act(&mut a, Act::Show(at, "a.txt".into()));
    let lines = a.current().lines.as_ref().unwrap();
    assert!(matches!(lines.file, Some(Ok(_))));
    // One that the disk does not have keeps the names only.
    a.touched_at(at).unwrap().stays = false;
    turn(&mut a, || p.write("a.txt", "son\n"));
    a.touched_at(at).unwrap().kept = None;
    act(&mut a, Act::Undo(at, None));
    assert!(a.current().restore.is_none());
}

#[test]
fn a_card_without_records_has_nothing_to_press() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    assert!(!press(&a, "a.txt").is_empty());
    a.touched_at(at).unwrap().kept = None;
    assert!(sees(&a, "3 dosya değişti") && press(&a, "a.txt").is_empty());
    assert!(!sees(&a, "Geri al") && !sees(&a, "Farkı aç"));
}

#[test]
fn another_computer_only_tells_the_number() {
    let (mut a, _) = App::new();
    a.left = false;
    a.far("Ofis", "/home/deniz/magaza".into());
    let t = a.tab();
    t.add_doc(crate::app::Doc::new(false, "Bitti.".into()));
    t.ssh.as_mut().unwrap().changed = 4;
    assert!(sees(&a, "4 dosya değişti") && !sees(&a, "Geri al"));
    assert!(!holds(&a, "güncelle"));
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.retain(|f| f != "turn-files-v1");
    assert!(holds(&a, "uzak bilgisayarda Huddlemux’u güncelle"));
    let mut w = Window::new();
    w.texts(&a);
    let beside = |m: &Msg| matches!(m, Msg::Panel(panel::Act::Show(panel::Tab::Changes)));
    assert!(w.clicked(&a, "Farkı aç").iter().any(beside));
    // It is the number of the whole folder, so it stands under the last answer only.
    for (user, words) in [(true, "Şimdi testleri yaz."), (false, "Yazdım.")] {
        a.tab().add_doc(crate::app::Doc::new(user, words.into()))
    }
    let all = texts(&a);
    assert_eq!(all.iter().filter(|t| *t == "4 dosya değişti").count(), 1);
}

#[test]
fn the_window_says_when_the_chat_waits_for_a_permission() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    act(&mut a, Act::Show(at, "a.txt".into()));
    let id = at.tab;
    let ask = Request::new(id, 0, 4, "Bash".into(), r#"{"command":"ls"}"#.into());
    a.tab().busy = true;
    a.tab().pending.push(ask);
    assert!(matches!(press(&a, "İzin bekliyor")[..], [Act::Close]));
    // The keys of the window do not answer the hidden request.
    let mut w = Window::new();
    w.texts(&a);
    w.key(&a, Named::Enter, Modifiers::default());
    assert_eq!(a.current().pending.len(), 1);
}

#[test]
fn a_closed_store_leaves_no_copies() {
    let p = Project::new();
    let base = p.base.join("kayıt");
    let mut a = app(&p);
    turn(&mut a, || p.write("yeni.txt", "gizli\n"));
    let folders = || {
        let all = fs::read_dir(&base).unwrap().flatten();
        all.filter(|e| e.path().is_dir()).count()
    };
    assert_eq!(folders(), 1);
    a.records.close();
    assert_eq!(folders(), 0);
    let why = a.records.with(|_| Ok(())).unwrap_err();
    assert_eq!(why, "Huddlemux kapanıyor.");
}

#[test]
fn ortak_asks_before_it_ends_while_files_are_put_back() {
    let p = Project::new();
    let mut a = app(&p);
    let at = turn(&mut a, || three(&p));
    let _ = a.update(Act::Undo(at, None).into());
    let _ = a.update(Msg::Quit);
    assert!(a.asks_stop() && sees(&a, "Dosyalar") && sees(&a, "Yazılıyor"));
    a.touched_at(at).unwrap().busy = false;
    let _ = a.update(Msg::Tick);
    assert!(!a.asks_stop() && !sees(&a, "Dosyalar"));
}
