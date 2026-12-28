//! Messages into the running turn of Codex.
use super::Pipe;
use crate::{
    json::{self, Value, quote},
    picture,
    stream::{Sink, Steering},
};
use std::time::Duration;

/// How Codex refuses a message whose turn has just ended. It did not take it. With a goal the
/// next step runs already, and a message that is sent now goes into that one.
const OVER: [&str; 2] = ["no active turn to steer", "expected active turn id "];
/// So long Codex may take to say what became of a message after the end of its turn.
const SETTLES: Duration = Duration::from_secs(5);

struct Sent {
    id: String,
    /// The message in the blocks of the App Server.
    input: String,
}
#[derive(Default)]
pub(super) struct Direction {
    serial: u32,
    waiting: Option<Sent>,
    /// One that came too late for its turn. It begins the next one, and stays here until
    /// Codex has taken it.
    late: Option<String>,
}
impl Direction {
    pub(super) fn poll(
        &mut self,
        pipe: &mut Pipe,
        sink: &mut dyn Sink,
        thread: &str,
        turn: &str,
    ) -> Result<(), String> {
        let open = self.waiting.is_some() || self.late.is_some();
        if !pipe.offers.steer || turn.is_empty() || open || thread.is_empty() {
            return Ok(());
        }
        let Some((text, pictures)) = sink.take_direction_with_pictures() else {
            return Ok(());
        };
        // A file may have changed in the queue. Leave the entire instruction
        // with the sender and keep the running turn alive if it cannot go.
        let input = crate::queue::validate(&text)
            .and_then(|()| picture::again(&pictures))
            .and_then(|pictures| picture::codex(&text, &pictures));
        let Ok(input) = input else {
            sink.steering(Steering::Unconfirmed);
            return Ok(());
        };
        self.serial += 1;
        let id = format!("huddlemux-steer-{}-{}", turn, self.serial);
        pipe.send(&format!(
            r#"{{"method":"turn/steer","id":{},"params":{{"threadId":{},"expectedTurnId":{},"input":{input}}}}}"#,
            quote(&id),
            quote(thread),
            quote(turn)
        ))?;
        self.waiting = Some(Sent { id, input });
        Ok(())
    }
    /// True when the line says what became of the message.
    pub(super) fn settle(&mut self, line: &Value<'_>, turn: &str, out: &mut dyn Sink) -> bool {
        let ours = |sent: &mut Sent| sent.id == line["id"].text() && !line["method"].exists();
        let Some(sent) = self.waiting.take_if(ours) else {
            return false;
        };
        let why = line["error"]["message"].text();
        if OVER.iter().any(|over| why.starts_with(over)) {
            self.late = Some(sent.input);
            return true;
        }
        let taken =
            !line["error"].exists() && !turn.is_empty() && line["result"]["turnId"].text() == turn;
        out.steering(match taken {
            true => Steering::Accepted,
            false => Steering::Unconfirmed,
        });
        true
    }
    /// The turn has ended well, perhaps before Codex said what became of the message.
    pub(super) fn wait(&mut self, pipe: &mut Pipe, turn: &str, out: &mut dyn Sink) {
        let Some(id) = self.waiting.as_ref().map(|sent| sent.id.clone()) else {
            return;
        };
        let is = |v: &Value<'_>| !v["method"].exists() && v["id"].text() == id;
        // The answer is whole either way. Without a reply the window takes the message back.
        let line = pipe
            .taken(&is)
            .or_else(|| pipe.reply(out, SETTLES, &is).ok().flatten());
        if let Some(v) = line.as_deref().and_then(json::parse) {
            self.settle(&v, turn, out);
        }
    }
    /// The message that begins the next turn.
    pub(super) fn late(&self) -> Option<String> {
        self.late.clone()
    }
    /// Whether such a message is left. After a stop nothing more is sent.
    pub(super) fn goes_on(&self, out: &dyn Sink) -> bool {
        self.late.is_some() && !out.cancelled()
    }
    /// Codex has begun a turn with it.
    pub(super) fn begun(&mut self, out: &mut dyn Sink) {
        if self.late.take().is_some() {
            out.steering(Steering::Accepted)
        }
    }
    /// It goes back to the user.
    pub(super) fn back(&mut self, out: &mut dyn Sink) {
        if self.late.take().is_some() {
            out.steering(Steering::Unconfirmed)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{
        git::{fixture::Repo, opinion::Snapshot},
        subscription::{codex_stop::tests::conn, window::Window},
    };

    const BEGUN: &str = r#"{"id":5,"result":{"turn":{"id":"t2","status":"inProgress"}}}
{"method":"turn/started","params":{"threadId":"d","turn":{"id":"t2","status":"inProgress"}}}
{"method":"item/completed","params":{"threadId":"d","turnId":"t2","item":{"type":"agentMessage","id":"m1","text":"Bir.","phase":"final_answer"}}}"#;
    const DONE: &str = r#"{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"t2","status":"completed","error":null}}}"#;
    /// Recorded from `codex app-server` 0.179.
    const LATE: &str = r#"{"error":{"code":-32600,"message":"no active turn to steer"},"id":"huddlemux-steer-t2-1"}"#;
    const NEXT: &str = r#"{"id":6,"result":{"turn":{"id":"t3","status":"inProgress"}}}
{"method":"turn/started","params":{"threadId":"d","turn":{"id":"t3","status":"inProgress"}}}
{"method":"item/completed","params":{"threadId":"d","turnId":"t3","item":{"type":"agentMessage","id":"m2","text":"Iki.","phase":"final_answer"}}}
{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"t3","status":"completed","error":null}}}"#;

