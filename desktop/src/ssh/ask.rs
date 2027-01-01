//! Requests of an agent on another computer: from the host to a card, and the
//! answer back. An older host sends and takes no more than a yes or no.
use super::*;
use huddlemux_core::{
    accounts,
    remote::bridge::{OWN_TURNS, ask, silence},
    stream::{Answer, Ask, Question},
};
use std::time::Duration;

/// After so long without a request the window says that it is still there.
pub(super) const SPEAKS: Duration = Duration::from_secs(12);
/// After so long without a word the host takes the window for gone and gives its chats free, as
/// soon as no answer is at work there any more. By then ssh has long given up here
/// (`ServerAliveInterval`), and the last answer has come also over a slow line.
const GONE: Duration = Duration::from_secs(60);
/// What this client can show and answer, for its first message to a host.
pub(super) fn hello() -> Value {
    let mut hello = json!({"op":"hello","features":[ask::FEATURE, ask::LONG, OWN_TURNS]});
    if let Some(all) = hello["features"].as_array_mut() {
        all.push(accounts::FEATURE.into())
    }
    hello[silence::ALIVE] = json!(GONE.as_secs());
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
/// Questions that the assistant goes on without. An older host tells none.
pub(super) fn standing(v: &Value) -> Vec<Question> {
    let list = v["standing"].to_string();
    let list = huddlemux_core::json::parse(list.as_bytes());
    list.map_or_else(Vec::new, |list| ask::stand(&list))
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
        t.ssh.as_mut().unwrap().deciding.insert(key);
        self.ssh_request(id, Op::Decision(key), request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        permit::Act,
        worker::{PATIENCE, Request as Card},
    };
    use huddlemux_core::stream::Choice;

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
            json!({"op":"hello","alive":60,"features":["asks","long-asks","own-turns-v1","accounts-v1"]})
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
    fn manual_refresh_recovers_the_live_card_without_resending_or_approving() {
        let (mut a, _) = App::new();
        a.far("Ofis", "/srv/project".into());
        let sent = a.far_tells_back(|v| {
            json!({
                "reply": {"v":1,"revision":v["revision"],"active":true,"delta":"","offset":0},
                "permits":[{"token":"a".repeat(24),"action":"Komut","detail":"cargo test"}],
                "patient":true
            })
        });
        a.tab().busy = true;
        a.tab().ssh.as_mut().unwrap().key = 7;
        let initial = a.ssh_pulse();
        crate::testing::run(&mut a, initial, |msg| matches!(msg, Msg::Ssh(_)));
        assert_eq!(a.current().pending.len(), 1, "{:?}", sent.lock().unwrap());
        sent.lock().unwrap().clear();
        let t = a.tab();
        let id = t.id;
        let key = t.pending[0].key;
        t.pending.clear();
        let target = t.ssh.as_mut().unwrap();
        target.quiet_polls = 20;
        target.last_poll = Some(Instant::now());
        let actions = a.update(Msg::ReviewRequests(id));
        crate::testing::run(&mut a, actions, |msg| matches!(msg, Msg::Ssh(_)));
        assert_eq!(a.current().pending.len(), 1);
        assert_ne!(a.current().pending[0].key, key);
        let calls = sent.lock().unwrap();
        assert_eq!(calls.iter().filter(|v| v["op"] == "poll").count(), 1);
        assert!(
            !calls
                .iter()
                .any(|v| v["op"] == "answer" || v["op"] == "send")
        );
    }

    #[test]
    fn only_the_failed_answer_reopens_when_two_are_pending() {
        let (mut a, _) = App::new();
        a.far("Ofis", "/srv/project".into());
        let _heard = a.far_hears();
        let both = json!({"permits":[
            {"token":"a".repeat(24),"action":"Komut","detail":"ls"},
            {"token":"b".repeat(24),"action":"Komut","detail":"pwd"}
        ]});
        let _ = a.far_tells_of(true, both.clone());
        for _ in 0..2 {
            a.tab().reply.rest();
            let t = a.current();
            let key = (t.id, t.turn, t.pending[0].key);
            let _ = a.update(Msg::Permit(key, Act::Give(Answer::Deny)));
        }
        assert!(a.current().pending.is_empty());
        let _ = a.far_misses_the_answer();
        let _ = a.far_tells_of(true, both);
        assert_eq!(a.current().pending.len(), 1);
        assert_eq!(a.current().pending[0].ask.detail, "pwd");
    }

    #[test]
    fn a_request_whose_answer_did_not_arrive_is_shown_again() {
        let (mut a, _) = App::new();
        a.far("Ofis", "/srv/proje".into());
        let _heard = a.far_hears();
        let card = |a: &App| {
            let first = a.current().pending.first();
            first.map(|r| (a.current().id, r.turn, r.key))
        };
        let _ = a.far_asks();
        let first = card(&a).expect("a card");
        a.tab().reply.rest();
        let _ = a.update(Msg::Permit(first, Act::Give(Answer::Allow)));
        // The host has not got it yet.
        let _ = a.far_asks();
        assert_eq!(card(&a), None);
        let _ = a.far_misses_the_answer();
        assert!(!a.current().error.is_empty());
        let _ = a.far_asks();
        assert!(card(&a).is_some_and(|again| again != first));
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
