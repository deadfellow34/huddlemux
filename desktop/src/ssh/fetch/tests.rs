use super::*;
use crate::testing::{Window, run};
use std::sync::Mutex;

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("ortak-fetch-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir_all(dir.join("proje")).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.0.join("proje").join(name), bytes).unwrap()
    }
    fn far(&self) -> App {
        let (mut a, _) = App::new();
        a.far("Ofis", self.0.join("proje"));
        a
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn pipe(a: &App) -> Arc<Pipe> {
    a.ssh_link().unwrap().pipe.clone()
}
fn sees(a: &App, words: &str) -> bool {
    let texts = Window::new().texts(a);
    texts.iter().any(|t| t.contains(words))
}
/// What a task leads to. Nothing of it is done: it would open a program here.
fn told(a: &mut App, task: Task<Msg>) -> Vec<Msg> {
    let all = Mutex::new(Vec::new());
    run(a, task, |msg| {
        all.lock().unwrap().push(msg.clone());
        false
    });
    all.into_inner().unwrap()
}
fn click(link: &str) -> Msg {
    Open::Link(link.into()).into()
}

#[test]
fn a_file_comes_whole_into_a_folder_of_its_own() {
    let f = Folder::new("whole");
    let bytes: Vec<u8> = (0..900_000u32).map(|n| (n * 7 % 251) as u8).collect();
    f.write("rapor.pdf", &bytes);
    f.write("bos.txt", b"");
    let a = f.far();
    let (to, way) = (f.0.join("kopya"), Way::default());
    let get = |name: &str| bring(&pipe(&a), ("proje", 0), name, &to, &way);
    let first = get("rapor.pdf").unwrap();
    assert_eq!(fs::read(&first).unwrap(), bytes);
    assert_eq!(way.done.load(Ordering::Relaxed), 900_000);
    assert_eq!(first.file_name().unwrap(), "rapor.pdf");
    assert!(first.starts_with(&to));
    let about = first.metadata().unwrap();
    assert!(about.permissions().readonly(), "nothing would go back");
    // Each time it is what the file is now.
    let second = get("rapor.pdf").unwrap();
    assert_ne!(first, second);
    assert_eq!(fs::read(get("bos.txt").unwrap()).unwrap(), b"");
    assert!(get("yok.md").unwrap_err().contains("projede yok"));
    let count = || fs::read_dir(&to).unwrap().count();
    assert_eq!(count(), 3);
    way.stop.store(true, Ordering::Release);
    assert_eq!(get("rapor.pdf").unwrap_err(), "");
    assert_eq!(count(), 3, "half a file does not stay");
}

#[test]
fn a_broken_transfer_removes_the_written_piece_and_its_folder() {
    let f = Folder::new("broken");
    let to = f.0.join("kopya");
    let way = Way::default();
    let host = Pipe::to(|v| {
        if v["file"].is_null() {
            Ok(json!({"file":"a".repeat(24),"name":"a.txt","size":6}))
        } else if v["at"] == 0 {
            Ok(json!({"data":"YWJj"}))
        } else {
            Ok(json!({}))
        }
    });
    let got = bring(&host, ("proje", 0), "a.txt", &to, &way);
    assert_eq!(got.unwrap_err(), ODD);
    assert_eq!(way.done.load(Ordering::Relaxed), 3);
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
}

#[test]
fn a_file_of_another_kind_than_its_name_does_not_come() {
    for (asked, name) in [
        ("rapor.md", "rapor.md"),
        ("/iş/CLAUDE.md", "AGENTS.MD"),
        (r"C:\iş\Makefile", "Makefile"),
        ("alt/desktop.md", "desktop.md"),
    ] {
        assert_eq!(fits(asked, name).as_deref(), Ok(name), "{asked}");
    }
    for (asked, name) in [
        ("rapor.md", "x.code-workspace"),
        ("rapor.md", "rapor"),
        ("rapor", "rapor.exe"),
        ("bağ.lnk", "bağ.lnk"),
        ("ofis.URL", "ofis.URL"),
        ("a.library-ms", "a.library-ms"),
        ("desktop.ini", "Desktop.ini"),
        ("rapor.pif", "rapor.pif"),
        // What the disk makes of these is a shortcut.
        ("rapor.lnk.", "rapor.lnk."),
        ("rapor.lnk ", "rapor.lnk "),
        ("Makefile", "kötü.lnk. ."),
        ("Makefile", "a:.lnk"),
        ("Makefile", "x/desktop.ini"),
        (
            "Makefile",
            &format!("{}.lnk{}", "a".repeat(96), "b".repeat(17)),
        ),
    ] {
        assert!(fits(asked, name).is_err(), "{asked} {name}");
    }
}

#[test]
fn a_strange_answer_makes_no_file() {
    let f = Folder::new("strange");
    let data = |text: &str| json!({"data":text});
    let begun = |size: u64| json!({"file":"a".repeat(24),"name":"a.txt","size":size});
    let cases = [
        (json!({"file":"../x","name":"a.txt","size":3}), data("YWJj")),
        (json!({"file":"a".repeat(24),"name":"a.txt"}), data("YWJj")),
        (begun(LARGEST + 1), data("YWJj")),
        (begun(3), data("")),
        (begun(2), data("YWJj")),
        (begun(3), data("bu metin değil")),
        (begun(3), json!({})),
    ];
    for (n, (first, then)) in cases.into_iter().enumerate() {
        let host = Pipe::to(move |v| match v["file"].is_null() {
            true => Ok(first.clone()),
            false => Ok(then.clone()),
        });
        let to = f.0.join(n.to_string());
        let got = bring(&host, ("proje", 0), "a.txt", &to, &Way::default());
        assert_eq!(got.unwrap_err(), ODD, "{n}");
        let left = fs::read_dir(&to).into_iter().flatten().count();
        assert_eq!(left, 0, "{n}");
    }
    // Whatever name it gives, the file stays in the folder.
    let host = Pipe::to(|_| Ok(json!({"file":"a".repeat(24),"name":"../../.bashrc","size":0})));
    let to = f.0.join("ad");
    let got = bring(&host, ("proje", 0), ".bashrc", &to, &Way::default()).unwrap();
    assert!(got.starts_with(&to) && got.file_name().unwrap() == "bashrc");
}

#[test]
fn a_click_brings_the_file_and_says_that_it_is_a_copy() {
    let f = Folder::new("click");
    f.write("notlar.md", b"# Not\n");
    let mut a = f.far();
    let _ = a.update(click("notlar.md:3"));
    assert!(sees(&a, "notlar.md getiriliyor…") && sees(&a, "Durdur"));
    // Other tests count at the same time.
    let number = |a: &App| a.ssh.fetching.as_ref().unwrap().number;
    let old = number(&a);
    // Another line of it is another wish, and a second click does not begin again.
    let _ = a.update(click("notlar.md"));
    let new = number(&a);
    assert_ne!(old, new);
    a.toast = None;
    let _ = a.update(click("notlar.md"));
    assert_eq!(number(&a), new);
    assert!(sees(&a, "Durdur"), "another word may have taken its place");

    // An old answer is for nobody.
    let _ = a.update(message(Ui::Fetched(old, Err("Eski.".into()))));
    assert!(a.ssh.fetching.is_some() && !sees(&a, "Eski."));
    let path = f.0.join("notlar.md");
    let _ = a.update(message(Ui::Fetched(new, Ok(path.clone()))));
    assert!(a.ssh.fetching.is_none());
    let _ = a.update(Open::Copied(path, Ok(crate::open::There::Here)).into());
    assert!(sees(&a, "notlar.md açıldı. Bu bir kopya") && sees(&a, "Klasörü aç"));
}

#[test]
fn what_does_not_come_is_told_and_what_runs_can_be_stopped() {
    let f = Folder::new("stop");
    let mut a = f.far();
    let _ = a.update(click("a.md"));
    let number = a.ssh.fetching.as_ref().unwrap().number;
    let _ = a.update(message(Ui::Fetched(
        number,
        Err("a.md projede yok.".into()),
    )));
    assert!(sees(&a, "a.md projede yok.") && sees(&a, "Yolu kopyala"));
    // Of several files with this name the user picks one. An older host says the same words.
    let _ = a.update(click("handoff.rs:12"));
    let number = a.ssh.fetching.as_ref().unwrap().number;
    let many = "handoff.rs adında birden çok dosya var: src/handoff.rs, src/alt/handoff.rs.";
    let _ = a.update(message(Ui::Fetched(number, Err(many.into()))));
    assert!(a.palette_open() && !sees(&a, "birden çok dosya"));
    assert_eq!(a.palette.typed, "handoff.rs");
    assert_eq!(a.palette.picks, Some(("handoff.rs".into(), Some(12))));
    let _ = a.update(Msg::Escape);
    let _ = a.update(click("b.md"));
    let way = a.ssh.fetching.as_ref().unwrap().way.clone();
    let _ = a.update(message(Ui::FetchStop));
    assert!(a.toast.is_none() && way.stop.load(Ordering::Acquire));
    // Another file takes the place of the first one.
    let _ = a.update(click("c.md"));
    let way = a.ssh.fetching.as_ref().unwrap().way.clone();
    let _ = a.update(click("/baska/yer/d.md"));
    assert!(way.stop.load(Ordering::Acquire) && sees(&a, "d.md getiriliyor…"));
}

#[test]
fn the_choice_is_not_offered_where_nothing_could_be_picked() {
    let f = Folder::new("choice");
    let many = "handoff.rs adında birden çok dosya var: src/handoff.rs, src/alt/handoff.rs.";
    let answer = |a: &mut App| {
        let number = a.ssh.fetching.as_ref().unwrap().number;
        let _ = a.update(message(Ui::Fetched(number, Err(many.into()))));
        assert!(!a.palette_open());
        assert!(sees(a, "birden çok dosya") && sees(a, "Yolu kopyala"));
    };
    // Another chat has been opened meanwhile. Its project has other files.
    let mut a = f.far();
    let _ = a.update(click("handoff.rs:12"));
    let (first, chat) = (a.current().id, a.current().chat.clone());
    a.tabs
        .push(crate::app::Tab::new(first + 9, chat, "Öbürü".into()));
    a.active = a.tabs.len() - 1;
    answer(&mut a);
    // An older host cannot list its files.
    let mut a = f.far();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.features.retain(|f| f != "project-files-v1");
    let _ = a.update(click("handoff.rs:12"));
    answer(&mut a);
}

#[test]
fn a_path_of_this_computer_and_an_older_ortak_are_not_asked() {
    let f = Folder::new("old");
    let mut a = f.far();
    // The other one has Linux.
    let _ = a.update(click(r"E:\iş\rapor.md"));
    assert!(a.ssh.fetching.is_none());
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.retain(|word| word != FEATURE);
    link.version = "0.13.0".into();
    let _ = a.update(click("rapor.md"));
    assert!(a.ssh.fetching.is_none());
    assert!(sees(&a, "(0.13.0) dosya gönderemiyor"));
    let task = a.update(click("/yok/ortak-deneme/rapor.md"));
    for msg in told(&mut a, task) {
        let _ = a.update(msg);
    }
    assert!(sees(&a, "(0.13.0) dosya gönderemiyor"));
}

#[test]
fn only_clicked_html_reports_are_downloads_and_cancelled_ones_are_ignored() {
    let f = Folder::new("report-click");
    let mut a = f.far();
    let _ = a.update(click("ARAYUZ.html"));
    let fetch = a.ssh.fetching.as_ref().unwrap();
    assert_eq!(fetch.target, Target::Download);
    let number = fetch.number;
    let _ = a.update(Open::File("ARAYUZ.html".into(), None).into());
    let explicit = a.ssh.fetching.as_ref().unwrap();
    assert_ne!(number, explicit.number);
    assert_eq!(explicit.target, Target::Open(None));
    let late = a.update(message(Ui::Fetched(number, Ok(f.0.join("ARAYUZ.html")))));
    assert!(told(&mut a, late).is_empty());
    for (link, target) in [
        ("file:///tmp/rapor%20dosyası.HTM", Target::Download),
        ("rapor.html#özet", Target::Download),
        ("index.html#L42", Target::Open(Some(42))),
        ("index.htm:3", Target::Open(Some(3))),
        ("A.html.txt", Target::Open(None)),
        ("dosya.md", Target::Open(None)),
    ] {
        let _ = a.update(click(link));
        assert_eq!(a.ssh.fetching.as_ref().unwrap().target, target, "{link}");
    }
}

#[test]
fn identical_names_in_two_ssh_chats_can_mean_different_reports() {
    let f = Folder::new("report-chat");
    let mut a = f.far();
    a.tab().ssh.as_mut().unwrap().key = 7;
    let _ = a.update(click("report.html"));
    let first = a.ssh.fetching.as_ref().unwrap().number;
    let _ = a.update(click("report.html"));
    assert_eq!(a.ssh.fetching.as_ref().unwrap().number, first);
    a.tab().ssh.as_mut().unwrap().key = 8;
    let _ = a.update(click("report.html"));
    let second = a.ssh.fetching.as_ref().unwrap().number;
    assert_ne!(second, first);
    let _ = a.update(message(Ui::Fetched(second, Ok(f.0.join("report.html")))));
    assert!(sees(&a, "İndirilenler klasörüne kaydediliyor…"));
    assert!(!sees(&a, "Durdur"));
}

#[test]
fn downloads_keep_both_copies_and_are_independent_of_cache_cleanup() {
    let f = Folder::new("report-keep");
    let folder = f.0.join("Downloads");
    let cache = f.0.join("cache");
    let name = "Özet dosyası.HTML";
    let bytes = vec![b'a'; 900_000];
    f.write(name, &bytes);
    let a = f.far();
    let source = bring(&pipe(&a), ("proje", 0), name, &cache, &Way::default()).unwrap();
    let first = save_report(&source, &folder).unwrap();
    assert_eq!(first, folder.join(name));
    let second = save_report(&source, &folder).unwrap();
    assert_eq!(second, folder.join("Özet dosyası (1).HTML"));
    let third = save_report(&source, &folder).unwrap();
    assert_eq!(third, folder.join("Özet dosyası (2).HTML"));
    shrink(&cache, 0);
    let reports = [first, second, third];
    for p in &reports {
        assert_eq!(fs::read(p).unwrap(), bytes);
    }
    #[cfg(windows)]
    let separate = check_zone_markers(&folder, &reports);
    #[cfg(not(windows))]
    let separate = 0;
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 3 + separate);
}

