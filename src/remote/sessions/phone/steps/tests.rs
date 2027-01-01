use super::*;
use crate::remote::bridge::story::{Kept, Steps};

const DIR: &str = if cfg!(windows) {
    "C:/iş/kargo"
} else {
    "/iş/kargo"
};

fn tool(kind: &str, input: &str) -> Tool {
    Tool {
        id: "t1".into(),
        kind: kind.into(),
        input: input.into(),
        output: "bitti".into(),
        ..Default::default()
    }
}
/// The step as a running answer tells it.
fn told(tool: &Tool) -> String {
    let mut kept = Kept::default();
    kept.step(&shown(tool));
    let (fields, _) = kept.since(0, Steps::Short);
    let fields = news(&fields, Path::new(DIR)).unwrap();
    let all = format!("{{{}}}", fields.strip_suffix(',').unwrap());
    let all = json::parse(all.as_bytes()).unwrap();
    assert_eq!(all["told"].number(), Some(1));
    assert!(matches!(all["left"], Value::Bool(false)));
    assert_eq!(all["entries"].items().len(), 1);
    all["entries"].items()[0]["step"].encode()
}
fn about(kind: &str, input: &str) -> String {
    let step = told(&tool(kind, input));
    json::parse(step.as_bytes()).unwrap()["about"].text().into()
}

#[test]
fn the_command_of_each_assistant_is_shown_with_what_it_printed() {
    let script = "export LANG=tr\ncargo test \\\n  --locked";
    // Claude Code, Codex and Antigravity.
    for kind in ["Bash", "PowerShell", "commandExecution", "execute"] {
        let step = told(&tool(kind, script));
        let v = json::parse(step.as_bytes()).unwrap();
        assert_eq!(v["about"].text(), "cargo test \\ --locked", "{kind}");
        assert_eq!(v["input"].text(), script, "{kind}");
        assert_eq!(v["output"].text(), "bitti", "{kind}");
    }
}

#[test]
fn a_file_is_named_from_the_folder_of_the_chat_on() {
    let inside = format!("{DIR}/src/a b.rs");
    for kind in [
        "Read",
        "Write",
        "Edit",
        "read",
        "edit",
        "write",
        "imageView",
    ] {
        assert_eq!(about(kind, &inside), "src/a b.rs", "{kind}")
    }
    // Elsewhere its name says enough. All of the path stands in the step.
    let outside = if cfg!(windows) {
        r"D:\başka\yer\not.md"
    } else {
        "/başka/yer/not.md"
    };
    assert_eq!(about("Read", outside), "not.md");
    assert_eq!(about("Read", "src/a.rs"), "src/a.rs");
    assert_eq!(about("Read", DIR), "kargo");
    let two = format!("{DIR}/a.rs → {DIR}/b.rs\n{DIR}/c.rs\n{DIR}/d.rs");
    assert_eq!(about("fileChange", &two), "a.rs → b.rs ve 2 dosya daha");
    let many = format!("{DIR}/uzun bir ad.rs\n").repeat(300);
    assert_eq!(
        about("fileChange", &many),
        "uzun bir ad.rs ve diğer dosyalar"
    );
    let step = told(&tool("Read", outside));
    let v = json::parse(step.as_bytes()).unwrap();
    assert_eq!(v["input"].text(), outside);
    // What was read is not told, only what was read.
    assert!(!v["output"].exists());
}

#[test]
fn a_search_says_what_was_looked_for() {
    assert_eq!(about("Grep", "fn main\n/iş/kargo/src"), "fn main");
    assert_eq!(about("webSearch", "rust 2024\nedition"), "rust 2024");
    assert_eq!(
        about("fetch", "https://doc.rust-lang.org/"),
        "https://doc.rust-lang.org/"
    );
}

