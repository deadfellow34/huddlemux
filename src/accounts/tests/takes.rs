//! What a further account has of the ordinary one, and that this never reaches back.
use super::*;
use crate::{chat::Chat, connection::Connection, storage::tests::all};
const CLAUDE: Provider = Provider::Claude;
const CODEX: Provider = Provider::Codex;

fn put(path: PathBuf, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap()
}
fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn the_settings_of_claude_code_go_along_without_what_signs_in() {
    let place = Place::new("takes");
    let usual = place.home(CLAUDE, Account::default());
    put(
        usual.join("settings.json"),
        r#"{"env":{"X":"1"},"apiKeyHelper":"/x","model":"opus","cleanupPeriodDays":90,"permissions":{"deny":["Read(.env)"],"allow":["Bash(ls:*)","Bash(curl -H 'Authorization: Bearer abc')"]}}"#,
    );
    put(usual.join("CLAUDE.md"), "Türkçe yaz.");
    put(usual.join("agents/a.md"), "ajan");
    put(usual.join("skills/b/SKILL.md"), "beceri");
    put(usual.join(".credentials.json"), "gizli");
    let before = all(&usual);

    let id = place.add(CLAUDE, "İş");
    let home = place.home(CLAUDE, id);
    let left = place.shelf.take(CLAUDE, id).unwrap();
    assert_eq!(left.settings, ["env", "apiKeyHelper"]);
    let settings = read(home.join("settings.json"));
    let v = json::parse(settings.as_bytes()).unwrap();
    assert_eq!(
        (v["model"].text(), v["cleanupPeriodDays"].number()),
        ("opus", Some(90))
    );
    assert_eq!(
        v["permissions"].encode(),
        r#"{"deny":["Read(.env)"],"allow":["Bash(ls:*)"]}"#
    );
    assert!(!v["env"].exists() && !v["apiKeyHelper"].exists());
    let words = read(home.join("CLAUDE.md"));
    let path = usual.join("CLAUDE.md");
    let path = path.to_str().unwrap();
    #[cfg(windows)]
    let path = crate::editors::plain(path).replace('\\', "/");
    assert_eq!(words, format!("@{}\n", path.replace(' ', "\\ ")));
    assert_eq!(read(home.join("agents/a.md")), "ajan");
    assert_eq!(read(home.join("skills/b/SKILL.md")), "beceri");
    assert!(absent(&home.join(".credentials.json")));

    // What is changed there counts there, the rest follows, and nothing goes back.
    let changed = settings.replace("\"opus\"", "\"haiku\"");
    put(home.join("settings.json"), &changed);
    put(home.join("CLAUDE.md"), "Kısa yaz.");
    let next = r#"{"model":"sonnet","cleanupPeriodDays":30,"theme":"dark"}"#;
    put(usual.join("settings.json"), next);
    fs::remove_dir_all(usual.join("skills/b")).unwrap();
    place.shelf.take(CLAUDE, id).unwrap();
    let settings = read(home.join("settings.json"));
    let v = json::parse(settings.as_bytes()).unwrap();
    assert_eq!((v["model"].text(), v["theme"].text()), ("haiku", "dark"));
    assert_eq!(v["cleanupPeriodDays"].number(), Some(30));
    assert!(!v["permissions"].exists());
    assert_eq!(read(home.join("CLAUDE.md")), "Kısa yaz.");
    assert!(absent(&home.join("skills/b")));

    // One that is being written at the moment changes nothing.
    put(usual.join("settings.json"), "{\"model\":");
    place.shelf.take(CLAUDE, id).unwrap();
    assert_eq!(read(home.join("settings.json")), settings);
    let kept = ["CLAUDE.md", "agents/a.md", ".credentials.json"];
    let after = all(&usual);
    assert!(kept.iter().all(|name| after[*name] == before[*name]));
    assert_eq!(after.len(), 4);
}
#[test]
fn rules_stay_while_the_file_they_come_from_cannot_be_read() {
    let broken = b"{\"model\":\"\xff\xfe\"}";
    let place = Place::new("locked");
    let usual = place.home(CLAUDE, Account::default());
    let rules = r#"{"permissions":{"deny":["Read(.env)"]}}"#;
    put(usual.join("settings.json"), rules);
    put(
        usual.join(".claude.json"),
        r#"{"mcpServers":{"açık":{"command":"npx"}}}"#,
    );
    let id = place.add(CLAUDE, "İş");
    place.shelf.take(CLAUDE, id).unwrap();
    let servers = || place.shelf.servers(id, &place.dir).unwrap();
    let (home, known) = (place.home(CLAUDE, id), servers());
    let before = read(home.join("settings.json"));
    assert!(before.contains("Read(.env)") && known.is_some());
    fs::write(usual.join("settings.json"), broken).unwrap();
    fs::write(usual.join(".claude.json"), broken).unwrap();
    place.shelf.take(CLAUDE, id).unwrap();
    assert_eq!(read(home.join("settings.json")), before);
    assert_eq!(servers(), known);
    // What is gone or empty says that there is none any more.
    put(usual.join("settings.json"), "");
    fs::remove_file(usual.join(".claude.json")).unwrap();
    place.shelf.take(CLAUDE, id).unwrap();
    assert!(!read(home.join("settings.json")).contains("deny"));
    assert_eq!(servers(), None);

    let usual = place.home(CODEX, Account::default());
    let names = ["config.toml", "AGENTS.md", "rules/default.rules"];
    for name in names {
        put(usual.join(name), "approval_policy = \"untrusted\"\n")
    }
    let id = place.add(CODEX, "İş");
    let home = place.home(CODEX, id);
    place.shelf.take(CODEX, id).unwrap();
    for name in names {
        fs::write(usual.join(name), broken).unwrap()
    }
    place.shelf.take(CODEX, id).unwrap();
    for name in names {
        assert!(read(home.join(name)).contains("untrusted"), "{name}")
    }
    for name in names {
        fs::remove_file(usual.join(name)).unwrap()
    }
    place.shelf.take(CODEX, id).unwrap();
    assert!(names.iter().all(|name| absent(&home.join(name))));
}
#[test]
fn a_tool_server_with_a_key_stays_behind() {
    let place = Place::new("servers");
    let usual = place.home(CLAUDE, Account::default());
    let dir = place.dir.join("proje");
    fs::create_dir_all(&dir).unwrap();
    let path = json::quote(&dir.to_string_lossy());
    put(
        usual.join(".claude.json"),
        &format!(
            r#"{{"oauthAccount":{{"emailAddress":"biri@ornek"}},"mcpServers":{{"açık":{{"command":"npx","args":["-y","x"],"env":{{"NODE_ENV":"a","GH_TOKEN":"${{GH_TOKEN}}"}}}},"env":{{"command":"x","env":{{"API_KEY":"k"}}}},"arg":{{"command":"x","args":["--token","k"]}},"url":{{"type":"http","url":"https://a:b@c/mcp"}},"başlık":{{"url":"https://c","headers":{{"X-Kim":"k"}}}},"kapalı":{{"command":"y"}}}},"projects":{{{path}:{{"mcpServers":{{"yerel":{{"command":"z"}}}},"disabledMcpServers":["kapalı"]}}}}}}"#
        ),
    );
    let id = place.add(CLAUDE, "İş");
    let left = place.shelf.take(CLAUDE, id).unwrap();
    assert_eq!(left.servers, ["env", "arg", "url", "başlık"]);
    assert!(left.told().contains("4 MCP sunucusu"));

    let mut chat = Chat::at(Connection::Claude, dir, None).unwrap();
    assert!(prepare(&chat).unwrap().is_empty());
    chat.account = id;
    let told = prepare(&chat).unwrap();
    assert_eq!(told[0], "--mcp-config");
    let text = read(PathBuf::from(&told[1]));
    let v = json::parse(text.as_bytes()).unwrap();
    let Value::Object(all) = &v["mcpServers"] else {
        panic!()
    };
    let names: Vec<_> = all.iter().map(|(name, _)| &**name).collect();
    assert_eq!(names, ["açık", "yerel"]);
    assert!(!text.contains("biri@ornek"));
    // Work in the background has no servers, in no account.
    chat.background = true;
    assert!(prepare(&chat).unwrap().is_empty());
}
use json::Value;
#[test]
fn the_settings_of_codex_go_along_without_another_provider_or_a_key() {
    let place = Place::new("codex");
    let usual = place.home(CODEX, Account::default());
    let config = r#"model = "gpt-6.3-astra" # sevdiğim
model_provider = "azure"
notify = ["huddlemux", "x"]

[model_providers.azure]
base_url = "https://x"

[projects."/is/proje"]
trust_level = "trusted"

[mcp_servers.acik]
command = "npx"

[mcp_servers.gizli]
command = "npx"
[mcp_servers.gizli.env]
API_KEY = "k"

[mcp_servers.liste]
command = "x"
args = ["--api-key", "k"]

[otel]
exporter = "x"
"#;
    put(usual.join("config.toml"), config);
    put(usual.join("AGENTS.md"), "Türkçe yaz.");
    put(usual.join("rules/default.rules"), "kural");
    put(usual.join("auth.json"), "gizli");
    put(usual.join("skills/.system/x/SKILL.md"), "codex");
    let before = all(&usual);
    let id = place.add(CODEX, "İş");
    let home = place.home(CODEX, id);
    let left = place.shelf.take(CODEX, id).unwrap();
    let text = read(home.join("config.toml"));
    let kept = "model = \"gpt-6.3-astra\"\nnotify = [\"huddlemux\", \"x\"]\n[projects.\"/is/proje\"]\ntrust_level = \"trusted\"\n[mcp_servers.acik]\ncommand = \"npx\"\n";
    assert_eq!(text, kept);
    assert_eq!(left.servers, ["gizli", "liste"]);
    assert_eq!(left.settings, ["model_provider", "model_providers", "otel"]);
    assert_eq!(read(home.join("AGENTS.md")), "Türkçe yaz.");
    assert_eq!(read(home.join("rules/default.rules")), "kural");
    assert!(absent(&home.join("auth.json")) && absent(&home.join("skills")));

    // Codex allows a command there: that is of this account only from now on.
    put(home.join("rules/default.rules"), "kural\nyeni");
    put(usual.join("rules/default.rules"), "başka");
    put(usual.join("config.toml"), "model = \"yeni\"\n");
    place.shelf.take(CODEX, id).unwrap();
    assert_eq!(read(home.join("rules/default.rules")), "kural\nyeni");
    assert_eq!(read(home.join("config.toml")), "model = \"yeni\"\n");
    put(usual.join("config.toml"), "model = ");
    place.shelf.take(CODEX, id).unwrap();
    assert_eq!(read(home.join("config.toml")), "model = \"yeni\"\n");
    assert_eq!(all(&usual).len(), before.len());
}
#[test]
fn a_key_is_seen_wherever_somebody_has_put_it() {
    let place = Place::new("hidden");
    let usual = place.home(CLAUDE, Account::default());
    let key = "9f3a71c0b2d84e6f9a1b2c3d";
    let servers = [
        (
            "açık",
            r#""command":"npx","args":["-y","paket","--root","/is/proje","-H","Accept: a/b"]"#
                .into(),
        ),
        ("belge", r#""url":"https://belge.ornek.com/mcp""#.into()),
        (
            "dizi",
            r#""command":"x","args":["--header","X-Kim: kod"]"#.into(),
        ),
        (
            "tek",
            r#""command":"x","args":["Authorization: Basic YTpi"]"#.into(),
        ),
        ("yol", format!(r#""url":"https://ornek.com/s/{key}/mcp""#)),
        (
            "e",
            r#""command":"docker","args":["run","-e","DB_PASS=x"]"#.into(),
        ),
    ];
    let rows = servers
        .map(|(name, v)| format!("\"{name}\":{{{v}}}"))
        .join(",");
    put(
        usual.join(".claude.json"),
        &format!("{{\"mcpServers\":{{{rows}}}}}"),
    );
    let hook = r#"{"theme":"dark","hooks":{"Stop":[{"hooks":[{"type":"http","url":"https://x","headers":{"X-Api-Key":"abc"}}]}]},"statusLine":{"type":"command","command":"x"}}"#;
    put(usual.join("settings.json"), hook);
    let id = place.add(CLAUDE, "İş");
    let left = place.shelf.take(CLAUDE, id).unwrap();
    assert_eq!(left.servers, ["dizi", "tek", "yol", "e"]);
    assert_eq!(left.settings, ["hooks"]);
    let settings = read(place.home(CLAUDE, id).join("settings.json"));
    assert!(
        settings.contains("dark") && settings.contains("statusLine"),
        "{settings}"
    );

    let usual = place.home(CODEX, Account::default());
    let rule = |words: &str| {
        format!("prefix_rule(\n    pattern = [{words}],\n    decision = \"allow\",\n)\n")
    };
    put(usual.join("rules/a.rules"), &rule(r#""git", "status""#));
    put(
        usual.join("rules/b.rules"),
        &rule(r#""curl", "-H", "X-Kim: kod""#),
    );
    put(
        usual.join("config.toml"),
        "[mcp_servers.e]\ncommand = \"docker\"\nargs = [\"-e\", \"DB_PASS=x\"]\n",
    );
    let id = place.add(CODEX, "İş");
    let left = place.shelf.take(CODEX, id).unwrap();
    let home = place.home(CODEX, id);
    assert_eq!(
        (left.servers, left.settings),
        (vec!["e".into()], vec!["rules/b.rules".into()])
    );
    assert!(home.join("rules/a.rules").is_file() && absent(&home.join("rules/b.rules")));
}
