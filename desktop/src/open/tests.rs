use super::*;

#[test]
fn a_line_stands_behind_the_name() {
    for (text, path, line) in [
        ("src/a.rs", "src/a.rs", None),
        ("src/a.rs:12", "src/a.rs", Some(12)),
        ("src/a.rs:12:5", "src/a.rs", Some(12)),
        ("src/a.rs:12-20", "src/a.rs", Some(12)),
        ("src/a.rs#L12", "src/a.rs", Some(12)),
        ("src/a.rs#L12-L20", "src/a.rs", Some(12)),
        ("src/a.rs#L12-20", "src/a.rs", Some(12)),
        ("src/a.rs#L12C5", "src/a.rs", Some(12)),
        ("src/a.rs#L12C5-L14C1", "src/a.rs", Some(12)),
        ("src/a.rs#12", "src/a.rs", Some(12)),
        ("Makefile#L3", "Makefile", Some(3)),
        ("README.md#kurulum", "README.md", None),
        ("README.md#2-kurulum", "README.md", None),
        ("rapor.pdf#page=3", "rapor.pdf", None),
        ("#kurulum", "", None),
        // Names with the sign in them.
        ("/proje/C#", "/proje/C#", None),
        ("notes#1.md", "notes#1.md", None),
        ("notes#1.md:7", "notes#1.md", Some(7)),
        ("notes#1.md#L7", "notes#1.md", Some(7)),
        ("iş #12", "iş #12", None),
        ("F#/Lisans#Li", "F#/Lisans#Li", None),
        ("C#/a.cs", "C#/a.cs", None),
        ("C:\\C# iş\\a.cs:7", "C:\\C# iş\\a.cs", Some(7)),
        ("C#/a.cs#L12", "C#/a.cs", Some(12)),
        ("C:\\iş\\a.rs:7", "C:\\iş\\a.rs", Some(7)),
    ] {
        assert_eq!(split_line(text), (path, line), "{text}");
    }
}

#[test]
fn links_lead_only_into_the_project() {
    let unix = |link| file_of(link, "/Users/ali/proje");
    let file = |path: &str, line| Some((path.to_owned(), line));
    assert_eq!(unix("src/a.rs:4"), file("src/a.rs", Some(4)));
    assert_eq!(unix("./a.rs"), file("a.rs", None));
    assert_eq!(
        unix("/Users/ali/proje/src/a.rs#L4"),
        file("src/a.rs", Some(4))
    );
    assert_eq!(
        unix("file:///Users/ali/proje/i%C5%9F%20plan%C4%B1.md"),
        file("iş planı.md", None)
    );
    for strange in [
        "/Users/ali/proje2/a.rs",
        "/Users/ali/proje",
        "/etc/passwd",
        "../a.rs",
        "src/../../a.rs",
        "%2e%2e/a.rs",
        "~/a.rs",
        "https://ornek.dev/a.rs",
        "mailto:ali@ornek.dev",
        "//sunucu/a.rs",
        "\\\\sunucu\\a.rs",
        "",
        "a%00.rs",
    ] {
        assert_eq!(unix(strange), None, "{strange}");
    }
    let windows = |link| file_of(link, "C:\\iş\\proje");
    assert_eq!(windows("src\\a.rs:4"), file("src/a.rs", Some(4)));
    assert_eq!(windows("c:/iş/proje/src/a.rs"), file("src/a.rs", None));
    assert_eq!(windows("file:///C:/iş/proje/a.rs"), file("a.rs", None));
    for strange in [
        "D:\\a.rs",
        "\\\\sunucu\\pay\\a.rs",
        "\\\\?\\C:\\a.rs",
        "\\a.rs",
    ] {
        assert_eq!(windows(strange), None, "{strange}");
    }
}

#[test]
fn code_in_a_sentence_is_a_file_only_when_it_looks_like_one() {
    for code in [
        "src/a.rs",
        "a.rs:12",
        "takip.py",
        "src/.env.ornek",
        "tests/a_test.go:3:1",
        "Cargo.toml",
    ] {
        assert!(names_file(code), "{code}");
    }
    for code in [
        "depo.bul",
        "a.b.c",
        "1.5",
        "v0.9.3",
        "cargo test",
        "https://ornek.dev/a.html",
        "std::fs",
        "src/",
        "/tmp",
        ".rs",
        "foo()",
        "0/1.2",
        "ornek.dev",
    ] {
        assert!(!names_file(code), "{code}");
    }
}

fn app() -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.tab().chat.cwd = "/proje".into();
    a.editors = Editors::of(&["vscode", "zed"]);
    a
}

