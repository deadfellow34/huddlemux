//! A request for the user and its answer on the way over SSH. Both ends use
//! this, and either can be older than the other. So a client says in its hello
//! that it can show all of a request, and the host says that it takes all
//! answers. Without that only an action, its text and a yes or no go across.
use crate::{
    json::{Value, quote},
    stream::{Answer, Ask, Choice, Question},
};

/// For a client that has to say itself what an older host does not know.
pub use crate::refusal::UNSENT;

/// Stands in the features of a host and in those of a client.
pub const FEATURE: &str = "asks";
/// Stands in the features of a client that shows permissions of up to `stream::ROOM`
/// bytes. An older one shows nothing but an error for a long one.
pub const LONG: &str = "long-asks";

/// Nobody can judge a request, and a yes to it may outlive the chat.
const LASTS: &str = "lasting";
/// Characters of the name of a sub-agent.
const BY: usize = 160;

/// What a client without the feature gets: a yes or no to what it knows, and
/// nothing that was not asked before. Its card could hide a part of the rest.
pub(super) fn before(ask: &Ask) -> Option<Ask> {
    let new = matches!(
        ask.action.as_str(),
        "Ağ erişimi" | "Ek izinler" | "MCP aracı"
    );
    (ask.permission() && ask.known() && !new).then(|| Ask {
        session: None,
        lasting: false,
        ..ask.clone()
    })
}

