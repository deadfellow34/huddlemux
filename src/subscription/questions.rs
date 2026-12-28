//! Questions in the shape that Codex and Claude Code share: a header, a text and
//! choices with a label and a description.
use crate::{
    json::Value,
    refusal::{QUESTION, Why},
    stream::{Ask, Choice, Question},
};

/// The question as the card shows it. None when its choices cannot be read.
pub(super) fn read(id: &str, asked: &Value<'_>) -> Option<Question> {
    let options = match &asked["options"] {
        Value::Null => &[],
        Value::Array(list) => list.as_slice(),
        _ => return None,
    };
    let choice = |o: &Value<'_>| {
        // Claude Code can add a sketch of what a choice would look like.
        let detail = [o["description"].text(), o["preview"].text()].join("\n\n");
        Choice::new(o["label"].text(), &detail)
    };
    Some(Question {
        options: options.iter().map(choice).collect(),
        ..Question::new(id, asked["header"].text(), asked["question"].text())
    })
}
/// The questions that Codex puts into its answer and goes on without. It marks them itself, so
/// no text is searched for one. None from any other message, and none that cannot be shown
/// whole: the text of the answer has them as well.
pub(super) fn standing(item: &Value<'_>) -> Option<Vec<Question>> {
    let list = item["questions"].items();
    if item["type"].text() != "agentMessage" || list.is_empty() {
        return None;
    }
    // The name of the message keeps the same question apart that is asked once more.
    let question = |(n, asked): (usize, &Value<'_>)| Question {
        free: true,
        options: asked["options"]
            .items()
            .iter()
            .map(|label| Choice::new(label.text(), ""))
            .collect(),
        ..Question::new(
            &format!("{}/{n}", item["id"].text()),
            "",
            asked["title"].text(),
        )
    };
    let list = list.iter().enumerate().map(question).collect();
    ask(Some(list)).ok().map(|ask| ask.questions)
}
/// All of them on one card, or none.
pub(super) fn ask(questions: Option<Vec<Question>>) -> Result<Ask, Why> {
    let ask = Ask::with_questions("Soru", questions.ok_or(QUESTION)?);
    if ask.fits() { Ok(ask) } else { Err(QUESTION) }
}
/// An answer in the words of the provider: the card shows its labels cleaned.
pub(super) fn said<'a>(shown: &Question, asked: &'a Value<'_>, answer: &'a str) -> &'a str {
    let offered = shown.options.iter().position(|o| o.label == answer);
    offered
        .and_then(|i| asked["options"].items().get(i))
        .map_or(answer, |o| o["label"].text())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(item: &str) -> Option<Vec<(String, String, Vec<String>)>> {
        let list = standing(&crate::json::parse(item.as_bytes()).unwrap())?;
        assert!(list.iter().all(|q| q.free && !q.many && !q.secret));
        let labels = |q: &Question| q.options.iter().map(|o| o.label.clone()).collect();
        Some(
            list.iter()
                .map(|q| (q.id.clone(), q.text.clone(), labels(q)))
                .collect(),
        )
    }

    #[test]
    fn only_what_codex_marks_as_a_question_is_one() {
        // As codex-cli 0.179.0 writes it: the text repeats what the field says.
        let asked = r#"{"type":"agentMessage","id":"msg_1","phase":"final_answer","delivery":"async","text":"Hangisi?\n- A\n- B\n\nNe zaman?","questions":[{"title":"Hangisi?","options":["A","B"]},{"title":"Ne zaman?"}]}"#;
        assert_eq!(
            read(asked).unwrap(),
            [
                (
                    "msg_1/0".into(),
                    "Hangisi?".into(),
                    vec!["A".into(), "B".into()]
                ),
                ("msg_1/1".into(), "Ne zaman?".into(), vec![]),
            ]
        );
        for other in [
            // The same words in an ordinary answer.
            r#"{"type":"agentMessage","id":"m","text":"Hangisi?\n- A\n- B"}"#,
            r#"{"type":"agentMessage","id":"m","text":"Hangisi?\n- A\n- B","questions":null}"#,
            r#"{"type":"agentMessage","id":"m","text":"Hangisi?","questions":[]}"#,
            r#"{"type":"plan","id":"m","questions":[{"title":"Hangisi?"}]}"#,
            // A question without words, and choices that look alike.
            r#"{"type":"agentMessage","id":"m","questions":[{"title":" "}]}"#,
            r#"{"type":"agentMessage","id":"m","questions":[{"title":"Hangisi?","options":["A","A"]}]}"#,
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }
}
