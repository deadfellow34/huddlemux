//! Reads Antigravity CLI's on-disk `transcript.jsonl` into Huddlemux story entries
//! (user turns, thinking summaries, tool calls, and assistant replies).
use super::{Draft, Part};
use crate::{
    chat::{antigravity_user_text, logged},
    json::Value,
    stream::Tool,
};

#[derive(Default)]
pub(super) struct Reader;

impl Reader {
    pub(super) fn row(&mut self, draft: &mut Draft, row: &Value<'_>) {
        let at = logged(row);
        match row["type"].text() {
            "USER_INPUT" => {
                let text = antigravity_user_text(row["content"].text());
                if !text.is_empty() {
                    draft.say(true, text, at);
                }
            }
            "PLANNER_RESPONSE" => {
                let thinking = row["thinking"].text().trim();
                if !thinking.is_empty() {
                    draft.note(Part::Thought, thinking, at);
                }
                let step_index = row["step_index"].number::<u64>().unwrap_or(0);
                for (i, call) in row["tool_calls"].items().iter().enumerate() {
                    if let Some(tool) = parse_call(call, step_index, i) {
                        draft.step(tool, at);
                    }
                }
                let text = row["content"].text().trim();
                if !text.is_empty() {
                    draft.say(false, text, at);
                }
            }
            _ => {}
        }
    }
}

fn parse_call(call: &Value<'_>, step_index: u64, idx: usize) -> Option<Tool> {
    let raw_name = call["name"].text();
    if raw_name.is_empty() || raw_name == "update_steps" {
        return None;
    }
    let args = &call["args"];
    let (kind, name, detail, input) = match raw_name {
        "run_command" => {
            let cmd = unquote(args["CommandLine"].text());
            let summary = unquote(args["toolSummary"].text());
            let detail = if summary.is_empty() {
                first_line(&cmd)
            } else {
                summary
            };
            ("execute", "Komut", detail, cmd)
        }
        "read_file" => {
            let path = unquote(args["Path"].text());
            ("read", "Oku", basename(&path), path)
        }
        "edit_file" => {
            let path = unquote(args["Path"].text());
            ("edit", "Düzenle", basename(&path), path)
        }
        "write_file" => {
            let path = unquote(args["Path"].text());
            ("write", "Yaz", basename(&path), path)
        }
        "search_web" => {
            let q = unquote(args["query"].text());
            ("search", "Web arama", first_line(&q), q)
        }
        "invoke_subagent" => {
            let role = unquote(args["Role"].text());
            let kind_name = unquote(args["TypeName"].text());
            let detail = if !role.is_empty() { role } else { kind_name };
            let prompt = unquote(args["Prompt"].text());
            ("agent", "Alt ajan", first_line(&detail), prompt)
        }
        "run_workflow" => {
            let desc = unquote(args["Description"].text());
            ("agent", "İş akışı", first_line(&desc), desc)
        }
        "send_message" => {
            let msg = unquote(args["Message"].text());
            ("agent", "Ajan mesajı", first_line(&msg), msg)
        }
        "manage_task" => {
            let act = unquote(args["Action"].text());
            ("execute", "Görev", act, String::new())
        }
        "ask_question" => ("ask", "Soru", String::new(), String::new()),
        other => ("execute", other, String::new(), String::new()),
    };
    Some(Tool {
        id: format!("agy-{step_index}-{idx}"),
        name: name.to_owned(),
        status: "Tamamlandı".to_owned(),
        kind: kind.to_owned(),
        detail,
        input,
        ..Default::default()
    })
}

fn unquote(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        if let Some(v) = crate::json::parse(s.as_bytes()) {
            let inner = v.text();
            if !inner.is_empty() {
                return inner.to_owned();
            }
        }
        return s[1..s.len() - 1].to_owned();
    }
    s.to_owned()
}

fn first_line(s: &str) -> String {
    let line = s.lines().next().unwrap_or("").trim();
    let mut out: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        out.push('…');
    }
    out
}