/// The fields of a request, without the braces around them.
pub fn write(ask: &Ask) -> String {
    let mut text = format!(
        r#""action":{},"detail":{}"#,
        quote(&ask.action),
        quote(&ask.detail)
    );
    if let Some(session) = &ask.session {
        text.push_str(&format!(r#","session":{}"#, quote(session)))
    }
    if ask.lasting || ask.unsure {
        text.push_str(r#","lasting":true"#)
    }
    if ask.plan {
        text.push_str(r#","plan":true"#)
    }
    // For a window that would say yes by itself. One of 0.23.6 only knows that it must not do
    // that to a lasting one, so each is called that, and this says whether it is true.
    if ask.unsure {
        let what = if ask.lasting {
            quote(LASTS)
        } else {
            "true".into()
        };
        text.push_str(&format!(r#","unsure":{what}"#))
    }
    // Only for the title of the card. An older window names the assistant of the chat.
    if !ask.by.is_empty() {
        text.push_str(&format!(r#","by":{}"#, quote(&ask.by)))
    }
    if !ask.questions.is_empty() {
        let list = ask.questions.iter().map(question);
        let list = list.collect::<Vec<_>>().join(",");
        text.push_str(&format!(r#","questions":[{list}]"#))
    }
    text
}
fn question(q: &Question) -> String {
    let option = |o: &Choice| {
        let (label, detail) = (quote(&o.label), quote(&o.detail));
        format!(r#"{{"label":{label},"detail":{detail}}}"#)
    };
    format!(
        r#"{{"id":{},"title":{},"text":{},"many":{},"free":{},"secret":{},"options":[{}]}}"#,
        quote(&q.id),
        quote(&q.title),
        quote(&q.text),
        q.many,
        q.free,
        q.secret,
        q.options.iter().map(option).collect::<Vec<_>>().join(",")
    )
}
/// The request a host sent. None when not all of it can be shown here.
pub fn read(v: &Value<'_>) -> Option<Ask> {
    let (action, detail) = (v["action"].text(), v["detail"].text());
    let ask = if v["plan"].yes() {
        Ask::with_plan(action, detail)
    } else {
        Ask::new(action, detail)
    };
    let ask = Ask {
        session: match &v["session"] {
            Value::Null => None,
            text => Some(crate::stream::visible(text.text())),
        },
        lasting: v["lasting"].yes() && !v["unsure"].yes(),
        unsure: v["unsure"].yes() || v["unsure"].text() == LASTS,
        by: crate::stream::visible(v["by"].text())
            .chars()
            .take(BY)
            .collect(),
        questions: match &v["questions"] {
            Value::Null => vec![],
            Value::Array(list) => list.iter().map(asked).collect(),
            _ => return None,
        },
        ..ask
    };
    ask.fits().then_some(ask)
}
fn asked(v: &Value<'_>) -> Question {
    let option = |o: &Value<'_>| Choice::new(o["label"].text(), o["detail"].text());
    Question {
        many: v["many"].yes(),
        free: v["free"].yes(),
        secret: v["secret"].yes(),
        options: v["options"].items().iter().map(option).collect(),
        ..Question::new(v["id"].text(), v["title"].text(), v["text"].text())
    }
}

/// Questions that the assistant goes on without, for the word about a running turn. An older
/// window does not look at them, and the text of the answer has them too.
pub(super) fn standing(questions: &[Question]) -> String {
    if questions.is_empty() {
        return String::new();
    }
    let list: Vec<_> = questions.iter().map(question).collect();
    format!(r#""standing":[{}],"#, list.join(","))
}
/// The same in the window. None of them when not all can be shown.
pub fn stand(list: &Value<'_>) -> Vec<Question> {
    let list = list.items().iter().map(asked).collect();
    let ask = Ask::with_questions("Soru", list);
    if ask.fits() { ask.questions } else { vec![] }
}

/// The fields of an answer. A host that knows only `allow` reads the rest as a no.
pub fn reply(answer: &Answer) -> String {
    match answer {
        Answer::Allow => r#""allow":true"#.into(),
        Answer::Session => r#""allow":true,"decision":"session""#.into(),
        Answer::Deny => r#""allow":false"#.into(),
        Answer::DenyWith(note) => {
            format!(r#""allow":false,"decision":"deny","note":{}"#, quote(note))
        }
        Answer::Choices(rows) => {
            let row = |r: &Vec<String>| r.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
            let rows = rows.iter().map(|r| format!("[{}]", row(r)));
            let rows = rows.collect::<Vec<_>>().join(",");
            format!(r#""allow":false,"decision":"choices","answers":[{rows}]"#)
        }
    }
}
/// The answer a client sent. None when it contradicts itself or is unknown.
/// Whether it fits its request is still open: see `Ask::settle`.
pub fn answer(v: &Value<'_>) -> Option<Answer> {
    let Value::Bool(allow) = v["allow"] else {
        return None;
    };
    let known = !v["decision"].exists();
    Some(match (v["decision"].text(), allow) {
        ("", true) if known => Answer::Allow,
        ("", false) if known => Answer::Deny,
        ("session", true) => Answer::Session,
        ("deny", false) => Answer::DenyWith(v["note"].text().into()),
        ("choices", false) => {
            let text = |s: &Value<'_>| match s {
                Value::String(s) => Some(s.to_string()),
                _ => None,
            };
            let row = |r: &Value<'_>| match r {
                Value::Array(row) => row.iter().map(text).collect::<Option<Vec<_>>>(),
                _ => None,
            };
            let Value::Array(rows) = &v["answers"] else {
                return None;
            };
            Answer::Choices(rows.iter().map(row).collect::<Option<_>>()?)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn over(ask: &Ask) -> Option<Ask> {
        read(&parse(format!("{{{}}}", write(ask)).as_bytes()).unwrap())
    }
    fn asks() -> [Ask; 5] {
        let plain = Ask::new("Komut", "{\"command\":\"ls\t\\\"ı\\\"\"}");
        let session = Ask {
            session: Some("Aynı komut için izin istenmez.".into()),
            lasting: true,
            by: "Codex · Testleri yaz".into(),
            unsure: true,
            ..plain.clone()
        };
        let unsure = Ask {
            unsure: true,
            ..plain.clone()
        };
        let plan = Ask::with_plan("Plan", "# Başlık\n\n1. İlk iş");
        let asking = Ask::with_questions(
            "Soru",
            vec![
                Question {
                    many: true,
                    options: vec![Choice::new("Evet", "Bir\niki"), Choice::new("Hayır", "")],
                    ..Question::new("a", "Başlık", "Hangisi?")
                },
                Question {
                    free: true,
                    secret: true,
                    ..Question::new("b", "", "Anahtar?")
                },
            ],
        );
        [plain, session, unsure, plan, asking]
    }

    #[test]
    fn a_request_arrives_as_it_was_sent() {
        for ask in asks() {
            assert_eq!(over(&ask).as_ref(), Some(&ask));
        }
        // What an older host sends.
        let old = parse(br#"{"token":"t","action":"Komut","detail":"ls"}"#).unwrap();
        assert_eq!(read(&old), Some(Ask::new("Komut", "ls")));
    }

    #[test]
    fn a_request_that_cannot_be_shown_whole_is_none() {
        for text in [
            "{}",
            r#"{"action":"Komut","detail":""}"#,
            r#"{"action":"","detail":"ls"}"#,
            r#"{"action":"Komut","detail":"ls","session":5}"#,
            r#"{"action":"Plan","detail":"x","plan":true,"session":"y"}"#,
            r#"{"action":"Soru","detail":"","questions":[]}"#,
            r#"{"action":"Soru","detail":"","questions":"x"}"#,
            // Without them it would look like a permission to answer with a yes.
            r#"{"action":"Komut","detail":"ls","questions":"x"}"#,
            r#"{"action":"Soru","detail":"","questions":[{"id":"a","text":"?"}]}"#,
            r#"{"action":"Soru","detail":"x","questions":[{"id":"a","text":"?","free":true}]}"#,
            &format!(
                r#"{{"action":"Komut","detail":"{}"}}"#,
                "x".repeat(crate::stream::ROOM + 1)
            ),
        ] {
            assert_eq!(read(&parse(text.as_bytes()).unwrap()), None, "{text}");
        }
    }

    #[test]
    fn an_answer_arrives_as_it_was_given() {
        let rows = vec![vec!["Evet".into(), "\"ı\"\n".into()], vec![]];
        for (given, allow) in [
            (Answer::Allow, true),
            (Answer::Session, true),
            (Answer::Deny, false),
            (Answer::DenyWith("Önce\ntest et".into()), false),
            (Answer::Choices(rows), false),
        ] {
            let text = format!("{{{}}}", reply(&given));
            let v = parse(text.as_bytes()).unwrap();
            // An older host reads nothing but this.
            assert_eq!(v["allow"].yes(), allow, "{text}");
            assert_eq!(answer(&v), Some(given));
        }
    }

    #[test]
    fn a_contradicting_or_unknown_answer_is_none() {
        for text in [
            "{}",
            r#"{"allow":"true"}"#,
            r#"{"allow":null,"decision":"session"}"#,
            r#"{"allow":false,"decision":"session"}"#,
            r#"{"allow":true,"decision":"deny"}"#,
            r#"{"allow":true,"decision":"choices","answers":[["a"]]}"#,
            r#"{"allow":false,"decision":"choices"}"#,
            r#"{"allow":false,"decision":"choices","answers":["a"]}"#,
            r#"{"allow":false,"decision":"choices","answers":[["a",5]]}"#,
            r#"{"allow":true,"decision":"always"}"#,
            r#"{"allow":true,"decision":""}"#,
            r#"{"allow":true,"decision":5}"#,
        ] {
            assert_eq!(answer(&parse(text.as_bytes()).unwrap()), None, "{text}");
        }
    }
}
