use super::super::codex_stop::tests::scripted;
use super::*;
use crate::{agents::Status, stream::Answer};
use crate::{chat::Chat, connection::Connection, engine::Engine, hud::Hud, stream::Ask};

const LIMIT: Duration = Duration::from_secs(30);
/// Recorded from Claude Code 2.1.358: a sub-agent in the background asks after the answer.
const ASKS: &str = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","display_name":"Bash","input":{"command":"touch bir.txt","description":"Dene"},"description":"Dene","permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"touch bir.txt"}],"behavior":"allow","destination":"localSettings"}],"blocked_path":"/p/bir.txt","tool_use_id":"toolu_1","agent_id":"a1"}}"#;
const WORDS: &str = r#"{"type":"assistant","session_id":"d","message":{"content":[{"type":"text","text":"Yardımcı bitti."}]}}"#;
const ENDS: &str = r#"{"type":"result","subtype":"success","session_id":"d"}"#;

fn agent(status: &str) -> String {
    format!(
        r#"{{"type":"system","subtype":"task_notification","session_id":"d","task_id":"a1","status":"{status}"}}"#
    )
}
fn says(line: &str) -> String {
    format!("echo '{line}'")
}
/// The sub-agent ends well after a yes, and badly after a no.
fn hears(yes: &str) -> String {
    let (well, badly) = (says(&agent("completed")), says(&agent("failed")));
    format!("read a; case $a in *'{yes}'*) {well};; *) {badly};; esac")
}
const YES: &str = r#""behavior":"allow""#;

/// Whoever sits before the window.
struct User {
    hud: Hud,
    answer: Answer,
    stops: bool,
    stopped: bool,
    asked: Vec<String>,
    refused: Vec<(String, String)>,
    said: String,
}
impl Sink for User {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, text: &str) {
        self.said.push_str(text)
    }
    fn cancelled(&self) -> bool {
        self.stopped
    }
    fn event(&mut self, e: Event) {
        if let Event::Tool(step) = e
            && step.status == "Reddedildi"
        {
            self.refused.push((step.input, step.reason))
        }
    }
    fn ask(&mut self, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        self.asked.push(ask.detail.clone());
        // What has been said meanwhile is read before the user answers.
        let start = Instant::now();
        while alive() && start.elapsed() < Duration::from_millis(80) {
            thread::sleep(Duration::from_millis(5))
        }
        self.stopped = self.stops;
        self.answer.clone()
    }
}
/// A chat whose answer has ended, while one sub-agent still works.
struct Stage {
    engine: Engine,
    chat: Chat,
    user: User,
}
impl Stage {
    fn new(provider: Provider, script: &[String]) -> Self {
        let connection = match provider {
            Provider::Claude => Connection::Claude,
            _ => Connection::Codex,
        };
        let chat = Chat::at(connection, "/".into(), None).unwrap();
        let mut hud = Hud::new(&chat, &Default::default());
        let begun = match provider {
            Provider::Claude => {
                r#"{"type":"system","subtype":"task_started","session_id":"d","task_id":"a1","task_type":"local_agent"}"#
            }
            _ => {
                r#"{"threadId":"d","item":{"type":"subAgentActivity","agentThreadId":"c1","kind":"started"}}"#
            }
        };
        let begun = json::parse(begun.as_bytes()).unwrap();
        match provider {
            Provider::Claude => hud.progress.agents.claude(&begun),
            _ => hud.progress.agents.codex("d", &begun),
        }
        Self {
            engine: Engine::with(scripted(provider, &script.join("; "))),
            chat,
            user: User {
                hud,
                answer: Answer::Allow,
                stops: false,
                stopped: false,
                asked: vec![],
                refused: vec![],
                said: String::new(),
            },
        }
    }
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(start.elapsed() < LIMIT, "{what}");
            self.engine.idle(&mut self.user.hud);
            thread::sleep(Duration::from_millis(5))
        }
    }
    fn listen(&mut self) -> Result<(), String> {
        self.engine.listen(&mut self.chat, &mut self.user)
    }
    fn agent(&self) -> Status {
        self.user.hud.progress.agents.rows[0].status
    }
}
fn speaks(stage: &Stage) -> bool {
    stage.engine.speaks()
}
fn over(stage: &Stage) -> bool {
    !stage.user.hud.progress.agents.running()
}

