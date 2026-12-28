//! What agy says by itself after a server that it left running has ended.
use super::*;

/// A window that puts the answer together.
struct Reads(crate::subscription::window::Window, String, Vec<Tool>);
impl Reads {
    fn new() -> Self {
        Self(
            crate::subscription::window::Window::new(),
            String::new(),
            Vec::new(),
        )
    }
    fn text(&mut self) -> String {
        std::mem::take(&mut self.1)
    }
}
impl Sink for Reads {
    fn state(&mut self) -> &mut crate::hud::Hud {
        self.0.state()
    }
    fn push(&mut self, text: &str) {
        self.1.push_str(text)
    }
    fn event(&mut self, event: Event) {
        if let Event::Tool(tool) = event {
            self.2.push(tool)
        }
    }
    fn cancelled(&self) -> bool {
        self.0.stopped
    }
}
fn says(text: &str) -> String {
    told(&format!(
        r#"{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{text}"}}}}"#
    ))
}
/// The end of a turn that leaves a server running, as agy 1.6.4 tells it, and the next turn.
fn server(name: &str) -> (PathBuf, Client) {
    let step = |state: &str, more: &str| {
        told(&format!(
            r#"{{"sessionUpdate":"{state}","toolCallId":"c","kind":"execute","title":"npm run dev"{more}}}"#
        ))
    };
    let rows = |rows: &[&str]| {
        format!(
            "cat >> transcript.jsonl <<'ROWS'\n{}\nROWS",
            rows.join("\n")
        )
    };
    let first = rows(&[
        r#"{"step_index":1,"type":"PLANNER_RESPONSE","input_tokens":5,"tool_calls":[{"name":"run_command","args":{"IsDaemon":true}}]}"#,
        r#"{"step_index":2,"type":"GENERIC","status":"RUNNING","content":"Created At: x\nTool is running as a background task with task id: s/task-2\nTask Description: npm run dev\nTask logs are available at: file:///x"}"#,
        r#"{"step_index":3,"type":"PLANNER_RESPONSE","input_tokens":5,"content":"Started"}"#,
    ]);
    let ended = rows(&[
        r#"{"step_index":4,"type":"SYSTEM_MESSAGE","content":"[Message] timestamp=x sender=s/task-2 priority=high content=Task id \"s/task-2\" finished with result:\nok"}"#,
    ]);
    let spoke = rows(&[
        r#"{"step_index":5,"type":"PLANNER_RESPONSE","input_tokens":70,"output_tokens":7,"content":"The server has ended."}"#,
    ]);
    let script = [
        "read a",
        &first,
        &step("tool_call", r#","status":"in_progress""#),
        &says("Started"),
        DONE,
        "while [ ! -f go ]; do sleep 0.05; done",
        &ended,
        &step("tool_call_update", r#","status":"completed""#),
        "sleep 0.3",
        &says(r"\\n\\nThe server"),
        &says(" has ended."),
        &spoke,
        &told(r#"{"sessionUpdate":"usage_update","used":70,"size":1000}"#),
        "read b",
        &says("Red"),
        r#"echo '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}'"#,
        "read c",
    ];
    client(name, &script.join("\n"))
}
fn until_it_speaks(agent: &mut Client) {
    let start = Instant::now();
    while !agent.speaks() {
        assert!(agent.attends(), "somebody has to look");
        assert!(start.elapsed() < Duration::from_secs(20));
        agent.look();
        thread::sleep(Duration::from_millis(20))
    }
}

#[test]
fn what_agy_says_after_the_end_of_a_server_is_a_turn_of_its_own() {
    let (dir, mut agent) = server("own-turn");
    let mut out = Reads::new();
    agent.send("dene", &[], &mut out).unwrap();
    assert_eq!(out.text(), "Started");
    assert_eq!(agent.left().len(), 1);
    fs::write(dir.join("go"), "").unwrap();
    until_it_speaks(&mut agent);
    let before = out.state().stats.tokens.total;
    let limits = (Duration::from_secs(20), Duration::from_secs(20));
    crate::patience::SHORT.set(Some(limits));
    let start = Instant::now();
    agent.listen(&mut out).unwrap();
    assert!(start.elapsed() < Duration::from_secs(10), "its log ends it");
    assert_eq!(out.text().trim_start(), "The server has ended.");
    assert_eq!(out.2.last().unwrap().status, "Tamamlandı");
    assert_eq!(out.state().stats.tokens.total, before + 77);
    assert!(!agent.speaks() && !agent.attends());
    agent.send("renk", &[], &mut out).unwrap();
    crate::patience::SHORT.set(None);
    assert_eq!(out.text(), "Red");
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn a_message_that_comes_first_does_not_mix_it_with_the_answer() {
    let (dir, mut agent) = server("own-late");
    let mut out = Reads::new();
    agent.send("dene", &[], &mut out).unwrap();
    out.text();
    fs::write(dir.join("go"), "").unwrap();
    until_it_speaks(&mut agent);
    agent.send("renk", &[], &mut out).unwrap();
    assert_eq!(out.text().trim_start(), "The server has ended.\n\nRed");
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn a_long_text_that_nobody_has_read_yet_keeps_its_beginning() {
    let words = (0..150).map(|n| format!("{n} ")).collect::<Vec<_>>();
    let spoken = words.iter().map(|word| says(word)).collect::<Vec<_>>();
    let script = [
        "read a",
        DONE,
        "while [ ! -f go ]; do sleep 0.05; done",
        &spoken.join("\n"),
        "touch said; read b",
        &says("Red"),
        r#"echo '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}'"#,
        "read c",
    ];
    let (dir, mut agent) = client("own-long", &script.join("\n"));
    let mut out = Reads::new();
    agent.send("dene", &[], &mut out).unwrap();
    out.text();
    fs::write(dir.join("go"), "").unwrap();
    let start = Instant::now();
    while !dir.join("said").exists() {
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(20))
    }
    agent.send("renk", &[], &mut out).unwrap();
    assert_eq!(out.text(), words.concat() + "\n\nRed");
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn nobody_who_listens_does_not_stop_agy() {
    let (dir, mut agent) = server("own-unheard");
    let mut out = Reads::new();
    agent.send("dene", &[], &mut out).unwrap();
    out.text();
    fs::write(dir.join("go"), "").unwrap();
    until_it_speaks(&mut agent);
    agent.unheard();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1) {
        agent.look();
        thread::sleep(Duration::from_millis(20))
    }
    assert!(!agent.speaks());
    agent.send("renk", &[], &mut out).unwrap();
    assert_eq!(out.text(), "Red");
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}

/// As recorded: agy tells the context a moment behind its answer to an opened session or to
/// another setting, when no prompt is open.
#[test]
fn the_context_of_a_reopened_chat_is_known_before_the_first_message() {
    let uses = |used: u32| {
        told(&format!(
            r#"{{"sessionUpdate":"usage_update","used":{used},"size":1048576}}"#
        ))
    };
    let script = [
        "read a",
        r#"echo '{"jsonrpc":"2.0","id":1,"result":{}}'"#,
        &uses(16514),
        "read b",
        // One that nobody has read yet, and then those of the turn.
        &uses(16600),
        "read c",
        &uses(17000),
        &DONE.replace(r#""id":1"#, r#""id":2"#),
        "read d",
    ];
    let (dir, mut agent) = client("usage-between", &script.join("\n"));
    let mut out = Reads::new();
    let before = out.state().stats.tokens.total;
    agent
        .rpc("session/set_config_option", "{}", &mut out)
        .unwrap();
    // On a busy computer the line can take a while.
    let start = Instant::now();
    while out.state().context.is_none() && start.elapsed() < Duration::from_secs(10) {
        agent.news(&mut out)
    }
    let shown = (out.state().context, out.state().capacity);
    assert_eq!(shown, (Some(16514), Some(1_048_576)));
    agent.pipe.send("{}").unwrap();
    thread::sleep(Duration::from_millis(100));
    agent.send("dene", &[], &mut out).unwrap();
    assert_eq!(out.state().context, Some(17000), "the newest one counts");
    assert_eq!(
        out.state().stats.tokens.total,
        before,
        "no turn has used it"
    );
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
/// Looks after an agent that nobody listens to, with the limits of the phone, only shorter.
/// Gives what it had done when it was given up, and whether it was given up at all.
fn alone(name: &str, script: &[&str], most: u64) -> (bool, bool) {
    let (dir, mut agent) = client(name, &script.join("\n"));
    let mut out = Reads::new();
    agent.send("dene", &[], &mut out).unwrap();
    fs::write(dir.join("go"), "").unwrap();
    let start = Instant::now();
    while !agent.speaks() {
        assert!(start.elapsed() < Duration::from_secs(20));
        agent.look();
        thread::sleep(Duration::from_millis(20))
    }
    let mut engine = crate::engine::Engine::default();
    engine.heeds = true;
    engine.local = Some(agent);
    let mut limits = crate::between::Limits::resting(1).deaf();
    limits.wakes = Duration::from_secs(1);
    let mut rest = crate::between::Between::new(limits);
    let start = Instant::now();
    while !rest.over() && start.elapsed() < Duration::from_secs(most) {
        rest.look(&mut engine, out.state());
        thread::sleep(Duration::from_millis(20))
    }
    let end = (dir.join("built").exists(), rest.over());
    drop(engine);
    fs::remove_dir_all(dir).unwrap();
    end
}
#[test]
fn what_agy_does_by_itself_is_not_broken_off_when_nobody_listens() {
    let wait = "while [ ! -f go ]; do sleep 0.05; done";
    let row = |row: &str| format!("echo '{row}' >> transcript.jsonl");
    let calls = r#"{"step_index":5,"type":"PLANNER_RESPONSE","input_tokens":5,"tool_calls":[{"name":"run_command","args":{}}]}"#;
    let rests = r#"{"step_index":7,"type":"PLANNER_RESPONSE","input_tokens":5}"#;
    let step = |kind: &str, state: &str| {
        told(&format!(
            r#"{{"sessionUpdate":"{kind}","toolCallId":"b","kind":"execute","title":"make","status":"{state}"}}"#
        ))
    };
    let (begins, ends) = (
        step("tool_call", "in_progress"),
        step("tool_call_update", "completed"),
    );
    // Its command says nothing for longer than any pause between two words.
    let log = [
        "read a",
        &row(rests),
        DONE,
        wait,
        &row(calls),
        &says("Yeniden derliyorum"),
        &begins,
        "sleep 6",
        &ends,
        "sleep 2; touch built",
        &says("Bitti"),
        &row(rests),
        "read b",
    ];
    assert_eq!(alone("own-alone", &log, 30), (true, true), "with its log");
    // The same without a log, where only the open step tells that it works.
    let bare = [
        "read a",
        DONE,
        wait,
        &says("Derliyorum"),
        &begins,
        "sleep 6; touch built",
        &ends,
        "read b",
    ];
    assert_eq!(alone("own-alone-bare", &bare, 30), (true, true), "without");
    // Nothing goes on without its program.
    let gone = ["read a", DONE, wait, &says("Derliyorum"), &begins, "exit 0"];
    assert_eq!(alone("own-alone-gone", &gone, 10), (false, true), "gone");
}

/// As agy asks for a command. The program writes down what it was answered.
const ASKS: &str = r#"echo '{"jsonrpc":"2.0","id":"7","method":"session/request_permission","params":{"sessionId":"s","toolCall":{"sessionUpdate":"tool_call","toolCallId":"p","kind":"execute","title":"touch a","status":"pending","rawInput":{"CommandLine":"touch a"}},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"deny","name":"Deny","kind":"reject_once"}]}}'; read -r no; echo "$no" > answer"#;
/// The steps that say why they were refused.
fn refused(out: &mut Reads) -> Vec<(String, String)> {
    let steps = std::mem::take(&mut out.2).into_iter();
    let steps = steps.filter(|t| !t.reason.is_empty());
    steps.map(|t| (t.name, t.reason)).collect()
}
/// agy asks for a permission by itself, after these words. Gives its folder.
fn asking(name: &str, before: &str) -> (PathBuf, Client, Reads) {
    asking_for(name, before, ASKS)
}
fn asking_for(name: &str, before: &str, asks: &str) -> (PathBuf, Client, Reads) {
    let script = [
        "read a",
        DONE,
        "while [ ! -f go ]; do sleep 0.05; done",
        before,
        asks,
        "read b",
        &says("Red"),
        r#"echo '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}'"#,
        "read c",
        &says("Son"),
        r#"echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'"#,
        "read d",
    ];
    let (dir, mut agent) = client(name, &script.join("\n"));
    let mut out = Reads::new();
    agent.send("dene", &[], &mut out).unwrap();
    fs::write(dir.join("go"), "").unwrap();
    let start = Instant::now();
    while !agent.speaks() {
        assert!(start.elapsed() < Duration::from_secs(20));
        agent.look();
        thread::sleep(Duration::from_millis(20))
    }
    assert!(refused(&mut out).is_empty());
    (dir, agent, out)
}
const NO: &str = r#""outcome":"cancelled""#;
/// What agy was answered, while nobody listens.
fn answered(dir: &Path, agent: &mut Client) -> String {
    let start = Instant::now();
    loop {
        let answer = fs::read_to_string(dir.join("answer")).unwrap_or_default();
        if answer.ends_with('\n') {
            return answer;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "it waits for ever"
        );
        agent.look();
        thread::sleep(Duration::from_millis(20))
    }
}
#[test]
fn a_permission_that_nobody_hears_of_is_refused_and_told_with_the_next_answer() {
    let told = [("touch a".to_owned(), crate::refusal::UNHEARD.to_owned())];
    // It asks at once, or after words that nobody has come to hear.
    for (name, before) in [
        ("own-asks", "".into()),
        ("own-asks-late", says("Bir de bu")),
    ] {
        let (dir, mut agent, mut out) = asking(name, &before);
        agent.unheard();
        let answer = answered(&dir, &mut agent);
        assert!(!agent.speaks());
        agent.send("renk", &[], &mut out).unwrap();
        assert!(answer.contains(NO), "{answer}");
        assert_eq!((&*out.text(), &*refused(&mut out)), ("Red", &told[..]));
        // It does not count as running, which would explain a long silence.
        let progress = &out.state().progress;
        assert!(progress.active.is_empty(), "{:?}", progress.active.keys());
        // It is told once.
        agent.send("son", &[], &mut out).unwrap();
        assert_eq!((&*out.text(), refused(&mut out).len()), ("Son", 0));
        drop(agent);
        fs::remove_dir_all(dir).unwrap();
    }
}
#[test]
fn a_permission_that_a_message_overtakes_is_told_as_refused() {
    let (dir, mut agent, mut out) = asking("own-asks-first", "");
    agent.send("renk", &[], &mut out).unwrap();
    let told = [("touch a".to_owned(), crate::refusal::UNHEARD.to_owned())];
    assert_eq!(
        (out.text().trim_start(), &*refused(&mut out)),
        ("Red", &told[..])
    );
    assert!(out.state().progress.active.is_empty());
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn full_access_says_yes_where_nobody_listens() {
    let yes = r#""outcome":"selected","optionId":"allow""#;
    // At once, after words that nobody has come to hear, and when a message overtakes it.
    for (name, before, message) in [
        ("own-free", "".into(), false),
        ("own-free-late", says("Bir de bu"), false),
        ("own-free-first", "".into(), true),
    ] {
        let (dir, mut agent, mut out) = asking(name, &before);
        agent.rule(Mode::Full);
        if message {
            agent.send("renk", &[], &mut out).unwrap();
        } else {
            agent.unheard()
        }
        let answer = answered(&dir, &mut agent);
        assert!(answer.contains(yes), "{name}: {answer}");
        if !message {
            agent.send("renk", &[], &mut out).unwrap()
        }
        assert_eq!(
            (out.text().trim_start(), refused(&mut out).len()),
            ("Red", 0)
        );
        drop(agent);
        fs::remove_dir_all(dir).unwrap();
    }
}
#[test]
fn only_the_full_access_that_counts_now_says_yes() {
    for (name, message) in [("own-taken-back", false), ("own-taken-back-first", true)] {
        let (dir, mut agent, mut out) = asking(name, "");
        agent.rule(Mode::Full);
        agent.rule(Mode::Ask);
        if message {
            agent.send("renk", &[], &mut out).unwrap();
        } else {
            agent.unheard()
        }
        let answer = answered(&dir, &mut agent);
        assert!(answer.contains(NO), "{name}: {answer}");
        drop(agent);
        fs::remove_dir_all(dir).unwrap();
    }
}
#[test]
fn full_access_chooses_as_during_an_answer() {
    let with = |options: &str| {
        let (head, rest) = ASKS.split_once(r#""options":["#).unwrap();
        let (_, tail) = rest.split_once("]}}").unwrap();
        format!(r#"{head}"options":[{options}]}}}}{tail}"#)
    };
    let once = r#"{"optionId":"allow","name":"Allow","kind":"allow_once"}"#;
    let always = r#"{"optionId":"hep","name":"Always","kind":"allow_always"}"#;
    let no = r#"{"optionId":"deny","name":"Deny","kind":"reject_once"}"#;
    let input = r#","rawInput":{"CommandLine":"touch a"}"#;
    for (name, asks, answer) in [
        ("own-once", with(&format!("{always},{once}")), "allow"),
        ("own-always", with(&format!("{no},{always}")), "hep"),
        // Nothing to say yes with, and a command that nobody could compare with the blocked
        // ones.
        ("own-no-yes", with(no), ""),
        ("own-unsaid", ASKS.replace(input, ""), ""),
    ] {
        let (dir, mut agent, _out) = asking_for(name, "", &asks);
        agent.rule(Mode::Full);
        agent.unheard();
        let told = answered(&dir, &mut agent);
        let wanted = match answer {
            "" => NO.to_owned(),
            id => format!(r#""optionId":"{id}""#),
        };
        assert!(told.contains(&wanted), "{name}: {told}");
        drop(agent);
        fs::remove_dir_all(dir).unwrap();
    }
    // The same request a second time gets no second yes.
    let twice = format!("{ASKS}\nmv answer first\n{ASKS}");
    let (dir, mut agent, _out) = asking_for("own-twice", "", &twice);
    agent.rule(Mode::Full);
    agent.unheard();
    let start = Instant::now();
    while !dir.join("first").exists() {
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(20))
    }
    let told = answered(&dir, &mut agent);
    assert!(told.contains(NO), "{told}");
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
    // Another session is not that of the chat.
    let other = ASKS.replace(r#""sessionId":"s""#, r#""sessionId":"x""#);
    let (dir, mut agent, _out) = asking_for("own-other", &says("Bir de bu"), &other);
    agent.rule(Mode::Full);
    agent.unheard();
    let told = answered(&dir, &mut agent);
    assert!(told.contains(NO), "{told}");
    drop(agent);
    fs::remove_dir_all(dir).unwrap();
}