#[cfg(windows)]
fn check_zone_markers(folder: &Path, reports: &[PathBuf]) -> usize {
    // Probe this volume independently. Wine can store a stream as a separate
    // file whose name stays unchanged when the report moves into place.
    let probe = tempfile::tempdir_in(folder).unwrap();
    let before = probe.path().join("before");
    let old = probe.path().join("before:Zone.Identifier");
    let new = probe.path().join("after:Zone.Identifier");
    fs::write(&before, []).unwrap();
    fs::write(&old, b"probe").unwrap();
    fs::rename(before, probe.path().join("after")).unwrap();
    let marked = |path| {
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "[ZoneTransfer]\r\nZoneId=3\r\n"
        );
    };
    if fs::read_dir(probe.path())
        .unwrap()
        .any(|e| e.unwrap().path() == old)
    {
        assert_eq!(fs::read(old).unwrap(), b"probe");
        assert!(!new.try_exists().unwrap());
        let mut separate = 0;
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".huddlemux-") && name.ends_with(".part:Zone.Identifier") {
                marked(entry.path());
                separate += 1;
            }
        }
        assert_eq!(separate, reports.len());
        return separate;
    }
    assert_eq!(fs::read(new).unwrap(), b"probe");
    for p in reports {
        marked(PathBuf::from(format!("{}:Zone.Identifier", p.display())));
    }
    0
}

#[test]
fn a_failed_export_leaves_existing_downloads_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Downloads");
    fs::write(&folder, b"existing").unwrap();
    let page = dir.path().join("report.html");
    fs::write(&page, b"page").unwrap();
    assert!(save_report(&page, &folder).is_err());
    assert_eq!(fs::read(&folder).unwrap(), b"existing");
    for bad in ["page.html.exe", "file.url", "page.htm.", "report:zone.html"] {
        assert_eq!(
            save_report(&dir.path().join(bad), dir.path())
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
    }
}
