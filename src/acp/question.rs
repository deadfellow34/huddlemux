//! The question that Antigravity asks with a step of its own. It writes the same words into its
//! answer and ends the turn, so nobody waits for the card and the next message is the reply.
use crate::{
    json::Value,
    stream::{Ask, Choice, Question},
};

/// None for every other step, and when not all of it can be shown.
pub(super) fn asked(step: &Value<'_>) -> Option<Vec<Question>> {
    let list = step["rawInput"]["questions"].items();
    if step["name"].text() != "ask_question" || list.is_empty() {
        return None;
    }
    // The name of the step keeps the same question apart that is asked once more.
    let question = |(n, asked): (usize, &Value<'_>)| Question {
        free: true,
        many: asked["is_multi_select"].yes(),
        options: asked["options"].items().iter().map(choice).collect(),
        ..Question::new(
            &format!("{}/{n}", step["toolCallId"].text()),
            "",
            asked["question"].text(),
        )
    };
    let ask = Ask::with_questions("Soru", list.iter().enumerate().map(question).collect());
    ask.fits().then_some(ask.questions)
}
fn choice(option: &Value<'_>) -> Choice {
    let label = Some(option.text()).filter(|label| !label.is_empty());
    Choice::new(label.unwrap_or(option["label"].text()), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_step_that_asks_is_a_question() {
        let read = |step: &str| asked(&crate::json::parse(step.as_bytes()).unwrap());
        // As agy 1.6.4 sends it.
        let step = r#"{"sessionUpdate":"tool_call","toolCallId":"call_1","name":"ask_question","status":"in_progress","kind":"other","title":"ask_question","rawInput":{"questions":[{"is_multi_select":false,"options":["Kırmızı","Mavi"],"question":"Hangi renk?"},{"is_multi_select":true,"options":["A","B"],"question":"Hangileri?"}]}}"#;
        let list = read(step).unwrap();
        let said = |q: &Question| (q.id.clone(), q.text.clone(), q.many, q.free);
        let said: Vec<_> = list.iter().map(said).collect();
        assert_eq!(
            said,
            [
                ("call_1/0".into(), "Hangi renk?".into(), false, true),
                ("call_1/1".into(), "Hangileri?".into(), true, true)
            ]
        );
        let labels = list[0].options.iter().map(|o| &*o.label);
        assert_eq!(labels.collect::<Vec<_>>(), ["Kırmızı", "Mavi"]);
        for other in [
            // The same words anywhere else, and a question that says nothing.
            step.replace("ask_question", "run_command"),
            step.replace("Hangileri?", " "),
            r#"{"toolCallId":"call_1","name":"ask_question","rawInput":{"questions":[]}}"#.into(),
            r#"{"toolCallId":"call_1","name":"ask_question","status":"completed"}"#.into(),
        ] {
            assert_eq!(read(&other), None, "{other}");
        }
    }
}