    /// A turn into which the user says something. `end` is what Codex says then, and `next`
    /// what it says to a turn that begins with the same words.
    fn turn(end: &str, next: &str) -> (Result<(), String>, Window) {
        let mut codex = conn(&format!(
            "read ask; echo '{BEGUN}'; read steer; echo '{end}'; read more; case $more in *'\"turn/start\"'*'Kısa tut'*) echo '{next}';; esac; read end"
        ));
        codex.pipe.offers.steer = true;
        let mut window = Window::new();
        window.direction = Some("Kısa tut".into());
        let result = codex.codex_turn(Some("[]"), &mut window);
        (result, window)
    }

    #[test]
    fn a_message_that_comes_too_late_for_its_turn_begins_the_next_one() {
        // Codex can refuse it before or after it tells of the end.
        for end in [format!("{LATE}\n{DONE}"), format!("{DONE}\n{LATE}")] {
            let (result, window) = turn(&end, NEXT);
            assert_eq!(result, Ok(()));
            assert_eq!(window.said, "Bir.\n\nIki.\n");
            let told = [Steering::Ready, Steering::Accepted, Steering::Ready];
            assert_eq!(window.steers, told);
        }
    }

    #[test]
    fn a_message_that_comes_too_late_in_a_chat_with_a_goal_goes_into_the_step_that_runs() {
        // Recorded from 0.179: the next step has begun by then, and `turn/start` goes into it.
        let step = r#"{"method":"turn/started","params":{"threadId":"d","turn":{"id":"g1","status":"inProgress"}}}
{"method":"item/agentMessage/delta","params":{"threadId":"d","turnId":"g1","itemId":"m2","delta":"Adım"}}"#;
        let other = LATE.replace(
            "no active turn to steer",
            "expected active turn id `t2` but found `g1`",
        );
        let next = r#"{"id":6,"result":{"turn":{"id":"g1","status":"inProgress"}}}
{"method":"item/completed","params":{"threadId":"d","turnId":"g1","item":{"type":"userMessage","id":"u"}}}
{"method":"item/completed","params":{"threadId":"d","turnId":"g1","item":{"type":"agentMessage","id":"m3","text":"Iki.","phase":"final_answer"}}}
{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"g1","status":"completed","error":null}}}"#;
        for end in [
            format!("{DONE}\n{step}\n{other}"),
            format!("{other}\n{DONE}\n{step}"),
        ] {
            let (result, window) = turn(&end, next);
            assert_eq!(result, Ok(()));
            assert_eq!(window.said, "Bir.\n\nAdım\n\nIki.\n");
            let told = [Steering::Ready, Steering::Accepted, Steering::Ready];
            assert_eq!(window.steers, told);
        }
    }

    /// A step for the goal says `early` before Codex has told that the message goes into it,
    /// and `late` after that. One of them asks for a permission. Gives the answer and the cards.
    fn asks(early: &str, late: &str) -> (String, Vec<String>) {
        let refusal = LATE.replace(
            "no active turn to steer",
            "expected active turn id `t2` but found `g1`",
        );
        let begins = r#"{"method":"turn/started","params":{"threadId":"d","turn":{"id":"g1"}}}"#;
        let named = r#"{"id":6,"result":{"turn":{"id":"g1"}}}"#;
        let ends = |text: &str| {
            format!(
                r#"echo '{{"method":"item/completed","params":{{"threadId":"d","turnId":"g1","item":{{"type":"agentMessage","id":"m3","text":"{text}"}}}}}}
{{"method":"turn/completed","params":{{"threadId":"d","turn":{{"id":"g1","status":"completed"}}}}}}'"#
            )
        };
        let rest = match late {
            "" => format!("read start; read answer; echo '{named}'"),
            late => format!("read start; echo '{named}\n{late}'; read answer"),
        };
        let mut codex = conn(&format!(
            r#"read ask; echo '{BEGUN}'; read steer; echo '{DONE}
{begins}
{early}
{refusal}'; {rest}
case $start in *'"turn/start"'*'Kısa tut'*) ;; *) exit;; esac
case $answer in *'"id":9,'*'"accept"'*) {};; *) {};; esac; read end"#,
            ends("izinli"),
            ends("izinsiz")
        ));
        codex.pipe.offers.steer = true;
        let mut window = Window::new();
        (window.direction, window.allows) = (Some("Kısa tut".into()), true);
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        // The message went out once, and Codex has it.
        assert_eq!(codex.turn, 6);
        let told = [Steering::Ready, Steering::Accepted, Steering::Ready];
        assert_eq!(window.steers, told);
        (window.said, window.asked)
    }

    #[test]
    fn a_step_that_a_late_message_goes_into_can_ask_before_codex_has_said_so() {
        let command = r#"{"method":"item/started","params":{"threadId":"d","turnId":"g1","item":{"type":"commandExecution","id":"i1","command":"make","cwd":"/"}}}"#;
        let asks_command = r#"{"method":"item/commandExecution/requestApproval","id":9,"params":{"threadId":"d","turnId":"g1","itemId":"i1","command":"make","cwd":"/"}}"#;
        let change = r#"{"method":"item/started","params":{"threadId":"d","turnId":"g1","item":{"type":"fileChange","id":"i1","changes":[{"path":"/a.txt","kind":{"type":"add"},"diff":"make"}]}}}"#;
        let asks_change = r#"{"method":"item/fileChange/requestApproval","id":9,"params":{"threadId":"d","turnId":"g1","itemId":"i1"}}"#;
        for (item, request) in [(command, asks_command), (change, asks_change)] {
            for (early, late) in [
                (item.to_owned(), request),
                (format!("{item}\n{request}"), ""),
            ] {
                let (said, asked) = asks(&early, late);
                assert_eq!(said, "Bir.\n\nizinli\n", "{early}");
                assert!(asked.len() == 1 && asked[0].contains("make"), "{asked:?}");
            }
        }
        // A turn that nobody knows, and a command that never began.
        for other in [
            asks_command.replace("g1", "x"),
            asks_command.replace("i1", "i2"),
        ] {
            let (said, asked) = asks(&format!("{command}\n{other}"), "");
            assert_eq!((said.as_str(), asked.len()), ("Bir.\n\nizinsiz\n", 0));
        }
    }

    #[test]
    fn a_message_goes_back_to_the_user_when_codex_does_not_say_that_the_turn_was_over() {
        let back = [Steering::Ready, Steering::Unconfirmed];
        let other = LATE.replace("no active turn to steer", "internal error");
        let (result, window) = turn(&format!("{other}\n{DONE}"), NEXT);
        assert_eq!((result, window.said.as_str()), (Ok(()), "Bir.\n"));
        assert_eq!(window.steers, back);
        // Here the next turn does not take it either.
        let no = r#"{"id":6,"error":{"code":-32600,"message":"no"}}"#;
        let (result, window) = turn(&format!("{LATE}\n{DONE}"), no);
        assert!(result.is_err());
        assert_eq!(window.steers, back);
    }

    /// How many changed files are proven after two such turns. Each writes a whole file and
    /// tells what it has changed since it began.
    fn proven(changes: [(&str, &str, &str); 2]) -> Option<usize> {
        let r = Repo::new();
        r.write("b.txt", "bir\niki\n");
        r.commit("iki");
        let before = Snapshot::capture(&r.dir, "--all").unwrap();
        let step = |turn: &str, (file, text, hunk): (&str, &str, &str)| {
            let diff =
                format!("diff --git a/{file} b/{file}\n--- a/{file}\n+++ b/{file}\n{hunk}\n");
            let path = r.path(file);
            format!(
                "printf '{}' > '{}'; printf '%s\\n' '{{\"method\":\"turn/diff/updated\",\"params\":{{\"threadId\":\"d\",\"turnId\":\"{turn}\",\"diff\":{}}}}}'",
                text.replace('\n', "\\n"),
                path.display().to_string().replace('\'', r"'\''"),
                quote(&diff)
            )
        };
        let [first, second] = changes;
        let next: Vec<_> = NEXT.lines().collect();
        let mut codex = conn(&format!(
            "read ask; echo '{BEGUN}'; {}; read steer; echo '{DONE}\n{LATE}'; read more; echo '{}'; {}; echo '{}'; read end",
            step("t2", first),
            next[..2].join("\n"),
            step("t3", second),
            next[2..].join("\n")
        ));
        codex.pipe.offers.steer = true;
        let mut window = Window::new();
        window.direction = Some("Kısa tut".into());
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        assert_eq!(window.said, "Bir.\n\nIki.\n");
        before
            .finish(&codex.reported_diff)
            .map(|proof| proof.count())
    }

    #[test]
    fn what_was_changed_before_a_message_that_came_too_late_still_counts() {
        let first = ("a.txt", "BIR\niki\nüç\n", "@@ -1 +1 @@\n-bir\n+BIR");
        let other = ("b.txt", "bir\nIKI\n", "@@ -2 +2 @@\n-iki\n+IKI");
        assert_eq!(proven([first, other]), Some(2));
        // The same file again, further down.
        let below = ("a.txt", "BIR\niki\nUC\n", "@@ -3 +3 @@\n-üç\n+UC");
        assert_eq!(proven([first, below]), Some(1));
        // Here the lines of the first change have moved or are gone. That proves nothing.
        let above = ("a.txt", "sıfır\nBIR\niki\nüç\n", "@@ -0,0 +1 @@\n+sıfır");
        assert_eq!(proven([first, above]), None);
        let same = ("a.txt", "Bir\niki\nüç\n", "@@ -1 +1 @@\n-BIR\n+Bir");
        assert_eq!(proven([first, same]), None);
    }

    #[test]
    fn a_message_that_came_too_late_is_not_sent_after_a_stop() {
        let mut window = Window::new();
        let mut direction = Direction {
            late: Some("[]".into()),
            ..Direction::default()
        };
        assert!(direction.goes_on(&window));
        window.stopped = true;
        assert!(!direction.goes_on(&window));
        direction.back(&mut window);
        assert_eq!(window.steers, [Steering::Unconfirmed]);
        assert_eq!(direction.late(), None);
    }
}