#[test]
fn another_tool_is_named_without_what_it_was_given() {
    let step = told(&tool("MCP", "depo · sil\n{\"id\":7}"));
    let v = json::parse(step.as_bytes()).unwrap();
    assert_eq!(v["about"].text(), "depo · sil");
    assert!(!v["input"].exists() && !v["output"].exists(), "{step}");
    // The assistant has words of its own for it.
    let mut agent = tool("agent", "Bütün depoyu tara");
    agent.detail = "Araştırmacı".into();
    let step = told(&agent);
    assert!(
        step.contains("Araştırmacı") && !step.contains("tara"),
        "{step}"
    );
    // Antigravity has a name for a tool that is not known here, and nothing else.
    let bare = Tool {
        id: "t1".into(),
        kind: "execute".into(),
        name: "capture_page".into(),
        ..Default::default()
    };
    assert!(told(&bare).contains(r#""detail":"capture_page""#));
}

#[test]
fn what_signs_somebody_in_is_hidden_in_every_part_of_a_step() {
    let mut step = tool(
        "Bash",
        "curl -H 'Authorization: Bearer abcdef0123456789abcdef'",
    );
    step.output = "password=cokgizli42".into();
    step.detail = "--token=cokgizli42".into();
    step.patch = "+++ b/cokgizli42".into();
    step.reason = "cokgizli42".into();
    let step = told(&step);
    for secret in ["abcdef0123456789", "cokgizli42", "patch", "reason"] {
        assert!(!step.contains(secret), "{secret}: {step}")
    }
    assert!(step.contains("curl") && step.contains(crate::secrets::MARK));
}

#[test]
fn a_command_that_prints_a_secret_is_shown_without_its_output() {
    let mut step = tool("Bash", "cd kargo && openssl rand -hex 32");
    step.output = "gizli4271\n".into();
    let v = told(&step);
    let v = json::parse(v.as_bytes()).unwrap();
    assert_eq!(v["input"].text(), step.input);
    assert_eq!(v["output"].text(), private::WITHHELD);
    // Without one there is nothing to say about it.
    step.output.clear();
    assert!(!told(&step).contains("output"));
    // Other commands can print a key too.
    let mut step = tool("commandExecution", "./anahtar.sh");
    step.output = "9f86d081884c7d659a2feaa0c55ad0159f86d081\n".into();
    assert!(!told(&step).contains("9f86"));
}

#[test]
fn a_step_stays_small_however_much_a_command_says() {
    let mut step = tool("Bash", &"echo ığüş ".repeat(2000));
    let long = told(&step);
    let v = json::parse(long.as_bytes()).unwrap();
    assert!(v["about"].text().chars().count() <= LINE);
    assert!(v["input"].text().len() <= 4096);
    // What the missing end of a command does is not known.
    assert_eq!(v["output"].text(), private::WITHHELD);
    step.input = "ls".into();
    step.output = format!("ilk\n{}son", "satır ı\n".repeat(4000));
    let step = told(&step);
    let v = json::parse(step.as_bytes()).unwrap();
    assert!(v["output"].text().len() <= OUTPUT);
    // Of an output the end counts.
    assert!(v["output"].text().ends_with("son") && !v["output"].text().contains("ilk"));
}

#[test]
fn a_file_step_without_a_path_does_not_tell_what_was_to_be_written() {
    for input in [
        // Claude Code without `file_path`, Codex with another kind of patch, an ACP assistant.
        "Write\n{\"content\":\"GIZLI\"}",
        "*** Begin Patch\n+GIZLI\n*** End Patch",
        "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+GIZLI",
        &format!("{DIR}/a.rs\nconst GIZLI: u8 = 1;"),
        "Edit\nDB_HOST=GIZLI",
        "GIZLI not",
        "// GIZLI",
        "GIZLI: evet",
    ] {
        for kind in ["Write", "fileChange", "edit"] {
            let step = told(&tool(kind, input));
            assert!(!step.contains("GIZLI"), "{step}");
            assert!(!step.contains("about") && !step.contains("input"), "{step}")
        }
    }
    for path in ["src/[id]/+page.svelte", "@types/a.d.ts"] {
        assert_eq!(about("Edit", path), path)
    }
    // On Windows this is an absolute path outside the chat, on Unix a relative name.
    let path = r"C:\iş\a.rs";
    assert_eq!(
        about("Edit", path),
        if cfg!(windows) { "a.rs" } else { path }
    );
    let step = told(&tool("Edit", path));
    assert_eq!(json::parse(step.as_bytes()).unwrap()["input"].text(), path);
}

#[test]
fn what_a_tool_gave_back_is_told_only_of_a_command() {
    // Antigravity calls every tool that nobody knows here a command.
    let step = told(&Tool {
        id: "t1".into(),
        kind: "execute".into(),
        name: "view_file".into(),
        output: "GIZLI".into(),
        ..Default::default()
    });
    assert!(
        step.contains("view_file") && !step.contains("GIZLI"),
        "{step}"
    )
}

#[test]
fn what_is_no_name_is_not_told_as_one() {
    // A thought, the task of a helper, a permission and what a picture is to show.
    for kind in ["think", "agent", "permissions", "imageGeneration", "other"] {
        let step = told(&tool(kind, "GIZLI"));
        assert!(!step.contains("GIZLI"), "{kind}: {step}")
    }
    for kind in ["MCP", "mcpToolCall", "dynamicToolCall", "Araç"] {
        assert_eq!(about(kind, "depo · sil\n{\"id\":7}"), "depo · sil")
    }
}
