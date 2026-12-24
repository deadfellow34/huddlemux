use super::*;
use Origin::*;
use std::env::temp_dir;

/// A home and a project below it, gone after the test.
struct Desk(PathBuf);
impl Desk {
    fn new(name: &str) -> Self {
        let root = temp_dir().join(format!("ortak-tools-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("iş/proje/.git")).unwrap();
        Self(root)
    }
    fn write(&self, path: &str, text: &str) -> &Self {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        self
    }
    fn places(&self, project: Option<&str>) -> Places {
        Places {
            claude: self.0.join(".claude"),
            codex: self.0.join(".codex"),
            home: Some(self.0.clone()),
            project: project.map(|dir| self.0.join(dir)),
        }
    }
    fn read(&self, of: Provider, project: Option<&str>) -> Tools {
        let mut all = read(of, &self.places(project)).unwrap();
        // The computer of the test can be managed by somebody.
        all.rows.retain(|row| row.path.starts_with(&self.0));
        all
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn told(all: &Tools, kind: Kind) -> Vec<(&str, &str, Origin)> {
    let rows = all.of(kind);
    rows.map(|r| (&*r.name, &*r.about, r.origin)).collect()
}

#[test]
fn claude_code_finds_what_is_in_the_project_and_at_home() {
    let d = Desk::new("claude");
    d.write(".claude/CLAUDE.md", "bir")
        .write(".claude/rules/dil/tr.md", "iki")
        .write(".claude/skills/rapor/SKILL.md", "---\nname: rapor-yaz\ndescription: >\n  Raporu\n  yazar\nmodel: x\n---\nmetin")
        .write(".claude/skills/bos/oku.txt", "")
        .write(".claude/commands/git/push.md", "Gönder")
        .write("iş/CLAUDE.md", "üst")
        .write("iş/AGENTS.md", "okunmaz")
        .write("iş/proje/CLAUDE.md", "proje")
        .write("iş/proje/CLAUDE.local.md", "")
        .write("iş/proje/.claude/agents/bakan.md", "---\ndescription: \"Koda bakar\"\n---\n")
        .write("iş/proje/.mcp.json", r#"{"mcpServers":{"depo":{"command":"npx","args":["-y","x","--token=gizli"],"env":{"A":"gizli"}},"iş":{"type":"http","url":"https://mcp.example.com/v1?key=gizli","headers":{"X":"gizli"}}}}"#)
        .write("iş/proje/.claude/settings.local.json", r#"{"permissions":{"allow":["Bash(npm test:*)","Bash(curl -H 'Authorization: gizli')",""],"deny":["Read(x)"]}}"#)
        .write(".claude/settings.json", r#"{"enabledPlugins":{"a@b":true,"c@d":false},"env":{"K":"gizli"}}"#);
    let project = d.0.join("iş/proje");
    let noted = format!(
        r#"{{"primaryApiKey":"gizli","mcpServers":{{"ev":{{"command":"C:\\araç\\x.exe"}}}},"projects":{{{}:{{"mcpServers":{{"yalnız ben":{{"url":"http://localhost:1/a"}}}},"disabledMcpServers":["ev"]}},"/başka":{{"mcpServers":{{"z":{{}}}}}}}}}}"#,
        json::quote(&project.to_string_lossy())
    );
    d.write(".claude.json", &noted);
    let all = d.read(Provider::Claude, Some("iş/proje"));
    assert_eq!(
        told(&all, Kind::Instructions),
        [
            ("CLAUDE.md", "", User),
            ("tr.md", "", User),
            ("CLAUDE.md", "", Above),
            ("CLAUDE.md", "", Project),
        ]
    );
    assert_eq!(
        told(&all, Kind::Skills),
        [("rapor-yaz", "Raporu yazar", User)]
    );
    assert_eq!(told(&all, Kind::Agents), [("bakan", "Koda bakar", Project)]);
    assert_eq!(told(&all, Kind::Commands), [("/git:push", "", User)]);
    assert_eq!(
        told(&all, Kind::Servers),
        [
            ("ev", "Program · x.exe", User),
            ("yalnız ben", "Adres · localhost", Project),
            ("depo", "Program · npx", Project),
            ("iş", "Adres · mcp.example.com", Project),
        ]
    );
    let off = |kind| all.of(kind).map(|row| row.off).collect::<Vec<_>>();
    assert_eq!(off(Kind::Servers), [true, false, false, false]);
    assert_eq!(off(Kind::Plugins), [false, true]);
    let rules: Vec<_> = all.of(Kind::Rules).map(|row| &*row.name).collect();
    assert_eq!(rules, ["Bash(npm test:*)", "Bash(curl …)"]);
    assert!(!format!("{:?}", all.rows).contains("gizli"));
    // Without a project only the things of the user are left.
    let all = d.read(Provider::Claude, None);
    assert!(all.rows.iter().all(|row| row.origin == User));
    assert_eq!(told(&all, Kind::Instructions).len(), 2);
}

#[test]
fn a_server_of_the_project_that_the_user_does_not_want_is_off() {
    let d = Desk::new("refused");
    let server = |name: &str| format!(r#""{name}":{{"command":"npx"}}"#);
    let names = ["a", "b", "c", "d", "e"].map(server).join(",");
    let refuses = |name: &str| format!(r#"{{"disabledMcpjsonServers":["{name}"]}}"#);
    let project = json::quote(&d.0.join("iş/proje").to_string_lossy());
    let noted = r#"{"disabledMcpServers":["c"],"disabledMcpjsonServers":["d"]}"#;
    d.write(
        "iş/proje/.mcp.json",
        &format!(r#"{{"mcpServers":{{{names}}}}}"#),
    )
    .write(".claude/settings.json", &refuses("a"))
    .write("iş/proje/.claude/settings.local.json", &refuses("b"))
    // Only the servers of the project can be refused by these names.
    .write(
        ".claude.json",
        &format!(
            r#"{{"mcpServers":{{{}}},"projects":{{{project}:{noted}}}}}"#,
            server("b")
        ),
    );
    let all = d.read(Provider::Claude, Some("iş/proje"));
    let rows = all.of(Kind::Servers).map(|r| (&*r.name, r.origin, r.off));
    assert_eq!(
        rows.collect::<Vec<_>>(),
        [
            ("b", User, false),
            ("a", Project, true),
            ("b", Project, true),
            ("c", Project, true),
            ("d", Project, true),
            ("e", Project, false),
        ]
    );
}

#[test]
fn agents_md_counts_for_claude_code_only_without_its_own_file() {
    let d = Desk::new("either");
    d.write("iş/proje/AGENTS.md", "bir")
        .write(".claude/CLAUDE.md", "ev");
    let all = d.read(Provider::Claude, Some("iş/proje"));
    let words = told(&all, Kind::Instructions);
    assert_eq!(words, [("CLAUDE.md", "", User), ("AGENTS.md", "", Project)]);
    // The folder of the user is beside the project's way up, and is read like the others.
    d.write(".claude/AGENTS.md", "iki");
    let all = d.read(Provider::Claude, Some("iş/proje"));
    let words = told(&all, Kind::Instructions);
    assert_eq!(
        words[1..],
        [("AGENTS.md", "", User), ("AGENTS.md", "", Project)]
    );
}

#[test]
fn codex_finds_what_is_in_the_project_and_at_home() {
    let d = Desk::new("codex");
    d.write(".codex/AGENTS.md", "bir")
        .write(".codex/AGENTS.override.md", "")
        .write(".codex/config.toml", "model = \"x\"\n[mcp_servers.depo]\ncommand = \"uvx\"\nargs = [\"--token\", \"gizli\"]\nenabled = false\n[mcp_servers.depo.env]\nKEY = \"gizli\"\n[mcp_servers.\"iş\"]\nurl = \"https://a.b/c?d=gizli\"\nbearer_token_env_var = \"gizli\"\n[plugins.\"git@openai\"]\nenabled = true\n[agents.bakan]\ndescription = \"Bakar\"\n")
        .write(".codex/rules/default.rules", "prefix_rule(pattern=[\"cargo\", \"test\"], decision=\"allow\")\n")
        .write(".codex/skills/.system/kur/SKILL.md", "---\nname: kur\n---")
        .write(".agents/skills/rapor/SKILL.md", "---\nname: rapor\ndescription: token=gizli\n---")
        .write(".codex/prompts/yaz.md", "yaz")
        .write("iş/AGENTS.md", "depo dışında")
        .write("iş/proje/AGENTS.md", "okunmaz")
        .write("iş/proje/AGENTS.override.md", "proje")
        .write("iş/proje/alt/AGENTS.md", "alt")
        .write("iş/proje/.codex/agents/yazan.toml", "name = \"yazan\"\ndescription = \"Yazar\"\ndeveloper_instructions = \"\"\"\nuzun\n\"\"\"\n");
    let all = d.read(Provider::Codex, Some("iş/proje/alt"));
    assert_eq!(
        told(&all, Kind::Instructions),
        [
            ("AGENTS.md", "", User),
            ("AGENTS.override.md", "", Above),
            ("AGENTS.md", "", Project),
        ]
    );
    assert_eq!(
        told(&all, Kind::Servers),
        [("depo", "Program · uvx", User), ("iş", "Adres · a.b", User)]
    );
    assert!(all.of(Kind::Servers).next().unwrap().off);
    assert_eq!(
        told(&all, Kind::Skills),
        [("kur", "", Assistant), ("rapor", "", User)]
    );
    assert_eq!(
        told(&all, Kind::Agents),
        [("bakan", "Bakar", User), ("yazan", "Yazar", Above)]
    );
    assert_eq!(told(&all, Kind::Plugins), [("git@openai", "", User)]);
    assert_eq!(told(&all, Kind::Commands), [("/prompts:yaz", "", User)]);
    assert_eq!(told(&all, Kind::Rules), [("cargo test", "", User)]);
    assert!(!format!("{:?}", all.rows).contains("gizli"));
}

#[test]
fn a_file_that_cannot_be_read_says_so() {
    let d = Desk::new("bad");
    d.write("iş/proje/.mcp.json", "{ // söz\n}")
        .write(
            "iş/proje/.claude/settings.json",
            &" ".repeat(SETTINGS as usize + 1),
        )
        .write("iş/proje/.codex/config.toml", "[a");
    let why = |of| {
        let all = d.read(of, Some("iş/proje"));
        let rows = all.rows.into_iter();
        rows.map(|r| (r.kind, r.name, r.trouble.unwrap()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        why(Provider::Claude),
        [
            (Kind::Rules, "settings.json".into(), LARGE),
            (Kind::Servers, ".mcp.json".into(), JSON),
        ]
    );
    assert_eq!(
        why(Provider::Codex),
        [(Kind::Servers, "config.toml".into(), TOML)]
    );
}

#[test]
fn there_is_an_end_to_what_is_listed() {
    let d = Desk::new("many");
    for n in 0..ROWS + 5 {
        d.write(&format!(".claude/commands/{n:03}.md"), "x");
    }
    let all = d.read(Provider::Claude, None);
    assert_eq!((all.rows.len(), all.cut), (ROWS, true));
}

#[test]
fn a_chat_in_the_home_folder_lists_nothing_twice() {
    let d = Desk::new("home");
    d.write(".claude/CLAUDE.md", "bir")
        .write(".claude/skills/a/SKILL.md", "x")
        .write(
            ".claude/settings.json",
            r#"{"permissions":{"allow":["Read"]}}"#,
        )
        .write(
            ".claude/settings.local.json",
            r#"{"permissions":{"allow":["Edit"]}}"#,
        )
        .write(
            ".codex/rules/default.rules",
            "prefix_rule(pattern=[\"ls\"])",
        );
    let rows = |of| {
        let all = d.read(of, Some("")).rows.into_iter();
        all.map(|row| (row.name, row.origin)).collect::<Vec<_>>()
    };
    let claude = [
        ("CLAUDE.md", User),
        ("a", User),
        ("Read", User),
        ("Edit", Project),
    ];
    assert_eq!(
        rows(Provider::Claude),
        claude.map(|(name, of)| (name.to_owned(), of))
    );
    assert_eq!(rows(Provider::Codex), [("ls".to_owned(), User)]);
}
