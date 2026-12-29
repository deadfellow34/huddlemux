//! What keeps a long list of sub-agents short: those that are done stand in one line, and
//! what one is doing gets a line of its own only while few of them work.
use super::{Act, pressed};
use crate::{
    lang::text,
    theme::Ink,
    view::{El, glyph},
};
use huddlemux_core::agents::{Agent, Status};
use iced::{Alignment::Center, Length::Fill, Padding, widget::row};

/// A list of so many is short enough as it is.
const FEW: usize = 6;
/// One line in the place of fewer rows gains nothing.
const DONE: usize = 3;
/// With more that work, what each of them does stands behind its name.
const ROOM: usize = 4;

/// Which rows stand in the one line of those that are done. One stays while something that
/// it has started is still of interest, and so does the one in `view`.
pub(crate) fn folded(rows: &[Agent], view: Option<u64>) -> Vec<bool> {
    let mut quiet: Vec<_> = rows.iter().map(|a| a.status == Status::Complete).collect();
    for a in rows
        .iter()
        .filter(|a| a.status != Status::Complete || Some(a.number) == view)
    {
        let mut at = Some(a.number);
        // No chain of parents is longer than the list.
        for _ in 0..rows.len() {
            let Some(i) = rows.iter().position(|r| Some(r.number) == at) else {
                break;
            };
            quiet[i] = false;
            at = rows[i].parent
        }
    }
    if rows.len() <= FEW || quiet.iter().filter(|q| **q).count() < DONE {
        quiet.fill(false)
    }
    quiet
}
/// "12 tamamlandı ›"
pub(crate) fn fold_line<'a>(turn: u64, n: usize, open: bool, c: Ink) -> El<'a> {
    let words = text(format!("{n} tamamlandı")).size(12.5);
    let line = row![
        glyph("check", c.success, 14.),
        words.color(c.muted),
        glyph(if open { "down" } else { "next" }, c.muted, 12.)
    ];
    let line = line.spacing(9).align_y(Center).width(Fill);
    let line = iced::widget::container(line).padding(Padding::from([1, 0]));
    pressed(line, 5., Act::Done(turn).into())
}
/// What a running one does now, and whether there is room for a line with it.
pub(crate) fn doing<'a>(agent: &'a Agent, rows: &[Agent]) -> Option<(&'a str, bool)> {
    let runs = |a: &Agent| a.status == Status::Running;
    let last = agent.history.back().filter(|_| runs(agent))?;
    Some((last, rows.iter().filter(|a| runs(a)).count() <= ROOM))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(statuses: &[(Status, Option<u64>)]) -> Vec<Agent> {
        let row = |(i, (status, parent)): (usize, &(Status, Option<u64>))| {
            let data = format!(
                r#"{{"number":{},"title":"İş","status":"{}","ms":5,"history":["cargo test"]}}"#,
                i + 1,
                status.label()
            );
            let v = huddlemux_core::json::parse(data.as_bytes()).unwrap();
            let mut a = Agent::decode(&v).unwrap();
            a.parent = *parent;
            a
        };
        statuses.iter().enumerate().map(row).collect()
    }

    #[test]
    fn those_that_are_done_stand_in_one_line_when_the_list_is_long() {
        use Status::*;
        let done = (Complete, None);
        let mut all = vec![done; 6];
        assert!(!folded(&rows(&all), None).contains(&true), "short enough");
        all.extend([(Running, Some(2)), (Failed, None)]);
        let list = rows(&all);
        let hidden = folded(&list, None);
        assert_eq!(
            hidden,
            [true, false, true, true, true, true, false, false],
            "the second one has started one that works"
        );
        assert!(!folded(&list, Some(5))[4], "it is the one in view");
        let few = [(Running, None); 6].into_iter().chain([done; 2]);
        assert!(!folded(&rows(&few.collect::<Vec<_>>()), None).contains(&true));
        // Two that name each other as parents are no endless chain.
        let round = [(Running, Some(2)), (Complete, Some(1))];
        assert_eq!(folded(&rows(&round), None), [false, false]);
    }
    #[test]
    fn one_of_another_assistant_says_whose_it_is() {
        let mut agent = rows(&[(Status::Running, None)]).remove(0);
        assert_eq!(super::super::settings(&agent), None);
        agent.by = Some(huddlemux_core::model::Provider::Codex);
        let settings = |agent: &Agent| super::super::settings(agent).unwrap();
        assert_eq!(settings(&agent), "Codex");
        agent.model = "gpt-6-luna".into();
        agent.effort = "high".into();
        let line = settings(&agent);
        assert!(line.starts_with("Codex · "), "{line}");
        assert_eq!(line.matches(" · ").count(), 2, "{line}");
        // Its role would only say the same again.
        agent.role = "Codex".into();
        assert!(!super::super::facts(&agent).contains(&agent.role));
    }
    #[test]
    fn what_one_does_has_a_line_only_beside_few_others() {
        let few = rows(&[(Status::Running, None); 4]);
        assert_eq!(doing(&few[0], &few), Some(("cargo test", true)));
        let many = rows(&[(Status::Running, None); 5]);
        assert_eq!(doing(&many[0], &many), Some(("cargo test", false)));
        let over = rows(&[(Status::Complete, None)]);
        assert_eq!(doing(&over[0], &over), None);
    }
}
