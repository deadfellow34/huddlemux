//! What is left of a Claude subscription. Claude Code answers this request itself: it
//! reaches no model, uses nothing up and leaves no session. The request is declared
//! experimental, so an answer of another shape becomes a sentence and never ends a chat.
use super::{Pipe, UNPROVEN, ahead, claude_ask, claude_start};
use crate::{
    accounts::Account,
    agents::public,
    allowance::{Card, Window, reset},
    json::{self, Value},
    model::Provider,
    time,
};
use std::time::Instant;

const ID: &str = "huddlemux-limits";
/// Detached, so that what is sent after it does not wait. Without the behaviours, because
/// Claude Code would first count the logs of a week for them.
pub(super) const ASK: &str = r#"{"type":"control_request","request_id":"huddlemux-limits","request":{"subtype":"get_usage","skip_behaviors":true,"detached":true}}"#;
/// What Claude Code calls itself when it can answer beside a turn.
pub(super) const BESIDE: &str = "get_usage_detached_v1";
/// The first versions that know the request count those logs all the same.
const WAIT: u64 = 12;
/// Where these cards say they come from.
pub(crate) const SOURCE: &str = "Claude Code";

const LOST: &str = "Claude Code’dan kota alınamadı. Girişini ve sürümünü kontrol et.";
const OLD: &str = "Bu Claude Code sürümü kotasını bildirmiyor. Terminalde claude update yaz.";
const NONE: &str = "Bu girişin abonelik kotası yok.";
const LATER: &str = "Claude Code kotayı şu an alamadı. Biraz sonra yeniden dene.";

