//! The quick list reads the numbers of a chat only in part.
use super::*;
use crate::{archive::ledger::catch_up, chat::Chat, model::Tokens};

struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn home(name: &str) -> Home {
    let id = cache::hash(SystemTime::now());
    let dir = env::temp_dir().join(format!("hmux-{name}-{id}"));
    fs::create_dir_all(&dir).unwrap();
    Home(dir)
}
/// The chat as a list gives it, after a scan that keeps nothing in the home of the user.
fn listed(index: &mut Index) -> Chat {
    scan(index);
    let all = Filter {
        all: true,
        ..Default::default()
    };
    let report = index.snapshot(&all, 0, time::now());
    assert_eq!(report.sessions.len(), 1);
    Chat::snapshot(&report.sessions[0]).unwrap()
}
fn sum(t: Tokens) -> (u64, u64, u64) {
    (t.input, t.output, t.read)
}

#[test]
fn a_claude_chat_from_the_list_has_used_what_its_whole_log_says() {
    let home = home("partial");
    let project = home.0.join("claude/projects/-proje");
    fs::create_dir_all(project.join("a/subagents")).unwrap();
    let cwd = json::quote(home.0.to_str().unwrap());
    let says = |id: u32, fresh: u32, read: u32, written: u32, output: u32, more: &str| {
        format!(
            r#"{{"type":"assistant","sessionId":"a","cwd":{cwd},{more}"timestamp":"2026-12-20T07:{id:02}:00.000Z","message":{{"id":"m{id}","model":"claude-haiku-5-5","usage":{{"input_tokens":{fresh},"cache_read_input_tokens":{read},"cache_creation_input_tokens":{written},"output_tokens":{output}}},"content":[{{"type":"text","text":"Tamam"}}]}}}}
"#
        )
    };
    // The numbers of a recorded chat. Each block of an answer has a row with the same id.
    let first = says(1, 2, 13573, 11902, 166, "");
    let rows = [
        first.clone(),
        first,
        says(2, 4, 34497, 3992, 95, ""),
        says(3, 2, 38489, 12, 8, ""),
    ];
    fs::write(project.join("a.jsonl"), rows.concat()).unwrap();
    let mut index = index(&home.0);
    let mut chat = listed(&mut index);
    assert_eq!(sum(chat.stats.tokens), (0, 0, 0), "only a part is known");
    assert_eq!(chat.context, Some(38503), "the last call fills the context");
    catch_up(&mut chat);
    assert_eq!(sum(chat.stats.tokens), (102_473, 269, 86_559));

    let agent = says(4, 5, 0, 0, 5, r#""isSidechain":true,"agentId":"b","#);
    fs::write(project.join("a/subagents/agent-b.jsonl"), agent).unwrap();
    let mut chat = listed(&mut index);
    catch_up(&mut chat);
    assert_eq!((chat.stats.tokens.input, chat.stats.sub), (102_478, 10));
    // What the assistant has told since is not counted anew.
    chat.stats.tokens.total = 7;
    catch_up(&mut chat);
    assert_eq!(chat.stats.tokens.total, 7);
}

#[test]
fn a_codex_chat_from_the_list_counts_on_where_codex_does() {
    let home = home("partial-codex");
    let day = home.0.join("codex/sessions/2026/12/20");
    fs::create_dir_all(&day).unwrap();
    let cwd = json::quote(home.0.to_str().unwrap());
    let head = |id: &str, more: &str| {
        format!(
            r#"{{"timestamp":"2026-12-20T07:00:00Z","type":"session_meta","payload":{{"id":"{id}","cwd":{cwd}{more}}}}}
"#
        )
    };
    let used = |minute: u32, sum: (u64, u64), last: (u64, u64)| {
        let usage = |(input, output): (u64, u64)| {
            format!(
                r#"{{"input_tokens":{input},"cached_input_tokens":0,"output_tokens":{output},"total_tokens":{}}}"#,
                input + output
            )
        };
        format!(
            r#"{{"timestamp":"2026-12-20T07:{minute:02}:00Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{},"last_token_usage":{}}}}}}}
"#,
            usage(sum),
            usage(last)
        )
    };
    let rows = head("a1", "") + &used(1, (100, 5), (100, 5)) + &used(2, (350, 15), (250, 10));
    fs::write(day.join("rollout-a1.jsonl"), rows).unwrap();
    let more =
        r#","session_id":"a1","source":{"subagent":{"thread_spawn":{"parent_thread_id":"a1"}}}"#;
    fs::write(
        day.join("rollout-b1.jsonl"),
        head("b1", more) + &used(3, (5000, 9), (5000, 9)),
    )
    .unwrap();
    let mut chat = listed(&mut index(&home.0));
    assert_eq!(chat.context, Some(260));
    catch_up(&mut chat);
    // The sub-agent has a sum of its own, so that of the chat has to go on without it.
    assert_eq!(chat.stats.tokens.input, 350);
    let mut hud = crate::hud::Hud::new(&chat, &Default::default());
    let told = br#"{"total":{"totalTokens":460,"inputTokens":440,"outputTokens":20},"last":{"totalTokens":100,"inputTokens":90,"outputTokens":10}}"#;
    hud.codex_usage(&json::parse(told).unwrap());
    assert_eq!(hud.stats.tokens.input, 440);
}

#[test]
fn the_kept_quick_list_knows_the_last_call_and_that_others_are_missing() {
    let home = home("partial-kept");
    let call = |at: i64, input: u64| crate::model::Call {
        at,
        model: "claude-haiku-5-5".into(),
        key: Some(input),
        tokens: Tokens {
            input,
            total: input,
            ..Default::default()
        },
    };
    let mut whole = Log::empty(Provider::Claude);
    whole.calls = vec![call(1, 10), call(2, 20), call(3, 30)];
    let mut part = Log::empty(Provider::Claude);
    part.calls = vec![call(3, 30)];
    part.partial = true;
    let mut one = Log::empty(Provider::Claude);
    one.calls = vec![call(1, 10)];
    let file = home.0.join("kept.idx");
    cache::save(&file, [(1, &whole), (2, &part), (3, &one)].into_iter()).unwrap();
    let read = |quick| {
        let kept = cache::load(&file, quick).unwrap();
        [1, 2, 3].map(|id| {
            let item = &kept[&id];
            let last = item.calls.last().unwrap().tokens.input;
            (item.calls.len(), last, item.partial)
        })
    };
    assert_eq!(read(true), [(1, 30, true), (1, 30, true), (1, 10, false)]);
    assert_eq!(read(false), [(3, 30, false), (1, 30, true), (1, 10, false)]);
}
