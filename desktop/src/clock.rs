//! Message clocks, day headings and turn footers. Times are those of the
//! computer the window runs on (huddlemux_core::time) and shown only when known: a
//! message without a provider or local time gets none.
use crate::{
    app::Doc,
    theme::Ink,
    turn::{Attempt, Step},
    view::{El, line, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{container, row},
};
use std::ops::Range;

/// Height of the clock line under a dated user bubble (12 or 13 px text
/// plus room above). Fixed, so the Doc height estimate matches it.
pub const CLOCK_H: f32 = 20.;
/// Height of a day heading.
const HEADING_H: f32 = 20.;
/// Room between a day heading and the message under it.
pub const HEADING_SPACING: f32 = 18.;
/// Right inset of the bubble clock, the bubble's own text inset.
const BUBBLE_INSET: u16 = 19;

/// The time a message is filed under: its own, or for a live answer the
/// turn's start.
fn stamp(d: &Doc) -> Option<i64> {
    d.at.or_else(|| d.attempt.as_ref().and_then(|a| a.started))
}

/// Day key of message `j`. An undated question borrows its answer's day
/// (the API journal dates only the answer), so a heading never separates a
/// question from its answer.
fn key(docs: &[Doc], j: usize) -> Option<i64> {
    let d = &docs[j];
    stamp(d).or_else(|| {
        d.user
            .then(|| docs.get(j + 1).filter(|n| !n.user).and_then(stamp))
            .flatten()
    })
}

/// Date headings ("21 Aralık 2026") for the messages in `range`, one per
/// message: Some where it opens a new local day. The first dated message
/// gets one unless it is from today. A hidden message has no heading and
/// leaves its day to the next one. One pass per frame: the scan back for
/// the closest earlier dated message stops at the first one it finds.
pub fn day_breaks(
    docs: &[Doc],
    range: Range<usize>,
    hidden: impl Fn(usize) -> bool,
    now: i64,
) -> Vec<Option<String>> {
    let range = range.start.min(docs.len())..range.end.min(docs.len());
    let key = |j: usize| (!hidden(j)).then(|| key(docs, j)).flatten();
    let mut previous = (0..range.start).rev().find_map(key);
    range
        .map(|i| {
            let at = key(i)?;
            let heading = time::opens_day(previous, at, now).then(|| time::calendar(at));
            previous = Some(at);
            heading
        })
        .collect()
}

/// End of a finished turn: "1dk 54sn sürdü · 10:40" when it was seen from
/// its start, only "10:40" for a turn first seen in the middle (terminal
/// watch). None while it runs or when its end was not observed.
pub fn turn_footer(a: &Attempt) -> Option<String> {
    let end = time::clock(a.ended?);
    Some(match a.started {
        Some(_) if a.seconds() > 0 => format!("{} sürdü · {end}", time::elapsed(a.seconds())),
        _ => end,
    })
}

/// Footer of an answer: the turn's for a live answer, else its own clock.
pub fn footer(d: &Doc) -> Option<String> {
    match &d.attempt {
        Some(a) => turn_footer(a),
        None => d.at.map(time::clock),
    }
}

/// A finished turn that wrote no answer text and did not fail (tools only).
/// With the clocks it gets the footer band a text answer has, so its live
/// answer holds that band too; a failed or stopped turn has its failure row.
pub fn bare_turn(d: &Doc) -> bool {
    !d.answered()
        && d.attempt
            .as_deref()
            .is_some_and(|a| a.end.is_some() && a.failure.is_none())
}

/// Footer of a bare turn: None while it runs or when its end was not
/// observed.
pub fn bare_footer(d: &Doc) -> Option<String> {
    d.attempt
        .as_deref()
        .filter(|_| bare_turn(d))
        .and_then(turn_footer)
}

/// Wall-clock start of a tool step: the turn's start plus the step's
/// monotonic offset.
pub fn step_start(a: &Attempt, s: &Step) -> Option<String> {
    let offset = s.start.saturating_duration_since(a.start).as_secs();
    a.started
        .map(|t| time::clock(t.saturating_add_unsigned(offset)))
}

/// Clock line under a user bubble, right-aligned with the bubble's text.
pub fn bubble_clock<'a>(at: i64, c: Ink) -> El<'a> {
    container(small(time::clock(at), c.muted))
        .padding([0, BUBBLE_INSET])
        .align_bottom(CLOCK_H)
        .into()
}

/// "── 21 Aralık 2026 ──" above the first message of a day.
pub fn heading<'a>(label: String, c: Ink) -> El<'a> {
    row![line(c), small(label, c.muted), line(c)]
        .spacing(12)
        .align_y(Center)
        .height(HEADING_H)
        .width(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::chat::Message;

    fn doc(user: bool, at: Option<&str>) -> Doc {
        Doc::from_message(Message {
            user,
            text: "metin".into(),
            at: at.map(|s| time::parse(s).unwrap()),
            ..Default::default()
        })
    }
    /// The answer doc of a fresh live turn.
    fn live() -> Doc {
        let chat =
            huddlemux_core::chat::Chat::new(huddlemux_core::model::Provider::Codex, None).unwrap();
        let mut t = crate::app::Tab::new(1, chat, String::new());
        t.begin_attempt("Soru".into(), None);
        t.docs.pop().unwrap()
    }
    fn breaks(docs: &[Doc], now: i64) -> Vec<Option<String>> {
        day_breaks(docs, 0..docs.len(), |_| false, now)
    }

    #[test]
    fn day_break_groups_messages_by_local_day() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let now = time::parse("2026-12-21T12:00:00Z").unwrap();
        let docs = [
            doc(true, Some("2026-12-20T07:40:00Z")),
            doc(false, Some("2026-12-20T07:41:00Z")),
            doc(false, Some("2026-12-20T20:59:59Z")),
            doc(true, Some("2026-12-20T21:00:00Z")),
            doc(false, Some("2026-12-21T06:00:00Z")),
        ];
        let twentieth = Some("20 Aralık 2026".to_owned());
        let today = Some("21 Aralık 2026".to_owned());
        assert_eq!(
            breaks(&docs, now),
            [twentieth.clone(), None, None, today.clone(), None]
        );
        // A conversation from today alone gets no heading.
        assert_eq!(breaks(&docs[3..], now), [None, None]);
        // API journal: the question has no time and borrows its answer's.
        let api = [
            doc(true, None),
            doc(false, Some("2026-12-20T07:41:00Z")),
            doc(true, None),
            doc(false, Some("2026-12-21T07:41:00Z")),
        ];
        assert_eq!(breaks(&api, now), [twentieth, None, today, None]);
        // ACP history carries no times: no headings.
        let acp = [doc(true, None), doc(false, None), doc(true, None)];
        assert_eq!(breaks(&acp, now), [None, None, None]);
    }

    #[test]
    fn day_break_looks_past_any_number_of_undated_messages() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let now = time::parse("2026-12-21T12:00:00Z").unwrap();
        // Yesterday, then five watched terminal turns without times, then
        // two messages sent today.
        let mut docs = vec![
            doc(true, Some("2026-12-20T07:40:00Z")),
            doc(false, Some("2026-12-20T07:41:00Z")),
        ];
        docs.extend((0..10).map(|i| doc(i % 2 == 0, None)));
        docs.push(doc(true, Some("2026-12-21T07:40:00Z")));
        docs.push(doc(false, Some("2026-12-21T07:41:00Z")));
        let all = breaks(&docs, now);
        assert_eq!(all[0], Some("20 Aralık 2026".to_owned()));
        assert_eq!(all[12], Some("21 Aralık 2026".to_owned()));
        assert_eq!(all.iter().flatten().count(), 2, "{all:?}");
        // Any visible window gives the same headings as the whole list.
        for start in 0..docs.len() {
            for end in start..=docs.len() + 1 {
                let window = day_breaks(&docs, start..end, |_| false, now);
                assert_eq!(window, all[start..end.min(docs.len())], "{start}..{end}");
            }
        }
        // The same day further down after the gap gets no second heading.
        docs.truncate(12);
        docs.push(doc(true, Some("2026-12-20T15:00:00Z")));
        assert_eq!(breaks(&docs, now)[12], None);
    }

    #[test]
    fn footer_and_bubble_times() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let at = time::parse("2026-12-21T07:40:00Z").unwrap();
        assert_eq!(
            footer(&doc(false, Some("2026-12-21T07:40:00Z"))),
            Some("10:40".into())
        );
        assert_eq!(footer(&doc(false, None)), None);
        let mut d = live();
        let a = d.attempt.as_mut().unwrap();
        let now = std::time::Instant::now();
        a.start = now - std::time::Duration::from_secs(114);
        a.end = Some(now);
        a.ended = Some(at);
        a.started = Some(at - 114);
        assert_eq!(footer(&d), Some("1dk 54sn sürdü · 10:40".into()));
        // A watched turn first seen in the middle: only the end clock.
        let a = d.attempt.as_mut().unwrap();
        a.started = None;
        assert_eq!(footer(&d), Some("10:40".into()));
        // Still running: nothing.
        d.attempt.as_mut().unwrap().ended = None;
        assert_eq!(footer(&d), None);
        // A dated user bubble's estimate includes its clock line.
        assert_eq!(
            doc(true, Some("2026-12-21T07:40:00Z")).height,
            doc(true, None).height + CLOCK_H
        );
        assert_eq!(
            doc(false, Some("2026-12-21T07:40:00Z")).height,
            doc(false, None).height
        );
    }

    #[test]
    fn only_a_finished_turn_without_text_or_failure_gets_a_bare_footer() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let at = time::parse("2026-12-21T07:42:12Z").unwrap();
        let finished = |text: &str, cancelled: bool| {
            let mut d = live();
            d.append(text);
            let a = d.attempt.as_mut().unwrap();
            a.start = std::time::Instant::now() - std::time::Duration::from_secs(12);
            a.finish(false, !text.is_empty(), cancelled);
            a.ended = Some(at);
            d
        };
        // Tools only: the footer goes under the progress row.
        let tools = finished("", false);
        assert_eq!(bare_footer(&tools), Some("12sn sürdü · 10:42".into()));
        // Stopped: the failure row already shows it.
        assert_eq!(bare_footer(&finished("", true)), None);
        // A text answer shows it in its action band.
        assert_eq!(bare_footer(&finished("Yanıt", false)), None);
        assert!(footer(&finished("Yanıt", false)).is_some());
        // Still running.
        assert_eq!(bare_footer(&live()), None);
        // Only a finished, failure-free, text-less turn has the band; an end
        // that was not observed leaves it without a clock.
        let bare = |d: &Doc| (bare_turn(d), bare_footer(d).is_some());
        assert_eq!(bare(&tools), (true, true));
        assert_eq!(bare(&finished("", true)), (false, false));
        assert_eq!(bare(&finished("Yanıt", false)), (false, false));
        assert_eq!(bare(&live()), (false, false));
        let mut unseen = finished("", false);
        unseen.attempt.as_mut().unwrap().ended = None;
        assert_eq!(bare(&unseen), (true, false));
    }

    #[test]
    fn step_clock_follows_the_turn_start() {
        let _clock = time::pin(|_| time::ISTANBUL);
        let mut d = live();
        let a = d.attempt.as_mut().unwrap();
        let at = time::parse("2026-12-21T07:38:06Z").unwrap();
        a.step(&huddlemux_core::stream::Tool {
            id: "x".into(),
            status: "completed".into(),
            ..Default::default()
        });
        a.steps[0].start = a.start + std::time::Duration::from_secs(20);
        a.started = None;
        assert_eq!(step_start(a, &a.steps[0]), None);
        a.started = Some(at);
        assert_eq!(step_start(a, &a.steps[0]), Some("10:38".into()));
        a.steps[0].start = a.start + std::time::Duration::from_secs(120);
        assert_eq!(step_start(a, &a.steps[0]), Some("10:40".into()));
    }
}
