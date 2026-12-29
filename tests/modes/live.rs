//! Another model or effort for a Claude Code chat.
use super::*;

/// Every message ends at once.
fn play(more: &str) -> String {
    let scene = r#"[{"init":{"model":"claude-x"}},{"type":"result","subtype":"success","session_id":"$session","result":"tamam","usage":{}}]"#;
    let scenes = [scene; 6].join(",");
    format!(r#"{{{more}"scenes":[{scenes}]}}"#)
}
/// Sends with this model and effort.
fn send(stage: &mut Stage, model: Option<&str>, effort: Option<&str>) {
    let own = |pick: Option<&str>| pick.map(str::to_owned);
    (stage.chat.model, stage.chat.effort) = (own(model), own(effort));
    stage.send("dene").unwrap();
    assert_eq!(stage.window.text, "tamam");
}
/// What every process was started with: model, effort and whether ultracode was on.
fn started(stage: &Stage) -> Vec<[String; 3]> {
    let argv = stage.file("argv");
    let read = |line: &str| {
        let v = json::parse(line.as_bytes()).unwrap();
        let words: Vec<_> = v.items().iter().map(Value::text).collect();
        let flag = |name: &str| {
            let at = words.iter().position(|word| *word == name);
            at.map_or("", |at| words[at + 1]).to_owned()
        };
        let ultra = flag("--settings").contains("ultracode");
        [flag("--model"), flag("--effort"), ultra.to_string()]
    };
    argv.lines().map(read).collect()
}
fn picks(rows: &[[&str; 3]]) -> Vec<[String; 3]> {
    rows.iter().map(|row| row.map(str::to_owned)).collect()
}

#[test]
fn a_changed_subagent_limit_resumes_the_same_chat_once() {
    let name = "live::a_changed_subagent_limit_resumes_the_same_chat_once";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("")) else {
        return;
    };
    stage.send("bir").unwrap();
    let id = stage.chat.id.clone().unwrap();
    for (limit, starts) in [(5, 2), (5, 2), (20, 3), (0, 4)] {
        stage.chat.subagent_limit = std::num::NonZeroU8::new(limit);
        stage.send("dene").unwrap();
        assert_eq!(stage.chat.id.as_ref(), Some(&id));
        assert_eq!(stage.starts(), starts);
    }
}

#[test]
fn another_context_size_resumes_the_same_chat_once() {
    let name = "live::another_context_size_resumes_the_same_chat_once";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("")) else {
        return;
    };
    stage.send("bir").unwrap();
    let id = stage.chat.id.clone().unwrap();
    for (window, starts) in [
        (Some(600_000), 2),
        (Some(600_000), 2),
        (Some(1_000_000), 3),
        (None, 4),
    ] {
        stage.chat.requested_window = window;
        stage.send("dene").unwrap();
        assert_eq!(
            (stage.chat.id.as_ref(), stage.starts()),
            (Some(&id), starts)
        );
    }
    let argv = stage.file("argv");
    let resumed = argv
        .lines()
        .filter(|line| line.contains(&format!("\"{id}\"")));
    assert_eq!(resumed.count(), 3, "{argv}");
}

