use super::*;
use crate::{app::SettingsTab, testing::Window};
use iced::Size;

fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(Size::new(1366., 768.)));
    a.tab().chat.cwd = std::env::temp_dir().join("proje");
    let _ = a.update(Msg::Preferences(SettingsTab::Tools));
    a
}
fn row(kind: Kind, name: &str, path: PathBuf) -> Row {
    Row {
        kind,
        name: name.into(),
        about: String::new(),
        origin: Origin::User,
        path,
        off: false,
        trouble: None,
    }
}
fn told(a: &mut App, rows: Vec<Row>) {
    let project = a.tools_project();
    let all = [(Provider::Claude, rows), (Provider::Codex, Vec::new())];
    let all = all.map(|(of, rows)| tools::Tools {
        of,
        rows,
        cut: false,
    });
    let _ = a.update(a.tools.told(project, all.into()));
}
fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|t| t == words)
}

#[test]
fn a_page_says_what_was_found_and_where() {
    let (mut a, mut w) = (app(), Window::of(Size::new(1366., 768.)));
    assert!(has(&w.texts(&a), "Dosyalar okunuyor…"));
    let project = a.current().chat.cwd.clone();
    let settings = project.join(".claude").join("settings.local.json");
    let mut rows = vec![
        row(Kind::Servers, "depo", project.join(".mcp.json")),
        row(Kind::Rules, "Bash(cargo test:*)", settings.clone()),
        row(Kind::Rules, "Bash(git status)", settings.clone()),
    ];
    rows[0].origin = Origin::Project;
    rows[0].about = "Program · npx".into();
    rows[0].off = true;
    told(&mut a, rows);
    let texts = w.texts(&a);
    let file = format!("Kullanıcı · {}", place(&settings, Some(&project)));
    for words in [
        "Claude",
        "MCP sunucuları · 1",
        "Program · npx",
        "Kapalı",
        "Proje · .mcp.json",
        "Kalıcı izinler · 2",
        "Bash(git status)",
        &file,
        NONE_HERE,
    ] {
        assert!(has(&texts, words), "{words}: {texts:?}")
    }
    // The file with both rules is named once.
    assert_eq!(texts.iter().filter(|t| **t == file).count(), 1);
}

#[test]
fn many_rows_wait_for_a_press() {
    let (mut a, mut w) = (app(), Window::of(Size::new(1366., 768.)));
    let skill = |n| {
        row(
            Kind::Skills,
            &format!("beceri {n}"),
            format!("/a/{n}").into(),
        )
    };
    told(&mut a, (0..FEW + 2).map(skill).collect());
    assert!(!has(&w.texts(&a), "beceri 6"));
    w.click(&mut a, "2 tane daha göster");
    assert!(has(&w.texts(&a), "beceri 6"));
    w.click(&mut a, "Daha az göster");
    assert!(!has(&w.texts(&a), "beceri 6"));
}

#[test]
fn an_empty_page_says_what_belongs_there_and_an_old_answer_is_dropped() {
    let (mut a, mut w) = (app(), Window::new());
    let late = a.tools.told(None, Vec::new());
    let _ = a.update(Finds::Read.into());
    let _ = a.update(late);
    assert!(has(&w.texts(&a), "Dosyalar okunuyor…"));
    told(&mut a, Vec::new());
    let texts = w.texts(&a);
    assert!(has(&texts, NONE) && has(&texts, BELONGS), "{texts:?}");
}

#[test]
fn over_ssh_only_the_files_of_this_computer_are_there() {
    let mut a = app();
    assert!(a.tools_of().starts_with("Proje: "));
    a.tab().ssh = Some(crate::ssh::Target::default());
    assert_eq!(a.tools_project(), None);
    assert!(a.tools_of().contains("bu bilgisayardaki"));
    a.tab().ssh = None;
    a.tab().chat.cwd = PathBuf::new();
    assert!(a.tools_of().starts_with("Açık bir proje yok"));
}

#[test]
fn a_file_that_is_gone_meanwhile_is_told() {
    let mut a = app();
    let gone = std::env::temp_dir().join("ortak-tools-gone.md");
    let task = a.update(Open::Own(gone).into());
    crate::testing::run(&mut a, task, |_| true);
    let toast = format!("{:?}", a.toast);
    assert!(toast.contains("bulunamadı"), "{toast}");
}

#[test]
fn the_page_is_found_by_what_is_on_it() {
    let leaf = super::super::PAGES
        .iter()
        .find(|leaf| leaf.title == "Araçlar");
    let words = leaf.unwrap().words;
    assert!(
        ["mcp", "beceri", "izin", "talimat"]
            .iter()
            .all(|w| words.contains(w))
    );
}