#[test]
fn a_sub_agent_that_asks_after_the_answer_gets_the_answer_of_the_user() {
    for (answer, status) in [
        (Answer::Allow, Status::Complete),
        (Answer::Deny, Status::Failed),
    ] {
        let script = [says(ASKS), hears(YES), "exec sleep 60".into()];
        let mut stage = Stage::new(Provider::Claude, &script);
        stage.user.answer = answer;
        stage.until("asks", speaks);
        assert!(stage.user.asked.is_empty(), "somebody has to listen first");
        let start = Instant::now();
        stage.listen().unwrap();
        // No end of a turn comes, and nobody waits for one.
        assert!(start.elapsed() < LIMIT / 3 && !stage.engine.speaks());
        assert_eq!(stage.user.asked.len(), 1);
        assert!(stage.user.asked[0].contains("touch bir.txt"));
        assert!(stage.user.said.is_empty() && stage.user.refused.is_empty());
        // The program goes on, and with it the sub-agent.
        stage.until("goes on", over);
        assert_eq!(stage.agent(), status);
    }
}

#[test]
fn what_comes_while_the_card_is_open_is_neither_lost_nor_mixed_up() {
    let second = ASKS.replace("r1", "r2").replace("bir.txt", "iki.txt");
    let script = [
        says(ASKS),
        says(&second),
        says(WORDS),
        "read a; read b".into(),
        says(ENDS),
        "exec sleep 60".into(),
    ];
    let mut stage = Stage::new(Provider::Claude, &script);
    stage.until("asks", speaks);
    stage.listen().unwrap();
    let asked = &stage.user.asked;
    assert!(asked.len() == 2 && asked[0].contains("bir.txt") && asked[1].contains("iki.txt"));
    // The assistant has begun to speak meanwhile, and that is a turn with an end.
    assert_eq!(stage.user.said, "Yardımcı bitti.");
    assert!(!stage.engine.speaks());
}

#[test]
fn a_yes_that_comes_too_late_or_with_a_stop_is_a_no() {
    // The sub-agent was ended, so Claude Code took its request back.
    let back = r#"{"type":"control_cancel_request","request_id":"r1"}"#;
    let script = [says(ASKS), says(back), hears(YES), "exec sleep 60".into()];
    let mut stage = Stage::new(Provider::Claude, &script);
    stage.until("asks", speaks);
    stage.listen().unwrap();
    stage.until("no", over);
    assert_eq!(stage.agent(), Status::Failed);

    // Like any other turn that is stopped, this one takes what works along.
    let script = [says(ASKS), hears(YES), "exec sleep 60".into()];
    let mut stage = Stage::new(Provider::Claude, &script);
    stage.user.stops = true;
    stage.until("asks", speaks);
    assert!(stage.listen().is_err());
    assert_eq!(stage.agent(), Status::Stopped);
}

#[test]
fn a_request_that_nobody_hears_is_refused_and_told_later() {
    let next = [says(WORDS), says(ENDS), "exec sleep 60".into()];
    // The window has gone, or it is one that never listens.
    for gone in [true, false] {
        let mut script = vec![says(ASKS), hears(YES), "sleep 0.3".into()];
        script.extend(next.clone());
        let mut stage = Stage::new(Provider::Claude, &script);
        if gone {
            stage.until("asks", speaks);
            stage.engine.unheard();
            assert!(!stage.engine.speaks());
        } else {
            stage.engine.heeds = false;
            let conn = stage.engine.subscription_mut();
            conn.heeded = false;
        }
        stage.until("refused", over);
        assert_eq!(stage.agent(), Status::Failed);
        assert!(stage.user.asked.is_empty() && stage.user.refused.is_empty());
        if gone {
            stage.until("speaks", speaks);
            stage.listen().unwrap();
            let told = [("touch bir.txt".to_owned(), refusal::UNHEARD.to_owned())];
            assert_eq!(stage.user.refused, told);
            assert_eq!(stage.user.said, "Yardımcı bitti.");
        }
    }
}

