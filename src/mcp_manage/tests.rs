use super::*;

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Folder {
    fn new(name: &str) -> Self {
        let id = std::process::id();
        let dir = std::env::temp_dir().join(format!("huddlemux-mcp-{name}-{id}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }
    fn server(&self, name: &str) -> bool {
        let inv = inspect_in(None, &self.0);
        inv.servers.iter().find(|s| s.name == name).unwrap().enabled
    }
    fn skills(&self) -> Vec<(String, bool)> {
        let inv = inspect_in(Some(&self.0), &self.0);
        inv.skills
            .into_iter()
            .map(|s| (s.name, s.enabled))
            .collect()
    }
}

#[test]
fn a_server_is_added_beside_what_is_there() {
    let dir = Folder::new("add");
    let old = r#"{"$schema":"x","mcpServers":{"db":{"command":"db","env":{"KEY":"gizli"}},"docs":{"command":"eski","args":["a"],"env":{"A":"1"}}},"benim":[1,2]}"#;
    dir.write(".mcp.json", old);
    let inv = add_server(&dir.0, "docs", r#"npx -y "@mcp/iki söz" --yol='a b'"#).unwrap();
    assert_eq!(inv.servers.len(), 2);
    let text = dir.read(".mcp.json");
    let v = json::parse(text.as_bytes()).unwrap();
    assert_eq!(v["$schema"].text(), "x");
    assert_eq!(v["benim"].encode(), "[1,2]");
    assert_eq!(v["mcpServers"]["db"]["env"]["KEY"].text(), "gizli");
    let docs = &v["mcpServers"]["docs"];
    assert_eq!(docs["command"].text(), "npx");
    assert_eq!(
        docs["args"].encode(),
        r#"["-y","@mcp/iki söz","--yol=a b"]"#
    );
    assert_eq!(docs["env"]["A"].text(), "1");
    assert!(text.contains("\n  \"mcpServers\": {\n"), "{text}");
    add_server(&dir.0, "docs", "https://example.com/mcp").unwrap();
    let text = dir.read(".mcp.json");
    let docs = &json::parse(text.as_bytes()).unwrap()["mcpServers"]["docs"];
    assert_eq!(docs["url"].text(), "https://example.com/mcp");
    assert!(!docs["command"].exists() && !docs["args"].exists());
}

#[test]
fn a_file_that_cannot_be_read_is_not_overwritten() {
    let dir = Folder::new("broken");
    for text in [
        "{\"mcpServers\": {\"db\": {} } // not\n}",
        "[]",
        r#"{"mcpServers":[]}"#,
    ] {
        dir.write(".mcp.json", text);
        let why = add_server(&dir.0, "docs", "npx docs").unwrap_err();
        assert!(why.contains("dokunulmadı"), "{why}");
        assert_eq!(dir.read(".mcp.json"), text);
    }
    assert!(add_server(&dir.0, "docs", "npx 'yarım").is_err());
    dir.write(
        ".mcp.json",
        "{\"mcpServers\":{\"db\":{\"command\":\"db\"}}}",
    );
    dir.write(".claude/settings.local.json", "{ bozuk");
    assert!(toggle_server(&dir.0, "db", false).is_err());
    assert_eq!(dir.read(".claude/settings.local.json"), "{ bozuk");
}

#[test]
fn a_server_is_switched_off_where_claude_looks() {
    let dir = Folder::new("toggle");
    let file = r#"{"mcpServers":{"db":{"command":"db"},"docs":{"command":"d"}}}"#;
    dir.write(".mcp.json", file);
    let own = ".claude/settings.local.json";
    dir.write(own, r#"{"permissions":{"allow":["Bash(ls)"]}}"#);
    toggle_server(&dir.0, "db", false).unwrap();
    toggle_server(&dir.0, "docs", false).unwrap();
    toggle_server(&dir.0, "docs", true).unwrap();
    assert!(!dir.server("db") && dir.server("docs"));
    let text = dir.read(own);
    let v = json::parse(text.as_bytes()).unwrap();
    assert_eq!(v["disabledMcpjsonServers"].encode(), r#"["db"]"#);
    assert_eq!(v["permissions"]["allow"].encode(), r#"["Bash(ls)"]"#);
    assert_eq!(dir.read(".mcp.json"), file);
    assert!(toggle_server(&dir.0, "yok", false).is_err());
}

#[test]
fn what_everybody_in_the_project_refuses_is_not_said_to_be_on() {
    let dir = Folder::new("shared");
    dir.write(".mcp.json", r#"{"mcpServers":{"db":{"command":"db"}}}"#);
    let shared = r#"{"disabledMcpjsonServers":["db"]}"#;
    dir.write(".claude/settings.json", shared);
    assert!(!dir.server("db"));
    let why = toggle_server(&dir.0, "db", true).unwrap_err();
    assert!(why.contains("settings.json"), "{why}");
    assert_eq!(dir.read(".claude/settings.json"), shared);
}

#[test]
fn a_skill_that_is_off_is_not_where_the_assistants_read() {
    let home = Folder::new("skill");
    home.write(".claude/skills/a/SKILL.md", "a");
    home.write(".claude/skills/b.disabled/SKILL.md", "b");
    let row = |name: &str, on: bool| (name.to_owned(), on);
    // The name alone has never kept it from being read.
    assert_eq!(home.skills(), [row("a", true), row("b", true)]);
    move_skill(&home.0, "Claude", "a", false).unwrap();
    move_skill(&home.0, "Claude", "b", false).unwrap();
    assert_eq!(home.skills(), [row("a", false), row("b", false)]);
    let left = fs::read_dir(home.0.join(".claude/skills")).unwrap();
    assert_eq!(left.count(), 0);
    for name in ["a", "b"] {
        move_skill(&home.0, "Claude", name, true).unwrap();
        assert_eq!(home.read(&format!(".claude/skills/{name}/SKILL.md")), name);
    }
    assert_eq!(home.skills(), [row("a", true), row("b", true)]);
    assert!(move_skill(&home.0, "Claude", "c", false).is_err());
    // A skill of the same name in both folders is not lost.
    home.write(".claude/skills-disabled/a/SKILL.md", "başka");
    assert!(move_skill(&home.0, "Claude", "a", false).is_err());
    assert_eq!(home.read(".claude/skills/a/SKILL.md"), "a");
}

#[cfg(unix)]
#[test]
fn a_linked_skill_goes_on_pointing_to_the_same_folder() {
    let home = Folder::new("link");
    home.write(".agents/skills/x/SKILL.md", "x");
    fs::create_dir_all(home.0.join(".claude/skills")).unwrap();
    let link = home.0.join(".claude/skills/x");
    std::os::unix::fs::symlink("../../.agents/skills/x", &link).unwrap();
    move_skill(&home.0, "Claude", "x", false).unwrap();
    assert_eq!(home.read(".claude/skills-disabled/x/SKILL.md"), "x");
    move_skill(&home.0, "Claude", "x", true).unwrap();
    assert_eq!(home.read(".claude/skills/x/SKILL.md"), "x");
}

#[test]
fn an_inventory_survives_its_way_over_ssh() {
    let inv = Inventory {
        servers: vec![McpServer {
            name: "docs".into(),
            target: "npx".into(),
            scope: "proje".into(),
            enabled: true,
        }],
        skills: vec![SkillItem {
            name: "a".into(),
            owner: "Claude".into(),
            enabled: false,
        }],
    };
    assert_eq!(decode(&json::parse(encode(&inv).as_bytes()).unwrap()), inv);
}
