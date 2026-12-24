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