#[test]
fn the_chosen_editor_stays_in_use() {
    let mut a = app();
    let used = |a: &App| a.editor().map(|e| e.id);
    assert_eq!(
        used(&a),
        Some("vscode"),
        "the first one until one is chosen"
    );
    let _ = a.update(Open::Menu.into());
    assert!(a.popup == Some(Popup::Editors));
    let _ = a.update(Open::With("zed").into());
    assert!(a.popup.is_none() && a.prefs.editor == "zed");
    assert_eq!(used(&a), Some("zed"));
    assert_eq!(
        crate::platform::Prefs::parse(a.prefs.encode().as_bytes()).editor,
        "zed"
    );
    // It was removed from this computer.
    a.editors = Editors::of(&["cursor"]);
    assert_eq!(used(&a), Some("cursor"));
    a.editors = Editors::default();
    assert!(a.open_button(true, a.ink()).is_none());
}

#[test]
fn a_copy_opens_only_where_it_cannot_start_anything() {
    for (name, what) in [
        ("rapor.md", Fate::Edited),
        ("index.HTM", Fate::Edited),
        ("index.html", Fate::Edited),
        ("Makefile", Fate::Edited),
        ("kur.ps1", Fate::Edited),
        ("rapor.PDF", Fate::Shown),
        ("pom.xml", Fate::Read),
        ("Cargo.toml", Fate::Read),
        ("x.code-workspace", Fate::Kept),
        ("x.sln", Fate::Kept),
        ("x.exe", Fate::Kept),
        ("x.bilinmeyen", Fate::Kept),
    ] {
        assert_eq!(fate(&Path::new("/kopya").join(name)), what, "{name}");
    }
}
#[test]
fn a_link_in_an_answer_opens_a_file_or_is_copied() {
    let mut a = app();
    let _ = a.update(Open::Link("https://ornek.dev".into()).into());
    assert!(a.toast.is_some());
    a.toast = None;
    let _ = a.update(Open::Link("src/a.rs:4".into()).into());
    assert!(a.toast.is_none(), "it is on its way to the editor");
    let _ = a.update(Open::File("src/a.rs".into(), Some(4)).into());
    assert!(a.toast.is_none());
    for share in [
        r"\\sunucu\pay\a.rs",
        "//sunucu/pay/a.rs",
        r"/\sunucu\pay\a.rs",
        r"\/sunucu/pay/a.rs",
    ] {
        let _ = a.update(Open::File(share.into(), None).into());
        assert!(a.toast.take().is_some(), "{share}");
    }
    // Without a project there is nothing to open it in.
    a.tab().chat.cwd = PathBuf::new();
    let _ = a.update(Open::Link("src/a.rs:4".into()).into());
    assert!(a.toast.is_some());
}

#[test]
fn a_whole_path_is_looked_for_on_this_computer_and_never_on_a_share() {
    let there = |link| elsewhere(link);
    let file = |path: &str, line| Some((path.to_owned(), line));
    for (link, place) in [
        (
            r"E:\11 EKIM\.scratch\a.md",
            file(r"E:\11 EKIM\.scratch\a.md", None),
        ),
        ("E:/11%20EKIM/a.md:7", file("E:/11 EKIM/a.md", Some(7))),
        ("file:///E:/i%C5%9F/a.md", file("E:/iş/a.md", None)),
        ("/home/ali/a.rs:3", file("/home/ali/a.rs", Some(3))),
        ("~/a.md", file("~/a.md", None)),
    ] {
        assert_eq!(there(link), place, "{link}");
    }
    for strange in [
        r"\\sunucu\pay\a.md",
        "//sunucu/pay/a.md",
        "file://sunucu/pay/a.md",
        "file:////sunucu/pay/a.md",
        "%5C%5Csunucu/a.md",
        r"/\sunucu\pay\a.md",
        r"E:\\sunucu\a.md",
        r"\\?\UNC\sunucu\a.md",
        "E:/a.md:akış",
        "~ali/a.md",
        "https://ornek.dev/a.md",
        "a.md",
        "/a%0ab.md",
    ] {
        assert_eq!(there(strange), None, "{strange}");
    }
}
#[test]
fn a_file_that_is_not_here_is_said_to_be_on_the_other_computer() {
    let gone = "/yok/ortak-deneme/rapor.md".to_owned();
    assert_eq!(
        visit(None, Path::new("/proje"), &gone, None),
        Ok(There::Missing)
    );
    let mut a = app();
    let words = |a: &mut App| {
        let _ = a.update(Open::There(gone.clone(), Ok(There::Missing)).into());
        let texts = crate::testing::Window::new().texts(a);
        texts
            .into_iter()
            .find(|t| t.starts_with("Bu dosya"))
            .unwrap()
    };
    assert!(words(&mut a).contains("bu bilgisayarda bulunamadı"));
    a.far("Atölye", "/proje".into());
    assert!(words(&mut a).contains("uzak bilgisayarda: Atölye"));
    // A path of Windows cannot be on a computer with Linux.
    assert_eq!(a.far_name(r"E:\a.md"), None);
    assert_eq!(a.far_name("~/a.md"), Some("Atölye"));
    // It has a file of this name too, and the chat is about the other one.
    let _ = a.update(Open::There(gone.clone(), Ok(There::Here)).into());
    assert!(a.toast.is_some());
}

