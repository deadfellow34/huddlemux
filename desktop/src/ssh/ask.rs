//! Requests of an agent on another computer: from the host to a card, and the
//! answer back. An older host sends and takes no more than a yes or no.
use super::*;
use huddlemux_core::{
    remote::bridge::{OWN_TURNS, ask},
    stream::{Answer, Ask},
};

/// What this client can show and answer, for its first message to a host.
pub(super) fn hello() -> Value {
    let mut hello = json!({"op":"hello","features":[ask::FEATURE, OWN_TURNS]});
    // What a review or a question tells an assistant over there is in this language too.
    if crate::lang::english() {
        hello[huddlemux_core::lang::FEATURE] = json!("en")
    }
    hello
}
/// Whether the host takes more than a yes or no.
pub(super) fn whole(hello: &Value) -> bool {
    items(&hello["features"]).iter().any(|v| v == ask::FEATURE)
}
/// The request a host sent. None when not all of it can be shown.
pub(super) fn read(permit: &Value) -> Option<Ask> {
    ask::read(&huddlemux_core::json::parse(permit.to_string().as_bytes())?)
}
/// The answer for the host, and what the user has to know about it. It has to
/// fit already here: an older host looks at nothing but the yes or no.
fn reply(token: &str, asked: &Ask, answer: Answer, whole: bool) -> (Value, Option<&'static str>) {
    let answer = asked.settle(answer);
    let fields = format!("{{{}}}", ask::reply(&answer));
    // The core writes sound JSON. Should it ever not, then this is no yes.
    let no = |_| json!({"allow":false});
    let mut request: Value = serde_json::from_str(&fields).unwrap_or_else(no);
    request["op"] = json!("answer");
    request["token"] = json!(token);
    let lost = !whole && matches!(answer, Answer::DenyWith(_));
    (request, lost.then_some(ask::UNSENT))
}
impl App {
    /// Sends the answer to a request of this tab. The host checks it again before
    /// the agent gets it.
    pub(crate) fn ssh_answer(&mut self, id: u64, key: u64, answer: Answer) -> Task<Msg> {
        let mut tabs = self.tabs.iter_mut();
        let Some(t) = tabs.find(|t| t.id == id && t.busy && !t.cancelled) else {
            return Task::none();
        };
        let Some(s) = &t.ssh else {
            return Task::none();
        };
        let (Some(i), Some(token)) = (
            t.pending.iter().position(|p| p.key == key),
            s.tokens.get(&key).cloned(),
        ) else {
            return Task::none();
        };
        let whole = self.ssh.links.get(&s.space).is_some_and(|l| l.asks);
        // An older host does not pass the words on.
        let kept = if whole { &answer } else { &Answer::Deny };
        let ask = t.settle(i, kept);
        let (request, lost) = reply(&token, &ask, answer, whole);
        if let Some(lost) = lost {
            t.notice = lost.into()
        }
        self.ssh_request(id, Op::Decision, request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        permit::Act,
        worker::{PATIENCE, Request as Card},
    };
    use huddlemux_core::stream::{Choice, Question};

    fn command() -> Ask {
        Ask {
            session: Some("Aynı komut için izin istenmez.".into()),
            lasting: true,
            ..Ask::new("Komut", "ls \"ı\"\nİkinci satır")
        }
    }
    fn question() -> Ask {
        let q = Question {
            options: vec![Choice::new("Evet", "Bir"), Choice::new("Hayır", "")],
            ..Question::new("a", "Şema", "Hangisi?")
        };
        Ask::with_questions("Soru", vec![q])
    }
    /// A request the way a host puts it into its frame.
    fn permit(ask: &Ask) -> Value {
        let text = format!(r#"{{"token":"t",{}}}"#, ask::write(ask));
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn a_request_and_its_answer_survive_the_way() {
        for ask in [command(), question(), Ask::with_plan("Plan", "# Plan")] {
            assert_eq!(read(&permit(&ask)), Some(ask));
        }
        assert_eq!(read(&json!({"token":"t","action":"Komut"})), None);
        for (asked, answer) in [
            (command(), Answer::Allow),
            (command(), Answer::Session),
            (command(), Answer::Deny),
            (command(), Answer::DenyWith("Önce \"sor\".".into())),
            (question(), Answer::Choices(vec![vec!["Evet".into()]])),
        ] {
            let (request, lost) = reply("jeton", &asked, answer.clone(), true);
            assert_eq!(
                (&request["op"], &request["token"], lost),
                (&json!("answer"), &json!("jeton"), None)
            );
            let text = request.to_string();
            let v = huddlemux_core::json::parse(text.as_bytes()).unwrap();
            assert_eq!(ask::answer(&v), Some(answer));
        }
    }

    #[test]
    fn an_answer_that_does_not_fit_leaves_as_a_no() {
        // An older host would take each of these for what `allow` says.
        let plain = Ask::new("Komut", "ls");
        for (asked, answer) in [
            (&plain, Answer::Session),
            (&plain, Answer::Choices(vec![vec!["Evet".into()]])),
            (&question(), Answer::Allow),
            (&question(), Answer::Session),
            (&question(), Answer::Choices(vec![vec!["Belki".into()]])),
        ] {
            let (request, _) = reply("t", asked, answer, false);
            assert_eq!(request, json!({"op":"answer","token":"t","allow":false}));
        }
        let (request, _) = reply("t", &plain, Answer::Allow, false);
        assert_eq!(request, json!({"op":"answer","token":"t","allow":true}));
        let note = Answer::DenyWith("Önce sor.".into());
        let (request, lost) = reply("t", &plain, note, false);
        assert_eq!(
            (&request["allow"], lost),
            (&json!(false), Some(ask::UNSENT))
        );
    }

    #[test]
    fn both_ends_say_what_they_can_do() {
        assert_eq!(
            hello(),
            json!({"op":"hello","features":["asks","own-turns-v1"]})
        );
        crate::lang::choose(crate::lang::Language::English);
        assert_eq!(hello()["lang"], "en");
        crate::lang::choose(Default::default());
        assert!(whole(&json!({"features":["poll","asks"]})));
        for old in [
            json!({"features":["poll"]}),
            json!({}),
            json!({"features":"asks"}),
        ] {
            assert!(!whole(&old));
        }
    }

    #[test]
    fn an_answer_takes_its_card_along_and_an_old_host_gets_no_note() {
        let (mut a, _) = App::new();
        let t = a.tab();
        t.ssh = Some(Target {
            tokens: HashMap::from([(4, "jeton".into()), (5, "başka".into())]),
            ..Target::default()
        });
        (t.busy, t.turn) = (true, 1);
        let card = |key| Card::of(1, 1, key, command(), Some(PATIENCE));
        t.pending = vec![card(4), card(5), card(6)];
        t.begin_attempt("Soru".into(), None);
        let keys = |a: &App| {
            a.current()
                .pending
                .iter()
                .map(|r| r.key)
                .collect::<Vec<_>>()
        };
        // No host ever named this one.
        let _ = a.respond(1, 1, 6, Answer::Allow);
        assert_eq!(keys(&a), [4, 5, 6]);
        let _ = a.respond(1, 1, 4, Answer::Session);
        assert_eq!(keys(&a), [5, 6]);
        assert!(a.current().notice.is_empty());
        let _ = a.respond(1, 1, 5, Answer::DenyWith("Önce sor.".into()));
        assert_eq!(keys(&a), [6]);
        assert!(a.current().notice.contains("notun iletilemedi"));
        // What did not arrive is not shown as said.
        assert!(a.current().docs[1].pieces.is_empty());
        // The buttons of the card take the same way.
        let yes = |turn| Msg::Permit((1, turn, 6), Act::Give(Answer::Allow));
        let _ = a.update(yes(1));
        a.tab().reply.rest();
        let _ = a.update(yes(2));
        assert_eq!(keys(&a), [6]);
        a.tab().ssh.as_mut().unwrap().tokens.insert(6, "son".into());
        let _ = a.update(yes(1));
        assert!(keys(&a).is_empty());
        a.tab().pending = vec![card(6)];
        a.tab().cancelled = true;
        let _ = a.respond(1, 1, 6, Answer::Deny);
        assert_eq!(keys(&a), [6]);
    }
}