fn basename(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::super::{Part, story};
    use crate::{
        chat::Chat,
        connection::{Connection, Profile},
    };
    use std::path::PathBuf;

    #[test]
    fn reads_antigravity_user_thinking_tools_and_reply() {
        let dir = std::env::temp_dir().join(format!("huddlemux-agy-story-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("transcript.jsonl");
        let log = concat!(
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-24T20:56:01Z\",\"content\":\"<USER_REQUEST>\\nmerhaba\\n</USER_REQUEST>\\n<ADDITIONAL_METADATA>x</ADDITIONAL_METADATA>\"}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-24T20:56:02Z\",\"thinking\":\"Checking repo\",\"tool_calls\":[{\"name\":\"read_file\",\"args\":{\"Path\":\"\\\"/tmp/demo.rs\\\"\"}}]}\n",
            "{\"step_index\":2,\"type\":\"GENERIC\",\"created_at\":\"2026-12-24T20:56:03Z\",\"content\":\"file contents\"}\n",
            "{\"step_index\":3,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-24T20:56:04Z\",\"content\":\"Hazır!\"}\n"
        );
        std::fs::write(&file, log).unwrap();
        let mut chat = Chat::at(
            Connection::LocalAcp(Profile::Antigravity),
            PathBuf::from("/tmp"),
            None,
        )
        .unwrap();
        chat.source = Some(file.clone());
        let found = story(&file, &chat, None).unwrap();
        assert_eq!(found.entries.len(), 4);
        assert!(found.entries[0].user);
        assert_eq!(found.entries[0].part, Part::Text("merhaba".into()));
        assert_eq!(found.entries[1].part, Part::Thought("Checking repo".into()));
        assert!(matches!(&found.entries[2].part, Part::Step(t) if t.detail == "demo.rs"));
        assert!(!found.entries[3].user);
        assert_eq!(found.entries[3].part, Part::Text("Hazır!".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn antigravity_ledger_deeds_and_calls_read_transcript_jsonl() {
        let dir = std::env::temp_dir().join(format!("huddlemux-agy-ledger-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("transcript.jsonl");
        let log = concat!(
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-24T20:56:01Z\",\"content\":\"<USER_REQUEST>\\nfix bug\\n</USER_REQUEST>\"}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-24T20:56:06Z\",\"model\":\"gemini-4-neon-high\",\"input_tokens\":1000,\"cache_read_tokens\":500,\"output_tokens\":200,\"tool_calls\":[{\"name\":\"edit_file\",\"args\":{\"Path\":\"\\\"/tmp/a.rs\\\"\"}},{\"name\":\"run_command\",\"args\":{\"CommandLine\":\"\\\"cargo test\\\"\"}}]}\n",
            "{\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-24T20:56:10Z\",\"model\":\"gemini-4-neon-high\",\"input_tokens\":1200,\"cache_read_tokens\":800,\"output_tokens\":150,\"content\":\"Done!\"}\n"
        );
        std::fs::write(&file, log).unwrap();
        let (calls, model, last) = crate::parse::antigravity_calls(&file).unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(model, "gemini-4-neon-high");
        assert!(last > 0);
        assert_eq!(calls[0].tokens.input, 1500);
        assert_eq!(calls[0].tokens.read, 500);
        assert_eq!(calls[0].tokens.output, 200);

        let mut chat = Chat::at(
            Connection::LocalAcp(Profile::Antigravity),
            PathBuf::from("/tmp"),
            None,
        )
        .unwrap();
        chat.id = Some("a123".into());
        chat.remote = Some("remote-agy-1".into());
        chat.source = Some(file.clone());

        let mut ledgers = crate::archive::ledger::Ledgers::default();
        let ledger = ledgers
            .look(&chat, std::time::Duration::from_secs(5))
            .expect("antigravity ledger");
        assert_eq!(ledger.stats.tokens.input, 3500);
        assert_eq!(ledger.stats.tokens.output, 350);
        assert_eq!(ledger.stats.tokens.total, 3850);
        assert_eq!(ledger.calls(), 2);
        assert_eq!(ledger.turns.len(), 1);
        assert_eq!(ledger.turns[0].tools, 2);

        let mut deeds = crate::archive::deeds::Deeds::default();
        let acts = deeds.read(&file, &chat).unwrap();
        assert_eq!(acts.len(), 2);
        assert_eq!(acts[0].files, vec!["/tmp/a.rs"]);
        assert_eq!(acts[1].words, "cargo test");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