#[test]
fn tools_tabs_presets_templates_cleanup_and_sidebar_ssh_dock() {
    let dir = std::env::temp_dir().join(format!("huddlemux-tools-ui-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    assert!(
        std::process::Command::new("git")
            .arg("init")
            .arg(&dir)
            .status()
            .unwrap()
            .success()
    );
    fs::create_dir_all(dir.join("dist")).unwrap();
    fs::write(dir.join("dist").join("out.bin"), vec![1u8; 4096]).unwrap();

    let mut a = app();
    a.tab().chat.cwd = dir.clone();
    let mut w = Window::of(Size::new(1366., 768.));

    // 1. Rules tab + quick preset
    let _ = a.update(Finds::Section(ToolsSection::Rules).into());
    let texts = w.texts(&a);
    assert!(has(&texts, "İzinli komutlar") && has(&texts, "Engelli komutlar"));
    let _ = a.update(Finds::RulePreset(false, "rm -rf".into()).into());
    assert!(a.tools.rules.deny.iter().any(|r| r == "rm -rf"));

    // 2. Templates tab + install with .git/info/exclude
    let _ = a.update(Finds::Section(ToolsSection::Templates).into());
    let texts = w.texts(&a);
    assert!(has(&texts, "AGENTS.md") && has(&texts, "Projeye kur"));
    let task = a.update(Finds::InstallTemplate(0).into());
    crate::testing::run(&mut a, task, |_| true);
    assert!(dir.join("AGENTS.md").is_file());
    let exclude = fs::read_to_string(dir.join(".git").join("info").join("exclude")).unwrap();
    assert!(exclude.contains("AGENTS.md"));

    // 3. Cleanup tab scans read-only and lists dist/
    let task = a.update(Finds::Section(ToolsSection::Cleanup).into());
    crate::testing::run(&mut a, task, |_| true);
    assert!(a.tools.cleanup_items.iter().any(|c| c.name == "dist"));

    // 4. Settings and /tools share searchable entries, with dialogs above Settings.
    let _ = a.update(Finds::Section(ToolsSection::Hub).into());
    let texts = w.texts(&a);
    assert!(
        has(&texts, "MCP & Beceri yöneticisi") && has(&texts, "Orkestratör zinciri & Ajan Konseyi")
    );
    let _ = a.update(crate::suite::Act::Open(crate::suite::DialogKind::Pipeline).into());
    assert!(has(&w.texts(&a), "Ajan Konseyi"));
    let _ = a.update(crate::board::Act::Open.into());
    assert!(has(&w.texts(&a), crate::board::TITLE));
    a.extra.card = None;

    // 5. Left sidebar shows saved SSH connections directly
    a.page = crate::app::Page::Chat;
    a.left = true;
    a.ssh_saved();
    let texts = w.texts(&a);
    assert!(has(&texts, "Uzak bilgisayarlar") && has(&texts, "Ofis"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn project_switch_rejects_old_scan_and_hidden_filter() {
    let mut a = app();
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("dist")).unwrap();
    let output = dir.path().join("dist/test");
    fs::write(&output, b"keep").unwrap();
    a.tab().chat.cwd = dir.path().into();
    let _ = a.update(Finds::ScanCleanup.into());
    let old = a.tools.scan;
    let items = scan_cleanup(a.tools_project());
    let _ = a.update(Finds::FilterKind(Some(Kind::Skills)).into());
    a.tab().chat.cwd = dir.path().join("other");
    let _ = a.update(Finds::Read.into());
    let _ = a.update(Finds::CleanupScanned(old, items).into());
    assert!(a.tools.cleanup_items.is_empty() && a.tools.kind_filter.is_none());
    assert!(output.exists());
}

#[test]
fn existing_instructions_require_choice_and_undo_checks_contents() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("AGENTS.md");
    fs::write(&path, "existing").unwrap();
    let preview = || template::Edit::preview(dir.path().into(), 0).unwrap();
    let edit = preview();
    assert_eq!(fs::read_to_string(&path).unwrap(), "existing");
    assert!(edit.diff().contains("- existing\n+ # AGENTS.md"));
    let edit = edit.apply(true, false).unwrap();
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .starts_with("existing\n\n# AGENTS")
    );
    edit.undo().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "existing");
    let edit = preview();
    fs::write(&path, "changed").unwrap();
    assert!(edit.apply(false, false).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "changed");
}

#[test]
fn local_templates_refuse_tracked_files_and_failed_exclusions() {
    let root = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .current_dir(root.path())
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        )
    };
    git(&["init"]);
    let path = root.path().join("AGENTS.md");
    fs::write(&path, "tracked").unwrap();
    git(&["add", "AGENTS.md"]);
    let preview = |index| template::Edit::preview(root.path().into(), index).unwrap();
    assert!(preview(0).apply(false, true).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "tracked");
    fs::write(root.path().join(".gitignore"), "!CLAUDE.md\n").unwrap();
    assert!(preview(1).apply(false, true).is_err());
    assert!(!root.path().join("CLAUDE.md").exists());
}

#[cfg(unix)]
#[test]
fn cleanup_never_follows_a_replaced_parent() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir_all(outside.path().join("target")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("desktop")).unwrap();
    assert!(!valid_artifact(
        root.path(),
        &root.path().join("desktop/target")
    ));
}