#[test]
fn only_a_sub_agent_can_ask_between_two_answers() {
    let nobody = ASKS.replace(r#","agent_id":"a1""#, "");
    let script = [says(&nobody), hears(YES), "exec sleep 60".into()];
    let mut stage = Stage::new(Provider::Claude, &script);
    stage.until("refused", |stage| {
        assert!(!stage.engine.speaks());
        over(stage)
    });
    assert_eq!(stage.agent(), Status::Failed);
}

#[test]
fn a_request_that_waits_is_shown_in_the_turn_of_the_next_message() {
    let script = [
        says(ASKS),
        "read message".into(),
        "read a; case $a in *'\"behavior\":\"allow\"'*) :;; *) exit;; esac".into(),
        says(WORDS),
        says(ENDS),
        "exec sleep 60".into(),
    ];
    let mut stage = Stage::new(Provider::Claude, &script);
    stage.until("asks", speaks);
    let conn = stage.engine.subscription_mut();
    conn.send("Devam", &[], &mut stage.user).unwrap();
    assert_eq!(stage.user.asked.len(), 1);
    assert_eq!(stage.user.said, "Yardımcı bitti.");
}

fn codex(method: &str, id: &str, thread: &str, item: &str) -> String {
    let more = match method {
        "item/started" => format!(
            r#""item":{{"type":"commandExecution","id":"{item}","command":"touch a","status":"inProgress"}}"#
        ),
        _ => format!(r#""itemId":"{item}","command":"touch a","cwd":"/p""#),
    };
    says(&format!(
        r#"{{"method":"{method}",{id}"params":{{"threadId":"{thread}","turnId":"u1",{more}}}}}"#
    ))
}
const COMMAND: &str = "item/commandExecution/requestApproval";

#[test]
fn a_sub_agent_of_codex_asks_between_two_answers_as_well() {
    // An item of the chat tells of a good end, and the turn of the sub-agent of a bad one.
    let well = says(
        r#"{"method":"item/completed","params":{"threadId":"d","turnId":"t1","item":{"type":"subAgentActivity","id":"s1","kind":"completed","agentThreadId":"c1"}}}"#,
    );
    let badly = says(
        r#"{"method":"turn/completed","params":{"threadId":"c1","turn":{"id":"u1","status":"failed"}}}"#,
    );
    let begins = says(
        r#"{"method":"turn/started","params":{"threadId":"c1","turn":{"id":"u1","status":"inProgress"}}}"#,
    );
    for (thread, item, shown) in [
        ("c1", "i1", true),
        // A command that never began, and a chat that nobody knows.
        ("c1", "i2", false),
        ("x", "i1", false),
    ] {
        let script = [
            begins.clone(),
            codex("item/started", "", "c1", "i1"),
            codex(COMMAND, r#""id":7,"#, thread, item),
            format!("read a; case $a in *'\"decision\":\"accept\"'*) {well};; *) {badly};; esac"),
            "exec sleep 60".into(),
        ];
        let mut stage = Stage::new(Provider::Codex, &script);
        if shown {
            stage.until("asks", speaks);
            stage.listen().unwrap();
            assert!(stage.user.asked[0].contains("touch a"));
        }
        stage.until("ends", over);
        assert_eq!(
            stage.user.asked.len(),
            usize::from(shown),
            "{thread} {item}"
        );
        assert_eq!(stage.agent() == Status::Complete, shown, "{thread} {item}");
    }
}

/// Codex begins or ends a turn.
fn turn(method: &str, thread: &str, id: &str, status: &str) -> String {
    says(&format!(
        r#"{{"method":"turn/{method}","params":{{"threadId":"{thread}","turn":{{"id":"{id}","status":"{status}"}}}}}}"#
    ))
}
/// An item of the chat tells of a good end of the sub-agent.
fn well() -> String {
    says(
        r#"{"method":"item/completed","params":{"threadId":"d","turnId":"t1","item":{"type":"subAgentActivity","id":"s1","kind":"completed","agentThreadId":"c1"}}}"#,
    )
}
fn compact(stage: &mut Stage) {
    let conn = stage.engine.subscription_mut();
    conn.codex_compact(false, &mut stage.user).unwrap();
}

#[test]
fn a_sub_agent_that_ends_during_a_summary_does_not_work_for_ever() {
    let badly = turn("completed", "c1", "u1", "failed");
    for (end, status) in [(well(), Status::Complete), (badly, Status::Failed)] {
        let mut stage = Stage::new(
            Provider::Codex,
            &[
                turn("started", "c1", "u1", "inProgress"),
                "read order".into(),
                turn("started", "d", "s", "inProgress"),
                end,
                turn("completed", "d", "s", "completed"),
                "exec sleep 60".into(),
            ],
        );
        compact(&mut stage);
        assert_eq!(stage.agent(), status);
        assert!(!stage.engine.works(&stage.user.hud.progress.agents));
    }
}

#[test]
fn a_sub_agent_of_codex_asks_during_a_summary_as_well() {
    let begins = codex("item/started", "", "c1", "i1");
    let asks = codex(COMMAND, r#""id":7,"#, "c1", "i1");
    let order = || "read order".to_owned();
    // Everything comes during the summary, or the request waits when the order goes out.
    for (waits, first) in [
        (false, [order(), begins.clone(), asks.clone()]),
        (false, [begins.clone(), order(), asks.clone()]),
        (true, [begins, asks, order()]),
    ] {
        let mut script = vec![turn("started", "c1", "u1", "inProgress")];
        script.extend(first);
        script.extend([
            turn("started", "d", "s", "inProgress"),
            format!(
                "read a; case $a in *'\"decision\":\"accept\"'*) {};; esac",
                well()
            ),
            turn("completed", "d", "s", "completed"),
            "exec sleep 60".into(),
        ]);
        let mut stage = Stage::new(Provider::Codex, &script);
        if waits {
            stage.until("asks", speaks)
        }
        compact(&mut stage);
        assert_eq!(stage.user.asked.len(), 1);
        assert_eq!(stage.agent(), Status::Complete);
        assert!(!speaks(&stage));
    }
}

/// The answer to a message, in which a sub-agent asks. The answer ends while its card is open,
/// and these lines come behind the end.
fn answers(behind: &[&str]) -> Stage {
    let mut script = vec!["read message".into(), says(ASKS), says(ENDS)];
    script.extend(behind.iter().map(|line| says(line)));
    script.push("exec sleep 60".into());
    let mut stage = Stage::new(Provider::Claude, &script);
    let conn = stage.engine.subscription_mut();
    conn.send("Dene", &[], &mut stage.user).unwrap();
    assert_eq!(stage.user.asked.len(), 1);
    stage
}
#[test]
fn what_comes_behind_the_end_of_an_answer_during_a_card_is_not_left_lying() {
    // The end of the other sub-agent.
    let done = agent("completed");
    let mut stage = answers(&[&done]);
    stage.until("the sub-agent has ended", over);
    assert_eq!(stage.agent(), Status::Complete);

    // The request of another one, and what the assistant then says by itself.
    let second = ASKS.replace("r1", "r2").replace("bir.txt", "iki.txt");
    let mut stage = answers(&[&second, &done, WORDS, ENDS]);
    stage.until("the second card", speaks);
    stage.listen().unwrap();
    assert_eq!(stage.user.asked.len(), 2);
    assert!(stage.user.asked[1].contains("iki.txt"));
    assert_eq!(
        (stage.agent(), &*stage.user.said),
        (Status::Complete, "Yardımcı bitti.")
    );
    assert!(!stage.engine.speaks());
    // Nothing of that comes a second time.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(200) {
        stage.engine.idle(&mut stage.user.hud);
        assert!(!stage.engine.speaks());
    }
}
#[test]
fn what_comes_behind_an_answer_stands_in_order_before_the_next_message() {
    let done = agent("completed");
    let mut script = vec!["read message".into(), says(ASKS), says(ENDS), says(&done)];
    let next = WORDS.replace("Yardımcı bitti.", "İkinci yanıt.");
    script.extend(["read yes; read message".into(), says(&next), says(ENDS)]);
    script.push("exec sleep 60".into());
    let mut stage = Stage::new(Provider::Claude, &script);
    let conn = stage.engine.subscription_mut();
    conn.send("Dene", &[], &mut stage.user).unwrap();
    // Nobody has looked in between.
    conn.send("Devam", &[], &mut stage.user).unwrap();
    assert_eq!(stage.user.said, "İkinci yanıt.");
    assert_eq!(stage.agent(), Status::Complete);
}

/// A whole turn that Codex begins by itself for its goal.
fn goes_on(turn: &str, words: &str) -> [String; 3] {
    let edge = |method: &str, status: &str| {
        says(&format!(
            r#"{{"method":"turn/{method}","params":{{"threadId":"d","turn":{{"id":"{turn}","status":"{status}"}}}}}}"#
        ))
    };
    let item = says(&format!(
        r#"{{"method":"item/completed","params":{{"threadId":"d","turnId":"{turn}","item":{{"type":"agentMessage","id":"i{turn}","text":"{words}"}}}}}}"#
    ));
    [
        edge("started", "inProgress"),
        item,
        edge("completed", "completed"),
    ]
}
const GOAL: &str =
    r#"{"method":"thread/goal/updated","params":{"threadId":"d","goal":{"status":"active"}}}"#;
const BEGUN: &str = r#"{"id":5,"result":{"turn":{"id":"t9"}}}"#;

#[test]
fn what_codex_does_for_its_goal_during_a_card_is_heard_after_the_answer() {
    let mut script = vec!["read message".into(), says(BEGUN), says(GOAL)];
    script.push(codex("item/started", "", "c1", "i1"));
    script.push(codex(COMMAND, r#""id":7,"#, "c1", "i1"));
    script.extend(goes_on("t9", "Yanıt.").into_iter().skip(1));
    script.extend(goes_on("g1", "Adım bir."));
    script.extend(goes_on("g2", "Adım iki."));
    script.push("exec sleep 60".into());
    let mut stage = Stage::new(Provider::Codex, &script);
    let conn = stage.engine.subscription_mut();
    conn.send("Dene", &[], &mut stage.user).unwrap();
    assert_eq!(stage.user.asked.len(), 1);
    for words in ["Adım bir.", "Adım iki."] {
        stage.user.said.clear();
        stage.until(words, speaks);
        stage.listen().unwrap();
        assert!(stage.user.said.contains(words), "{}", stage.user.said);
    }
}
#[test]
fn both_steps_for_a_goal_before_a_summary_are_heard_after_it() {
    let mut script = vec![says(GOAL)];
    script.extend(goes_on("g1", "Adım bir."));
    script.extend(goes_on("g2", "Adım iki."));
    script.push("read order".into());
    script.push(says(r#"{"id":"huddlemux-compact","result":{}}"#));
    let sums = goes_on("c", "").map(|line| line.replace("agentMessage", "contextCompaction"));
    script.extend(sums);
    script.push("exec sleep 60".into());
    let mut stage = Stage::new(Provider::Codex, &script);
    stage.until("it begins", speaks);
    let conn = stage.engine.subscription_mut();
    conn.pipe.offers.compact = true;
    conn.send("/compact", &[], &mut stage.user).unwrap();
    for words in ["Adım bir.", "Adım iki."] {
        stage.user.said.clear();
        stage.until(words, speaks);
        stage.listen().unwrap();
        assert!(stage.user.said.contains(words), "{}", stage.user.said);
    }
}