#[test]
fn another_model_or_effort_needs_no_new_process() {
    let name = "live::another_model_or_effort_needs_no_new_process";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("")) else {
        return;
    };
    send(&mut stage, None, None);
    send(&mut stage, Some("opus"), Some("max"));
    send(&mut stage, Some("sonnet"), Some("max"));
    assert_eq!(stage.starts(), 1);
    let models = stage.wire("set_model");
    let models: Vec<_> = models.iter().map(|l| part(l, &["request"])).collect();
    let model = |name: &str| format!(r#"{{"subtype":"set_model","model":"{name}"}}"#);
    assert_eq!(models, [model("opus"), model("sonnet")]);
    let settings = |stage: &Stage| {
        let lines = stage.wire("apply_flag_settings");
        let lines = lines.iter().map(|l| part(l, &["request", "settings"]));
        lines.collect::<Vec<_>>()
    };
    assert_eq!(settings(&stage), [r#"{"effortLevel":"max"}"#]);
    // Only a new process forgets a level, and only that forgets a model.
    send(&mut stage, Some("sonnet"), Some("ultracode"));
    send(&mut stage, Some("sonnet"), Some("low"));
    assert_eq!(
        settings(&stage)[1],
        r#"{"effortLevel":"low","ultracode":false}"#
    );
    send(&mut stage, None, Some("low"));
    let rows = [
        ["", "", "false"],
        ["sonnet", "", "true"],
        ["", "low", "false"],
    ];
    assert_eq!(started(&stage), picks(&rows));
}

#[test]
fn a_model_or_effort_that_was_typed_is_the_choice_of_the_chat() {
    let name = "live::a_model_or_effort_that_was_typed_is_the_choice_of_the_chat";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("")) else {
        return;
    };
    for (text, model, effort) in [
        ("/model sonnet", Some("sonnet"), None),
        ("/effort low", Some("sonnet"), Some("low")),
        ("/model claude-x-9", Some("claude-x-9"), Some("low")),
        ("/model default", None, Some("low")),
        // Neither of these changes anything.
        ("Yaz: /model sonnet", None, Some("low")),
    ] {
        stage.send(text).unwrap();
        let now = (stage.chat.model.as_deref(), stage.chat.effort.as_deref());
        assert_eq!(now, (model, effort), "{text}");
    }
    // The assistant has it already, so it is not told once more.
    assert!(stage.wire("set_model").is_empty() && stage.wire("apply_flag").is_empty());
    send(&mut stage, Some("opus"), Some("low"));
    assert_eq!(stage.wire("set_model").len(), 1);
    assert_eq!(stage.starts(), 1);
}

#[test]
fn ultracode_stays_beside_the_level_in_a_running_process() {
    let name = "live::ultracode_stays_beside_the_level_in_a_running_process";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("")) else {
        return;
    };
    for effort in ["low+ultracode", "high+ultracode", "high", "high+ultracode"] {
        send(&mut stage, None, Some(effort));
    }
    assert_eq!(started(&stage), picks(&[["", "low", "true"]]));
    let lines = stage.wire("apply_flag_settings");
    let lines: Vec<_> = lines
        .iter()
        .map(|l| part(l, &["request", "settings"]))
        .collect();
    let both = |on: bool| format!(r#"{{"effortLevel":"high","ultracode":{on}}}"#);
    assert_eq!(lines, [both(true), both(false), both(true)]);
}

#[test]
fn a_level_that_claude_code_leaves_out_needs_a_new_process() {
    let name = "live::a_level_that_claude_code_leaves_out_needs_a_new_process";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play(r#""ignores":"max","#)) else {
        return;
    };
    send(&mut stage, None, Some("low"));
    send(&mut stage, None, Some("max"));
    send(&mut stage, None, Some("max"));
    let rows = [["", "low", "false"], ["", "max", "false"]];
    assert_eq!(started(&stage), picks(&rows));
}

#[test]
fn a_model_that_is_refused_or_not_answered_needs_a_new_process() {
    let name = "live::a_model_that_is_refused_or_not_answered_needs_a_new_process";
    let answers = r#""answers":{"set_model":[{"error":"restricted"},"silent"]},"#;
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play(answers)) else {
        return;
    };
    send(&mut stage, None, None);
    for model in ["opus", "sonnet"] {
        send(&mut stage, Some(model), None);
        assert!(stage.window.told.is_empty());
    }
    let rows = [
        ["", "", "false"],
        ["opus", "", "false"],
        ["sonnet", "", "false"],
    ];
    assert_eq!(started(&stage), picks(&rows));
    assert_eq!(
        stage.file("argv").matches(r#""--resume", "demo""#).count(),
        2
    );
}

#[test]
fn a_chat_that_went_on_in_a_terminal_is_read_anew() {
    let name = "live::a_chat_that_went_on_in_a_terminal_is_read_anew";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("")) else {
        return;
    };
    // There is nothing to forget yet.
    stage.engine.outgrow();
    send(&mut stage, None, None);
    send(&mut stage, None, None);
    assert_eq!(stage.starts(), 1);
    stage.engine.outgrow();
    send(&mut stage, None, None);
    send(&mut stage, None, None);
    assert_eq!(stage.starts(), 2);
    let resumed = stage.file("argv").matches(r#""--resume", "demo""#).count();
    assert_eq!(resumed, 1);
}

#[test]
fn a_background_chat_starts_again_for_another_model() {
    let name = "live::a_background_chat_starts_again_for_another_model";
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play("")) else {
        return;
    };
    stage.chat.background = true;
    send(&mut stage, None, None);
    send(&mut stage, Some("opus"), None);
    assert_eq!(stage.starts(), 2);
    assert!(stage.wire("set_model").is_empty());
}