pub(super) fn answers(v: &Value<'_>) -> bool {
    ahead::answers(v, ID)
}
/// The quotas in the answer to `ASK`, or why there are none.
pub(super) fn read(v: &Value<'_>, account: Option<u64>) -> Result<Vec<Card>, String> {
    let reply = &v["response"];
    if reply["subtype"].text() != "success" {
        return Err(OLD.into());
    }
    let told = &reply["response"];
    if !told["rate_limits"].exists() {
        if told["rate_limits_available"].yes() {
            return Err(LATER.into());
        }
        // This is an answer: what the account before had left is not true any more.
        let mut card = Card::cleared((Provider::Claude, Account::USUAL), time::now());
        (card.account, card.note) = (account, NONE.into());
        return Ok(vec![card]);
    }
    let mut card = card(told, time::now());
    card.account = account;
    Ok(if card.windows.is_empty() {
        vec![]
    } else {
        vec![card]
    })
}
fn card(told: &Value<'_>, at: i64) -> Card {
    let limits = &told["rate_limits"];
    let mut card = Card::new(Provider::Claude, SOURCE, at);
    card.complete = true;
    card.plan = public(told["subscription_type"].text());
    let mut add = |minutes: u64, model: &str, w: &Value<'_>| {
        let scope = public(model);
        let mut known = card.windows.iter();
        if known.any(|old| old.minutes == minutes && old.scope == scope) {
            return;
        }
        let used = w["utilization"].number();
        let row = used.and_then(|used| Window::used(minutes, used, reset(&w["resets_at"])));
        if let Some(mut row) = row {
            if !scope.is_empty() {
                row.period = format!("{} · {scope}", row.period)
            }
            row.scope = scope;
            card.windows.push(row)
        }
    };
    add(300, "", &limits["five_hour"]);
    add(10080, "", &limits["seven_day"]);
    add(10080, "Opus", &limits["seven_day_opus"]);
    add(10080, "Sonnet", &limits["seven_day_sonnet"]);
    // One without a name would look like the one for all models.
    let named = limits["model_scoped"].items().iter();
    for w in named
        .filter(|w| !w["display_name"].text().is_empty())
        .take(8)
    {
        add(10080, w["display_name"].text(), w)
    }
    card
}
/// Asks a Claude Code that was started for this alone.
pub(super) fn ask(pipe: &mut Pipe) -> Result<Vec<Card>, String> {
    let lost = |why: String| if why == UNPROVEN { why } else { LOST.into() };
    claude_start(pipe, None, false, None).map_err(lost)?;
    pipe.send(ASK).map_err(lost)?;
    let start = Instant::now();
    loop {
        let left = WAIT.saturating_sub(start.elapsed().as_secs());
        if left == 0 {
            return Err(LOST.into());
        }
        let line = pipe.read(None, left).map_err(lost)?;
        let Some(v) = json::parse(&line) else {
            continue;
        };
        if answers(&v) {
            return read(&v, pipe.account);
        }
        if v["type"].text() == "control_request" {
            claude_ask::control(pipe, &v, None).map_err(lost)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(body: &str) -> Result<Vec<Card>, String> {
        let line = format!(
            r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"huddlemux-limits","response":{body}}}}}"#
        );
        let v = json::parse(line.as_bytes()).unwrap();
        assert!(answers(&v));
        read(&v, Some(7))
    }

    #[test]
    fn every_window_is_read_once_with_its_model_and_its_end() {
        let cards = reply(
            r#"{"subscription_type":"max","rate_limits_available":true,"rate_limits":{
            "five_hour":{"utilization":18,"resets_at":"2026-01-01T15:00:00+00:00"},
            "seven_day":{"utilization":42.5,"resets_at":"2026-01-04T08:00:00+00:00"},
            "seven_day_opus":null,"seven_day_sonnet":{"utilization":3},
            "model_scoped":[{"display_name":"Sonnet","utilization":9},{"utilization":80},
                {"display_name":"Fable","utilization":7},{"display_name":"Opus","utilization":700}]}}"#,
        )
        .unwrap();
        let [card] = &cards[..] else {
            panic!("{cards:?}")
        };
        assert_eq!((&*card.plan, card.account), ("max", Some(7)));
        assert!(card.complete);
        let rows: Vec<_> = card.windows.iter().collect();
        let rows: Vec<_> = rows
            .iter()
            .map(|w| (&*w.period, &*w.scope, w.remaining, w.reset))
            .collect();
        assert_eq!(
            rows,
            [
                ("5 saatlik", "", Some(82.), Some(1767279600)),
                ("Haftalık", "", Some(57.5), Some(1767513600)),
                ("Haftalık · Sonnet", "Sonnet", Some(97.), None),
                ("Haftalık · Fable", "Fable", Some(93.), None),
            ]
        );
    }
    #[test]
    fn an_answer_without_numbers_says_why() {
        let none = r#"{"rate_limits_available":false,"rate_limits":null}"#;
        let later = r#"{"rate_limits_available":true,"rate_limits":null}"#;
        let empty = reply(none).unwrap();
        assert_eq!((empty.len(), &*empty[0].note), (1, NONE));
        assert!(empty[0].complete && empty[0].windows.is_empty());
        // The numbers of the account before are gone, and the page says why.
        let some = r#"{"rate_limits":{"five_hour":{"utilization":18}}}"#;
        let mut known = reply(some).unwrap();
        assert_eq!(known[0].windows.len(), 1);
        crate::allowance::take(&mut known, Provider::Claude, Ok(empty));
        assert_eq!((known.len(), known[0].windows.len()), (1, 0));
        assert_eq!(known[0].note, NONE);
        assert_eq!(reply(later).unwrap_err(), LATER);
        // No session is open and no week was begun.
        let quiet = r#"{"rate_limits_available":true,"rate_limits":{"five_hour":null}}"#;
        assert!(reply(quiet).unwrap().is_empty());
        let old = r#"{"type":"control_response","response":{"subtype":"error","request_id":"huddlemux-limits","error":"Unsupported control request subtype: get_usage"}}"#;
        let old = json::parse(old.as_bytes()).unwrap();
        assert_eq!(read(&old, None).unwrap_err(), OLD);
    }
}
