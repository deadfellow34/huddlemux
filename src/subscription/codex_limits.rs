//! What Codex says about the quota beside a turn, and once more when one has used it up.
use super::{Backend, empty_limits};
use crate::{
    failure::{self, Failure, Kind},
    json::{self, Value},
    quota::Quota,
    stream::Sink,
};
use std::time::Duration;

const READ: &str = "account/rateLimits/read";
/// The first message of a connection asks under this name.
const FIRST: &str = "huddlemux-limits";
/// The turn is over by then, so nobody waits long.
const WAIT: Duration = Duration::from_secs(4);

impl Backend {
    /// Asks without waiting. The reply comes with the lines of the turn.
    pub(super) fn ask_limits(&mut self) -> Result<(), String> {
        self.pipe.send(&format!(
            r#"{{"method":"{READ}","id":"{FIRST}","params":{{}}}}"#
        ))
    }
    /// True when the line is about the quota.
    pub(super) fn limits(&self, v: &Value<'_>, out: &mut dyn Sink) -> bool {
        let answer = v["id"].text() == FIRST;
        if answer || v["method"].text() == "account/rateLimits/updated" {
            self.told_limits(v, answer, out);
            return true;
        }
        false
    }
    fn told_limits(&self, v: &Value<'_>, answer: bool, out: &mut dyn Sink) {
        if v["error"].exists() {
            return;
        }
        let limits = if v["result"].exists() {
            &v["result"]
        } else {
            &v["params"]
        };
        let mut cards = crate::allowance::codex(limits, crate::time::now());
        for c in &mut cards {
            c.account = c.account.or(self.pipe.account)
        }
        let full = answer && (!cards.is_empty() || empty_limits(limits));
        out.limits(cards, full);
        if let Some(mut q) = Quota::live(&limits["rateLimitsByLimitId"]["codex"])
            .or_else(|| Quota::live(&limits["rateLimits"]))
        {
            q.account = q.account.or(self.pipe.account);
            out.state().quota = Some(q);
            out.refresh();
        }
    }
    /// Tells what was wrong with a message or a summary. A refusal for a used-up quota brings
    /// windows without numbers, and its process ends with the turn. So Codex is asked now when
    /// the quota is there again.
    pub(super) fn codex_failed(&mut self, error: &Value<'_>, out: &mut dyn Sink) -> Kind {
        let failure = Failure::provider(error);
        let kind = failure.kind;
        failure::tell(failure, &failure::words(error), out);
        if kind == Kind::Quota {
            self.read_limits(WAIT, out)
        }
        kind
    }
    /// The turn has failed either way: without a reply the numbers from before stay.
    fn read_limits(&mut self, limit: Duration, out: &mut dyn Sink) {
        if let Ok(Some(line)) = self.pipe.query_for(READ, "{}", out, limit)
            && let Some(v) = json::parse(&line)
        {
            self.told_limits(&v, true, out)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::subscription::{codex_stop::tests::conn, window::Window};
    use std::time::Instant;

    /// Recorded: the server refuses a message with 429.
    const FULL: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/subscription/codex_limits/full.txt"
    );
    const BEFORE: &str = r#"{"method":"account/rateLimits/updated","params":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":93,"windowDurationMins":300,"resetsAt":4000000000},"planType":"plus"}}}"#;

    const NOW: &str = r#"{"id":"huddlemux-account/rateLimits/read","result":{"accountId":null,"rateLimits":{"limitId":"codex","primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":4000003600},"secondary":null,"planType":"plus","rateLimitReachedType":"rate_limit_reached"},"rateLimitsByLimitId":{"codex":{"limitId":"codex","primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":4000003600},"secondary":null,"planType":"plus"}}}}"#;

    /// The windows of the quota as the window knows them.
    fn known(window: &mut Window) -> Vec<(Option<f64>, Option<i64>)> {
        let cards = &window.state().limits;
        let rows = cards.iter().flat_map(|card| &card.windows);
        rows.map(|row| (row.remaining, row.reset)).collect()
    }
    /// The same after a turn that failed.
    fn after(reply: &str) -> Vec<(Option<f64>, Option<i64>)> {
        let mut codex = conn(&format!(
            "read ask; echo '{BEFORE}'; cat '{FULL}'; read again; case $again in *'\"{READ}\"'*) {reply};; esac; read end"
        ));
        let mut window = Window::new();
        let why = codex.codex_turn(Some("[]"), &mut window).unwrap_err();
        assert!(why.contains("usage limit"), "{why}");
        known(&mut window)
    }

    #[test]
    fn a_reason_that_nobody_knows_comes_in_the_words_of_codex() {
        let ends = |info: &str| {
            let mut codex = conn(&format!(
                r#"read ask; echo '{{"id":5,"result":{{"turn":{{"id":"t2"}}}}}}
{{"method":"turn/completed","params":{{"threadId":"d","turn":{{"id":"t2","status":"failed","error":{{"message":"The model needs a newer version of Codex.","codexErrorInfo":"{info}"}}}}}}}}'; read end"#
            ));
            let mut window = Window::new();
            assert!(codex.codex_turn(Some("[]"), &mut window).is_err());
            let told = |e: &&String| e.contains("needs a newer version");
            window.events.iter().filter(told).count()
        };
        assert_eq!(ends("badRequest"), 1);
        assert_eq!(ends("usageLimitExceeded"), 0);
    }

    #[test]
    fn a_turn_that_met_a_used_up_quota_knows_when_it_is_there_again() {
        assert_eq!(
            after(&format!("echo '{NOW}'")),
            [(Some(0.), Some(4000003600))]
        );
    }

    #[test]
    fn a_server_that_does_not_say_when_the_quota_is_back_holds_nothing_up() {
        let refused = r#"{"id":"huddlemux-account/rateLimits/read","error":{"code":-32600,"message":"chatgpt authentication required to read rate limits"}}"#;
        assert_eq!(
            after(&format!("echo '{refused}'")),
            [(Some(7.), Some(4000000000))]
        );
        assert_eq!(after("exit"), [(Some(7.), Some(4000000000))]);
        let (mut silent, start) = (conn("exec sleep 100"), Instant::now());
        silent.read_limits(Duration::from_millis(60), &mut Window::new());
        assert!(start.elapsed() < WAIT);
    }

    #[test]
    fn a_refused_message_and_a_failed_summary_know_it_as_well() {
        let refused = |id: &str| {
            format!(
                r#"echo '{{"id":{id},"error":{{"code":-32600,"message":"full","codexErrorInfo":"usageLimitExceeded"}}}}'"#
            )
        };
        for (summary, why) in [
            (false, refused("5")),
            (true, refused(r#""huddlemux-compact""#)),
            (true, format!("cat '{FULL}'")),
        ] {
            let mut codex = conn(&format!(
                "read ask; {why}; read again; case $again in *'\"{READ}\"'*) echo '{NOW}';; esac; read end"
            ));
            let mut window = Window::new();
            let end = if summary {
                codex.codex_compact(false, &mut window)
            } else {
                codex.codex_turn(Some("[]"), &mut window)
            };
            assert!(end.is_err());
            assert_eq!(known(&mut window), [(Some(0.), Some(4000003600))], "{why}");
        }
    }
}
