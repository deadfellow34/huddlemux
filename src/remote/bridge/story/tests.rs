use super::*;
use crate::json;

fn tool() -> Tool {
    Tool {
        id: "t1".into(),
        name: "ADI".into(),
        kind: "Bash".into(),
        detail: "cargo test --token=abc".into(),
        status: "Hata".into(),
        input: "cargo test --token=abc\n  --all".into(),
        output: "error: 1 test failed".into(),
        reason: "Sorulmadı".into(),
        patch: "--- a/x.rs\n+++ b/x.rs\n@@ -1,1 +1,1 @@\n-a\n+b".into(),
        duration: Some(5200),
        exit: Some(101),
    }
}
fn entry(part: Part) -> Entry {
    Entry {
        user: false,
        part,
        at: Some(7),
        pictures: 2,
        sent: Vec::new(),
        mark: Some("m-1".into()),
    }
}
fn read(row: &str) -> Value<'_> {
    json::parse(row.as_bytes()).unwrap()
}

#[test]
fn an_abort_is_a_status_and_never_an_assistant_message() {
    for steps in [Steps::Names, Steps::Short, Steps::Full] {
        let wire = encode(&entry(Part::Stopped), Some(steps));
        let row = read(&wire);
        assert!(row["stopped"].yes());
        assert!(row["text"].text().is_empty());
    }
}

fn whole(tool: &Tool) -> String {
    step(tool, Steps::Full.room())
}

/// Byte for byte what a window until 0.12.0 gets of a sub-agent.
#[test]
fn a_window_that_does_not_ask_gets_what_it_always_got() {
    let step = |t: Tool| encode(&entry(Part::Step(Box::new(t))), None);
    assert_eq!(
        step(tool()),
        r#"{"user":false,"at":7,"step":{"id":"t1","kind":"Bash","detail":"","status":"Hata","duration":5200,"exit":null}}"#
    );
    let command = Tool {
        kind: "commandExecution".into(),
        detail: "ls".into(),
        ..tool()
    };
    assert!(
        step(command).ends_with(r#""detail":"ls","status":"Hata","duration":5200,"exit":101}}"#)
    );
    let plan = Part::Plan(vec!["Bak".into(), "token=abc".into()]);
    assert_eq!(
        encode(&entry(plan), None),
        r#"{"user":false,"at":7,"plan":["Bak",""]}"#
    );
    assert_eq!(
        encode(&entry(Part::Thought("Neden?\nBakayım".into())), None),
        r#"{"user":false,"at":7,"thought":"Neden?\nBakayım"}"#
    );
    for asked in [r#"{}"#, r#"{"steps":true}"#, r#"{"steps":"hepsi"}"#] {
        assert_eq!(Steps::asked(&read(asked)), None)
    }
}

#[test]
fn names_say_nothing_of_the_contents_and_full_says_all() {
    let part = Part::Step(Box::new(tool()));
    let names = encode(&entry(part.clone()), Some(Steps::Names));
    for held in ["abc", "failed", "Sorulmadı", "x.rs", "101", "ADI"] {
        assert!(!names.contains(held), "{held}: {names}")
    }
    let v = read(&names);
    assert_eq!((v["pictures"].number(), v["mark"].text()), (Some(2), "m-1"));

    let full = encode(&entry(part), Some(Steps::Full));
    let v = read(&full);
    let (step, tool) = (&v["step"], tool());
    for (name, text) in [
        ("id", tool.id),
        ("kind", tool.kind),
        // It holds a secret, and this line can go on to a phone.
        ("detail", String::new()),
        ("status", tool.status),
        ("input", tool.input),
        ("output", tool.output),
        ("reason", tool.reason),
        ("patch", tool.patch),
    ] {
        assert_eq!(step[name].text(), text, "{name}")
    }
    assert_eq!(
        (step["exit"].number(), step["duration"].number()),
        (Some(101), Some(5200))
    );
    let plan = encode(
        &entry(Part::Plan(vec!["token=abc".into()])),
        Some(Steps::Full),
    );
    assert_eq!(read(&plan)["plan"].items()[0].text(), "token=abc");
}

#[test]
fn a_step_without_contents_stays_short() {
    let tool = Tool {
        id: "t".into(),
        kind: "Read".into(),
        ..Default::default()
    };
    assert_eq!(
        whole(&tool),
        r#"{"id":"t","kind":"Read","detail":"","status":"","duration":null,"exit":null}"#
    )
}

#[test]
fn long_contents_are_cut_and_show_no_sign_that_turns_the_text() {
    let long = Tool {
        input: format!("baş {}", "ş".repeat(1 << 20)),
        output: format!("{}\n son", "ş\"\n".repeat(1 << 20)),
        patch: format!(
            "--- a/x\n+++ b/x\n@@ -0,0 +1,{} @@\n{}",
            1 << 20,
            "+\"\\\n".repeat(1 << 20)
        ),
        detail: "x\u{202e}y\u{1b}".repeat(9000),
        reason: "\u{202e}geri".into(),
        ..tool()
    };
    let row = whole(&long);
    assert!(row.len() < 256 * 1024, "{}", row.len());
    let v = read(&row);
    assert!(v["input"].text().starts_with("baş ş") && v["input"].text().ends_with("kısaltıldı."));
    assert!(v["output"].text().ends_with("\n son"));
    let patch = v["patch"].text();
    assert!(patch.len() <= 64 * 1024 && patch.contains("\nortak-count 1048576 0\n@@"));
    let short = step(&long, Steps::Short.room());
    let v = read(&short);
    let size = |name: &str| v[name].text().len();
    assert!(size("output") <= 4096 && size("patch") <= 16 * 1024 && size("input") <= 4096);
    let output = v["output"].text();
    assert!(output.starts_with("… Önceki") && output.ends_with("\n son"));
    assert_eq!(output.matches("Önceki").count(), 1);
    assert!(
        !row.contains('\u{202e}') && !row.contains("\\u001b"),
        "{}",
        v["reason"].text()
    );
}

#[test]
fn one_row_always_goes_along_and_the_next_ones_while_they_fit() {
    let mut room = Room::of(None);
    assert!(room.takes(1 << 20) && !room.takes(1));
    let mut room = Room::of(None);
    let count = (0..999).take_while(|_| room.takes(10)).count();
    assert_eq!(count, 100);
    let mut room = Room::of(Some(Steps::Names));
    let count = (0..999).take_while(|_| room.takes(100 * 1024)).count();
    assert_eq!(count, 5);
}
