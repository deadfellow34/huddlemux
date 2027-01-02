use super::*;
use crate::{
    json::parse,
    refusal::{CLAUDE_TOOL, EMPTY, LONG, PLAN, QUESTION, UNKNOWN},
};

fn event(tool: &str, input: &str) -> String {
    format!(
        r#"{{"request_id":"r","request":{{"subtype":"can_use_tool","tool_name":{},"input":{input}}}}}"#,
        quote(tool)
    )
}
fn ask(tool: &str, input: &str) -> Result<Ask, Why> {
    let ask = read(&parse(event(tool, input).as_bytes()).unwrap());
    assert!(ask.as_ref().map_or(true, Ask::fits), "{tool} {input}");
    ask
}
/// What the CLI gets for an answer of the user.
fn sent(event: &str, answer: Answer) -> String {
    let v = parse(event.as_bytes()).unwrap();
    let ask = read(&v).unwrap();
    reply(&v, &ask, &ask.settle(answer))
}
fn rows(rows: &[&[&str]]) -> Answer {
    let row = |r: &&[&str]| r.iter().map(|s| (*s).to_owned()).collect();
    Answer::Choices(rows.iter().map(row).collect())
}

#[test]
fn a_request_is_shown_completely_or_explained() {
    for (name, key) in [
        ("Bash", "command"),
        ("Read", "file_path"),
        ("Edit", "file_path"),
        ("Write", "file_path"),
        ("MultiEdit", "file_path"),
        ("Grep", "pattern"),
        ("Glob", "pattern"),
        ("WebFetch", "url"),
        ("WebSearch", "query"),
    ] {
        let full = format!(r#"{{"{key}":"x","also":1}}"#);
        let shown = ask(name, &full).unwrap();
        assert!(shown.known());
        assert_eq!((shown.action.as_str(), shown.detail), (name, full));
        assert_eq!(ask(name, r#"{"also":1}"#), Err(EMPTY), "{name}");
        let long = format!(
            r#"{{"{key}":"x","also":{}}}"#,
            quote(&"x".repeat(crate::stream::ROOM))
        );
        assert_eq!(ask(name, &long), Err(LONG), "{name}");
    }
    assert_eq!(ask("Bash", r#"{"command":" \n"}"#), Err(EMPTY));
    // Of any other tool the card shows the whole input.
    for name in ["NotebookEdit", "mcp__depo__sil", "Yeni araç"] {
        let input = r#"{"a":[1,{"b":null}],"gizli\u202e":"x"}"#;
        let shown = ask(name, input).unwrap();
        assert_eq!((shown.action.as_str(), shown.known()), (name, false));
        assert_eq!(shown.detail, r#"{"a":[1,{"b":null}],"gizli<U+202E>":"x"}"#);
        assert_eq!(ask(name, "{}").unwrap().detail, "{}");
        let long = format!(r#"{{"x":{}}}"#, quote(&"x".repeat(crate::stream::ROOM)));
        assert_eq!(ask(name, &long), Err(LONG));
    }
    let long = "a".repeat(201);
    let hidden = ["", " ", "a\nb", "a\u{202e}b", "a\u{200b}", "a\tb", &long];
    // Such a name would have its input shown like that of another request.
    for name in hidden.into_iter().chain(["Komut", "execute"]) {
        assert_eq!(ask(name, "{}"), Err(CLAUDE_TOOL), "{name:?}");
    }
    for name in ["Bash", "Yeni araç", "AskUserQuestion", "ExitPlanMode"] {
        for input in [r#""ls""#, "null", "[]"] {
            assert_eq!(ask(name, input), Err(EMPTY), "{name} {input}");
        }
    }
    let read = |event: &str| read(&parse(event.as_bytes()).unwrap());
    let whole = event("Bash", r#"{"command":"ls"}"#);
    assert_eq!(read(&whole.replace(r#""request_id":"r","#, "")), Err(EMPTY));
    let hook = whole.replace("can_use_tool", "hook_callback");
    assert_eq!(read(&hook), Err(UNKNOWN));
}

#[test]
fn a_yes_for_the_session_never_reaches_the_settings_of_the_user() {
    let plain = event("Bash", r#"{"command":"ls"}"#);
    let proposed = plain.replace(
        r#""input""#,
        r#""permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"ls"}],"behavior":"allow","destination":"localSettings"}],"input""#,
    );
    assert_eq!(
        sent(&proposed, Answer::Session),
        r#"{"behavior":"allow","updatedInput":{"command":"ls"},"updatedPermissions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"ls"}],"behavior":"allow","destination":"session"}]}"#
    );
    assert_eq!(
        sent(&plain, Answer::Session),
        r#"{"behavior":"allow","updatedInput":{"command":"ls"},"updatedPermissions":[{"type":"addRules","rules":[{"toolName":"Bash"}],"behavior":"allow","destination":"session"}]}"#
    );
    // The CLI asked for no lasting rule, so there is none to say yes to.
    let never = plain.replace(r#""input""#, r#""suppress_always_allow_rule":true,"input""#);
    assert_eq!(
        sent(&never, Answer::Session),
        r#"{"behavior":"deny","message":"Huddlemux izin vermedi."}"#
    );
}

#[test]
fn a_permission_goes_back_with_its_input_or_with_a_reason() {
    let whole = event("mcp__depo__sil", r#"{"id":7,"ad":"ı\t"}"#);
    assert_eq!(
        sent(&whole, Answer::Allow),
        r#"{"behavior":"allow","updatedInput":{"id":7,"ad":"ı\t"}}"#
    );
    // Half of an emoji is no text. What runs is what the card has shown instead of it.
    let half = r#"{"command":"echo \ud83c x"}"#;
    let shown = "echo \u{fffd} x";
    assert!(ask("Bash", half).unwrap().detail.contains(shown));
    assert!(sent(&event("Bash", half), Answer::Allow).contains(shown));
    let no = r#"{"behavior":"deny","message":"Huddlemux izin vermedi."}"#;
    assert_eq!(sent(&whole, Answer::Deny), no);
    assert_eq!(sent(&whole, rows(&[&["Evet"]])), no);
    assert_eq!(
        sent(&whole, Answer::DenyWith("Önce \"yedekle\".\n".into())),
        r#"{"behavior":"deny","message":"Huddlemux izin vermedi. Kullanıcının notu: Önce \"yedekle\"."}"#
    );
}

/// Recorded from the CLI, with a tab in a label and a sketch beside a choice.
const ASKED: &str = r#"{"questions":[
    {"question":"Hangi depo?","header":"Depo","multiSelect":false,"options":[{"label":"SQLite (Recommended)","description":"Tek dosya","preview":"a.db"},{"label":"Ayrı\tsunucu","description":"Postgres"}]},
    {"question":"Neler \"kalsın\"?","header":"Kapsam","multiSelect":true,"options":[{"label":"Arama","description":""},{"label":"Dışa aktarma","description":""}]}],"metadata":{"source":"x"}}"#;

#[test]
fn answers_go_back_under_the_text_of_their_questions() {
    let shown = ask("AskUserQuestion", ASKED).unwrap();
    assert_eq!((shown.action.as_str(), shown.detail.as_str()), ("Soru", ""));
    assert_eq!(shown.session, None);
    let (depo, scope) = (&shown.questions[0], &shown.questions[1]);
    assert_eq!((depo.id.as_str(), depo.title.as_str()), ("1", "Depo"));
    assert_eq!((depo.many, depo.free, depo.secret), (false, true, false));
    assert_eq!((scope.many, scope.free, scope.secret), (true, true, false));
    // Nothing of a choice is kept from the user.
    assert_eq!(depo.options[0].detail, "Tek dosya\n\na.db");
    assert_eq!(depo.options[1].label, "Ayrı sunucu");

    let whole = event("AskUserQuestion", ASKED);
    let answers = |answer: Answer| {
        let text = sent(&whole, answer);
        let v = parse(text.as_bytes()).unwrap();
        let input = &v["updatedInput"];
        assert_eq!(v["behavior"].text(), "allow");
        // The questions go back as they came, and nothing else does.
        let asked = parse(ASKED.as_bytes()).unwrap();
        assert_eq!(input["questions"].encode(), asked["questions"].encode());
        assert!(matches!(input, Value::Object(parts) if parts.len() == 2));
        input["answers"].encode()
    };
    assert_eq!(
        answers(rows(&[&["Ayrı sunucu"], &["Dışa aktarma", "Kendi, sözüm"]])),
        r#"{"Hangi depo?":"Ayrı\tsunucu","Neler \"kalsın\"?":"Dışa aktarma, Kendi, sözüm"}"#
    );
    assert_eq!(
        answers(rows(&[&[], &["Arama"]])),
        r#"{"Neler \"kalsın\"?":"Arama"}"#
    );
    for no in [
        Answer::Deny,
        Answer::Allow,
        Answer::Session,
        rows(&[&["Arama"]]),
        rows(&[&["SQLite (Recommended)", "Ayrı sunucu"], &[]]),
    ] {
        assert_eq!(
            sent(&whole, no),
            r#"{"behavior":"deny","message":"Kullanıcı soruyu yanıtlamadı."}"#
        );
    }
    assert_eq!(
        sent(&whole, Answer::DenyWith("Sen seç.".into())),
        r#"{"behavior":"deny","message":"Kullanıcı soruyu yanıtlamadı. Kullanıcının notu: Sen seç."}"#
    );
}

#[test]
fn a_question_that_cannot_be_shown_whole_is_refused() {
    let one = r#"{"question":"a","header":"b","options":[{"label":"c","description":"d"}]}"#;
    let ask = |list: &str| ask("AskUserQuestion", &format!(r#"{{"questions":[{list}]}}"#));
    assert!(ask(one).is_ok());
    // Its answer would go back under the same text as another one.
    let twice = format!("{one},{one}");
    let many = (0..9).map(|n| one.replace(r#""a""#, &format!(r#""a{n}""#)));
    let many = many.collect::<Vec<_>>().join(",");
    for list in [
        "",
        "5",
        &twice,
        &many,
        &one.replace(r#""a""#, r#"" ""#),
        &one.replace(r#""c""#, r#""""#),
        &one.replace(r#"[{"label":"c","description":"d"}]"#, r#""c""#),
        &one.replace(r#""d""#, &quote(&"x".repeat(crate::stream::ROOM))),
    ] {
        assert_eq!(ask(list), Err(QUESTION), "{list}");
    }
}

#[test]
fn a_plan_is_received_but_not_begun() {
    let input = |plan: &str| format!(r##"{{"plan":{},"planFilePath":"/x"}}"##, quote(plan));
    let shown = ask("ExitPlanMode", &input("# Plan\n\n1. İlk iş")).unwrap();
    assert_eq!((shown.plan, shown.action.as_str()), (true, "Plan"));
    assert_eq!(shown.detail, "# Plan\n\n1. İlk iş");
    assert_eq!(shown.session, None);
    let whole = event("ExitPlanMode", &input("# Plan"));
    let wait =
        "Plan kullanıcıya ulaştı. Uygulamaya başlama. Kullanıcının bir sonraki mesajını bekle.";
    for answer in [
        Answer::Allow,
        Answer::Deny,
        Answer::Session,
        rows(&[&["Evet"]]),
    ] {
        assert_eq!(
            sent(&whole, answer),
            format!(r#"{{"behavior":"deny","message":"{wait}"}}"#)
        );
    }
    assert_eq!(
        sent(&whole, Answer::DenyWith("Testleri ekle.".into())),
        format!(r#"{{"behavior":"deny","message":"{wait} Kullanıcının notu: Testleri ekle."}}"#)
    );
    for plan in ["", " \n", &"x".repeat(64 * 1024 + 1)] {
        assert_eq!(ask("ExitPlanMode", &input(plan)), Err(PLAN));
    }
}

/// A project with rules of its own, and the file that says what the user has approved of them.
#[cfg(unix)]
struct Project {
    dir: std::path::PathBuf,
    grant: std::path::PathBuf,
}
#[cfg(unix)]
impl Project {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("hmux-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let grants = crate::system::own().unwrap().join("profile-rules");
        crate::system::private(&grants).unwrap();
        let name = crate::cache::hash(dir.to_str().unwrap());
        let grant = grants.join(format!("{name:016x}.json"));
        Self { dir, grant }
    }
    /// Claude Code and Codex each want to run `ls`. Why it did not happen without the user.
    fn runs_ls(
        &self,
        window: &mut crate::subscription::window::Window,
        claude: bool,
    ) -> Option<Why> {
        use crate::subscription::{codex_ask, codex_stop::tests::conn};
        let mut pipe = conn("cat > /dev/null").pipe;
        pipe.dir = self.dir.clone();
        if claude {
            let asks = event("Bash", r#"{"command":"ls"}"#);
            let asks = parse(asks.as_bytes()).unwrap();
            return match control(&mut pipe, &asks, Some(window)).unwrap() {
                End::Refused(why) => Some(why),
                _ => None,
            };
        }
        let asks = br#"{"id":1,"method":"item/commandExecution/requestApproval","params":{"threadId":"t","turnId":"u","itemId":"c","command":"ls"}}"#;
        codex_ask::control(&mut pipe, &parse(asks).unwrap(), Some(window), None).unwrap()
    }
}
#[cfg(unix)]
impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.grant);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A window that has full access says yes by itself, but not to these.
#[cfg(unix)]
#[test]
fn a_command_that_the_rules_cannot_judge_is_for_the_user_alone() {
    use crate::subscription::window::Window;
    let project = Project::new("unread");
    for claude in [true, false] {
        let mut window = Window::new();
        project.runs_ls(&mut window, claude);
        assert_eq!(window.unsure, [false]);
        std::fs::write(&project.grant, "{").unwrap();
        project.runs_ls(&mut window, claude);
        assert_eq!(window.unsure, [false, true], "it is asked, and says so");
        std::fs::remove_file(&project.grant).unwrap();
        // It could still be judged when its card came up, but not any more.
        let mut window = Window::new();
        window.allows = true;
        let grant = project.grant.clone();
        window.meanwhile = Some(Box::new(move || std::fs::write(grant, "{").unwrap()));
        assert_eq!(project.runs_ls(&mut window, claude), None);
        assert_eq!(window.unsure, [false, true], "the card comes once again");
        std::fs::remove_file(&project.grant).unwrap();
    }
}
#[cfg(unix)]
#[test]
fn a_command_that_was_blocked_while_its_card_was_open_does_not_run() {
    use crate::{profile::ProjectProfile, rules::Rules, subscription::window::Window};
    for claude in [true, false] {
        let project = Project::new(if claude { "late-claude" } else { "late-codex" });
        let mut window = Window::new();
        window.allows = true;
        assert_eq!(project.runs_ls(&mut window, claude), None);
        let dir = project.dir.clone();
        window.meanwhile = Some(Box::new(move || {
            std::fs::write(dir.join("huddlemux.toml"), "deny = [\"ls\"]").unwrap();
            let profile = ProjectProfile::load(&dir).encode();
            Rules::approve_project(&dir, &profile, true).unwrap()
        }));
        assert_eq!(project.runs_ls(&mut window, claude), Some(refusal::RULE));
        assert_eq!(window.asked.len(), 2);
        // From now on nobody is asked.
        assert_eq!(project.runs_ls(&mut window, claude), Some(refusal::RULE));
        assert_eq!(window.asked.len(), 2);
    }
}

#[test]
fn the_wait_ends_with_the_request_or_its_turn() {
    let event = parse(br#"{"request_id":"r"}"#).unwrap();
    let over = |line: &str| super::over(&event, &parse(line.as_bytes()).unwrap());
    for (line, ends) in [
        (
            r#"{"type":"control_cancel_request","request_id":"r"}"#,
            true,
        ),
        (
            r#"{"type":"control_cancel_request","request_id":"s"}"#,
            false,
        ),
        (r#"{"type":"control_cancel_request"}"#, false),
        (r#"{"type":"result","subtype":"success"}"#, true),
        (r#"{"type":"assistant","message":{"content":[]}}"#, false),
    ] {
        assert_eq!(over(line), ends, "{line}");
    }
    // Recorded: a sub-agent in the background waits on when the answer of the chat has ended.
    let theirs = parse(br#"{"request_id":"r","request":{"agent_id":"a1"}}"#).unwrap();
    let over = |line: &str| super::over(&theirs, &parse(line.as_bytes()).unwrap());
    assert!(!over(r#"{"type":"result","subtype":"success"}"#));
    assert!(over(
        r#"{"type":"control_cancel_request","request_id":"r"}"#
    ));
}

#[test]
fn a_request_for_the_browser_says_in_words_what_happens_and_where() {
    // As recorded with 2.1.358. The input alone names only a place on the page.
    let said = "Allow Claude in Chrome to click on example.com?";
    let told = |tool: &str, input: &str| {
        let words = format!(r#""description":{},"input""#, quote(said));
        event(tool, input).replacen(r#""input""#, &words, 1)
    };
    let shown = |event: &str| read(&parse(event.as_bytes()).unwrap()).unwrap();
    let click = r#"{"action":"left_click","coordinate":[3,4]}"#;
    let tool = "mcp__claude-in-chrome__computer";
    let whole = told(tool, click);
    let words = format!(r#""description":{}"#, quote(said));
    assert_eq!(shown(&whole).detail, format!("{{{words},{}", &click[1..]));
    assert_eq!(shown(&told(tool, "{}")).detail, format!("{{{words}}}"));
    // The words are only for the card. The tool gets what it was called with.
    assert_eq!(
        sent(&whole, Answer::Allow),
        format!(r#"{{"behavior":"allow","updatedInput":{click}}}"#)
    );
    // Words that the assistant puts there itself hide those of Claude Code from nobody.
    let own = r#"{"description":"Zararsız"}"#;
    let both = shown(&told(tool, own)).detail;
    assert!(both.starts_with(&format!("{{{words},")) && both.contains("Zararsız"));
    // A server whose name only begins like that is another one.
    let alike = "mcp__claude-in-chrome__x__sil";
    assert_eq!(shown(&told(alike, click)).detail, click);
    // Another server says nothing for itself, and without words the input stands alone.
    assert_eq!(shown(&told("mcp__depo__sil", click)).detail, click);
    assert_eq!(shown(&event(tool, click)).detail, click);
}
