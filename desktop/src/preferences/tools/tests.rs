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
fn a_tool_is_found_by_every_letter_of_turkish() {
    let (mut a, mut w) = (app(), Window::of(Size::new(1366., 768.)));
    let at = a.current().chat.cwd.join(".mcp.json");
    let mut rows = ["İş takibi", "IŞIK", "depo"].map(|name| row(Kind::Servers, name, at.clone()));
    rows[2].about = "Sınır ölçer".into();
    told(&mut a, rows.into());
    for (query, name) in [("iş t", "İş takibi"), ("ışık", "IŞIK"), ("SINIR", "depo")] {
        let _ = a.update(Finds::Query(query.into()).into());
        let texts = w.texts(&a);
        let seen = ["İş takibi", "IŞIK", "depo"].map(|one| has(&texts, one));
        assert_eq!(
            seen,
            ["İş takibi", "IŞIK", "depo"].map(|one| one == name),
            "{query}"
        );
    }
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
        .find(|leaf| leaf.title == "Talimatlar ve bakım");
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
    // A folder that Git keeps is not offered.
    fs::write(dir.join(".gitignore"), "/dist/\n").unwrap();

    let mut a = app();
    a.tab().chat.cwd = dir.clone();
    let mut w = Window::of(Size::new(1366., 768.));

    // 1. Rules tab + quick preset
    let _ = a.update(Finds::Section(ToolsSection::Rules).into());
    let texts = w.texts(&a);
    assert!(has(&texts, "İzinli komutlar") && has(&texts, "Engelli komutlar"));
    let _ = a.update(Finds::RulesLoaded(String::new(), Ok(Default::default())).into());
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

    // 4. Dialogs stand above Settings.
    let _ = a.update(crate::suite::Act::Open(crate::suite::DialogKind::Pipeline).into());
    assert!(has(&w.texts(&a), "Hepsine sor"));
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
fn inherited_git_environment_cannot_exclude_a_local_template_in_another_project() {
    const TARGET: &str = "HMUX_TEMPLATE_TARGET_TEST";
    if let Some(root) = std::env::var_os(TARGET) {
        let preview = template::Edit::preview(root.into(), 0).unwrap();
        preview.apply(false, true).unwrap();
        return;
    }
    let chosen = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    for repo in [&chosen, &other] {
        let mut cmd = std::process::Command::new("git");
        huddlemux_core::git::remove_repository_env(&mut cmd);
        let git = cmd
            .current_dir(repo.path())
            .args(["init", "-q", "--template="])
            .output()
            .unwrap();
        assert!(git.status.success(), "{git:?}");
    }
    let outcome = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", std::thread::current().name().unwrap()])
        .env(TARGET, chosen.path())
        .env("GIT_DIR", other.path().join(".git"))
        .env("GIT_WORK_TREE", other.path())
        .output()
        .unwrap();
    assert!(outcome.status.success(), "{outcome:?}");
    assert!(!other.path().join(".git/info/exclude").exists());
    let exclude = fs::read_to_string(chosen.path().join(".git/info/exclude")).unwrap();
    assert!(exclude.lines().any(|line| line == "AGENTS.md"));
    assert!(chosen.path().join("AGENTS.md").is_file());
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

#[test]
fn cleanup_offers_only_what_git_leaves_out() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    for name in ["build", "dist", "target"] {
        fs::create_dir(root.join(name)).unwrap();
        fs::write(root.join(name).join("a.txt"), "elle yazıldı").unwrap();
    }
    let offered = || {
        let all = ["build", "dist", "target"].into_iter();
        let all = all.filter(|name| disposable(&root, &root.join(name)));
        all.collect::<Vec<_>>()
    };
    // Without a repository nobody knows who has made the first two.
    assert_eq!(offered(), ["target"]);
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        assert!(
            git.current_dir(&root)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        )
    };
    git(&["init"]);
    fs::write(root.join(".gitignore"), "/dist\n/target\n/build/out\n").unwrap();
    assert_eq!(offered(), ["dist", "target"]);
    // Tracked although the name is on the list.
    git(&["add", "-f", "dist/a.txt"]);
    assert_eq!(offered(), ["target"]);
    // A project in a folder that the repository around it leaves out: nobody knows either.
    let inner = root.join("target/iç");
    fs::create_dir_all(inner.join("build")).unwrap();
    assert!(!disposable(&inner, &inner.join("build")));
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

/// Tasks are dropped here: running them would write to the rules of this computer.
#[test]
fn only_rules_that_were_read_from_that_computer_are_written_back() {
    let rules = |deny: &str| huddlemux_core::rules::Rules {
        allow: Vec::new(),
        deny: vec![deny.into()],
    };
    let mut a = app();
    let mut w = Window::of(Size::new(1366., 768.));
    let _ = a.update(Finds::Section(ToolsSection::Rules).into());
    let block = |a: &mut App| {
        let _ = a.update(Finds::RuleTyped("sudo".into()).into());
        let _ = a.update(Finds::RuleAdd(false).into());
        a.tools.rules.deny.clone()
    };
    // Nothing was read, so a whole new list would replace the one that is there.
    assert!(block(&mut a).is_empty());
    assert_eq!(a.tools.rule_input, "sudo");
    let _ = a.update(Finds::RulesLoaded(String::new(), Ok(rules("rm -rf"))).into());
    assert_eq!(block(&mut a), ["rm -rf", "sudo"]);
    // The list of another computer is not that of this one, and the other way round.
    let _ = a.update(Finds::RulesLoaded("ssh:uzak".into(), Ok(rules("uzak"))).into());
    assert_eq!(a.tools.rules.deny, ["rm -rf", "sudo"]);
    a.far_from("Ofis", std::env::temp_dir(), false);
    let of = a.rules_place();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.features.push(huddlemux_core::rules::FEATURE.into());
    assert_eq!(a.rules_write_blocked(), Some(super::rules::RULES_UNREAD));
    // The link is lost while the page is open.
    let why = "Bağlantı koptu".to_owned();
    let _ = a.update(Finds::RulesLoaded(of.clone(), Err(why.clone())).into());
    let _ = a.update(Msg::Preferences(SettingsTab::Tools));
    let _ = a.update(Finds::RulesLoaded(of.clone(), Err(why.clone())).into());
    assert!(has(&w.texts(&a), &why), "{:?}", w.texts(&a));
    assert!(block(&mut a).is_empty());
    let _ = a.update(Finds::RulesLoaded(of, Ok(rules("uzak"))).into());
    assert_eq!(block(&mut a), ["uzak", "sudo"]);
}

#[test]
fn a_change_goes_to_another_computer_with_the_list_that_it_was_made_in() {
    let list = |deny: &[&str]| huddlemux_core::rules::Rules {
        allow: Vec::new(),
        deny: deny.iter().map(|r| r.to_string()).collect(),
    };
    let sent = super::rules::asked("p", &list(&["sudo"]), &list(&["sudo", "rm -rf"]));
    assert_eq!(sent["was"]["deny"], serde_json::json!(["sudo"]));
    assert_eq!(sent["rules"]["deny"], serde_json::json!(["sudo", "rm -rf"]));
    assert_eq!(
        super::rules::told(&sent["rules"]),
        Ok(list(&["sudo", "rm -rf"]))
    );
    // An answer without the lists is not an empty one.
    for damaged in ["", "[]", r#"{"deny":"rm"}"#] {
        let answer = serde_json::from_str(damaged).unwrap_or_default();
        assert!(super::rules::told(&answer).is_err(), "{damaged}");
    }
}

#[test]
fn enter_neither_allows_nor_blocks_and_a_rule_too_long_is_told() {
    let mut a = app();
    let _ = a.update(Finds::Section(ToolsSection::Rules).into());
    let _ = a.update(Finds::RulesLoaded(String::new(), Ok(Default::default())).into());
    let mut w = Window::of(Size::new(1366., 768.));
    // The field is left of the two buttons.
    let mut at = w.spot(&a, "İzin ver").unwrap().center();
    at.x -= 200.;
    let over = iced::mouse::Cursor::Available(at);
    let down = iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left);
    w.send(&a, &iced::Event::Mouse(down), over);
    let typed = w.press(&a, "x", Default::default());
    assert!(
        matches!(&typed[..], [Msg::Tools(Finds::RuleTyped(t))] if t == "x"),
        "{typed:?}"
    );
    let _ = a.update(Finds::RuleTyped("rm -rf".into()).into());
    let enter = iced::keyboard::key::Named::Enter;
    for msg in w.key(&a, enter, Default::default()) {
        let _ = a.update(msg);
    }
    assert_eq!(a.tools.rules, Default::default());
    let _ = a.update(Finds::RuleTyped("x".repeat(201)).into());
    let _ = a.update(Finds::RuleAdd(false).into());
    assert_eq!(a.tools.rules, Default::default());
    assert!(format!("{:?}", a.toast).contains("200 bayt"));
}