#[test]
fn a_short_name_finds_its_file_when_there_is_only_one() {
    let dir = std::env::temp_dir().join(format!("ortak-open-{}", std::process::id()));
    for path in ["src/view.rs", "src/story/view.rs", "src/story/step.rs"] {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    let of = |name| find(&dir, name);
    assert_eq!(of("src/view.rs"), Ok(dir.join("src/view.rs")));
    assert_eq!(of("story/view.rs"), Ok(dir.join("src/story/view.rs")));
    assert_eq!(of("step.rs"), Ok(dir.join("src/story/step.rs")));
    assert!(of("view.rs").unwrap_err().contains("birden çok"));
    assert!(of("yok.rs").unwrap_err().contains("bulunamadı"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn html_names_in_inline_code_are_clickable_in_both_cases() {
    for name in ["ARAYUZ.html", "rapor.htm", "Özet.HTML", "Özet.HTM"] {
        assert!(names_file(name), "{name}");
    }
}

#[test]
fn clicking_a_local_html_report_resolves_the_file_even_with_an_editor() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("İki sözcük.HTML");
    std::fs::write(&file, "report").unwrap();
    let mut a = app();
    a.tab().chat.cwd = temp.path().to_owned();
    for link in [
        "İki%20sözcük.HTML#özet".to_owned(),
        file.display().to_string(),
    ] {
        let task = a.update(Open::Link(link).into());
        let messages = crate::testing::answers(task);
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, Msg::Editor(Open::Reveal(p)) if *p == file))
        );
    }
    a.tab().chat.cwd = PathBuf::new();
    let task = a.update(Open::Link(file.display().to_string()).into());
    assert!(
        crate::testing::answers(task)
            .iter()
            .any(|m| matches!(m, Msg::Editor(Open::Reveal(p)) if *p == file))
    );
}

#[test]
fn of_files_with_the_same_name_the_user_picks_one() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    for path in ["src/handoff.rs", "src/alt %41/handoff.rs", "src/başka.rs"] {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    let mut a = app();
    a.tab().chat.cwd = dir;
    let task = a.update(Open::Link("handoff.rs:7".into()).into());
    for msg in crate::testing::answers(task) {
        let task = a.update(msg);
        for msg in crate::testing::answers(task) {
            let _ = a.update(msg);
        }
    }
    assert!(a.palette_open() && a.toast.is_none());
    let mut links: Vec<_> = a
        .palette
        .items
        .iter()
        .map(|item| match &item.go {
            crate::palette::Go::Say(msg) => match &**msg {
                Msg::Editor(Open::Link(link)) => link.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
        .collect();
    links.sort();
    assert_eq!(links, ["src/alt %2541/handoff.rs:7", "src/handoff.rs:7"]);
    let root = a.tab().chat.cwd.display().to_string();
    let first = Some(("src/alt %41/handoff.rs".into(), Some(7)));
    assert_eq!(file_of(&links[0], &root), first);
    // The line belongs to this name only.
    let _ = a.update(Msg::Palette(crate::palette::Move::Typed("başka".into())));
    let crate::palette::Go::Say(msg) = &a.palette.items[0].go else {
        panic!("a file is opened")
    };
    assert!(
        matches!(&**msg, Msg::Reader(crate::reader::Act::Open(path)) if path == "src/başka.rs"),
        "{msg:?}"
    );
    let _ = a.update(Msg::Palette(crate::palette::Move::Leave));
    assert_eq!(a.palette.picks, None);
    // The finder opens a file in the window as before.
    let _ = a.update(Msg::Palette(crate::palette::Move::Open(
        crate::palette::Level::Files,
        "başka".into(),
    )));
    assert_eq!(a.palette.picks, None);
}
