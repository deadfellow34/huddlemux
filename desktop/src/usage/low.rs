//! What a chat hears about a quota that ends: a word while there is still something
//! left, and who could go on once it is used up.
use super::card::LOW;
use crate::{
    app::{App, Msg, Page},
    probes::programs,
    toast::Toast,
    view::of_name,
};
use huddlemux_core::{
    allowance::{combined, pct},
    connection::Connection,
    indicators::{Indicator, rights_for},
    time,
};
use iced::Task;
use std::collections::VecDeque;

/// Two readings may tell the end of one period a little differently.
const SAME: i64 = 3600;
/// So many periods are remembered.
const MOST: usize = 96;
/// From here on, in percent, nothing more is to be had.
const EMPTY: f64 = 99.;

struct Period {
    conn: Connection,
    /// The computer of the account, for a chat that runs elsewhere.
    place: Option<String>,
    name: String,
    reset: Option<i64>,
}
impl Period {
    fn is(&self, other: &Self) -> bool {
        let same = match (self.reset, other.reset) {
            (Some(a), Some(b)) => (a - b).abs() < SAME,
            _ => true,
        };
        same && self.conn == other.conn && self.place == other.place && self.name == other.name
    }
}
/// What was already said.
#[derive(Default)]
pub struct Told(VecDeque<Period>);
impl Told {
    /// Whether this one is new. From now on it is not.
    fn add(&mut self, period: Period) -> bool {
        if self.0.iter().any(|old| old.is(&period)) {
            return false;
        }
        if self.0.len() == MOST {
            self.0.pop_front();
        }
        self.0.push_back(period);
        true
    }
}

/// "Claude’un haftalık kotasında %8 kaldı. 3sa sonra yenilenir."
fn words(conn: Connection, quota: &Indicator, now: i64) -> Option<String> {
    let left = 100. - quota.used?;
    // Only the words of Ortak begin with a small letter inside of a sentence.
    let name = match quota.name.as_str() {
        "Haftalık" => "haftalık",
        "Oturum" => "oturum",
        name => name,
    };
    let state = match 100. - left >= EMPTY {
        true => "kotası doldu.".to_owned(),
        false => format!("kotasında %{} kaldı.", pct(left)),
    };
    let again = quota
        .reset
        .map(|at| format!(" {}.", super::card::again(at, now)));
    let again = again.unwrap_or_default();
    Some(format!("{} {name} {state}{again}", of_name(conn)))
}

impl App {
    /// Says once that the chat in front will soon have to pause. It waits until the user is
    /// there and has read what stands over the page. Who only looks at a chat is not warned.
    pub(crate) fn tell_low(&mut self) -> Task<Msg> {
        let t = self.current();
        let conn = t.chat.connection;
        let goes_on = t.busy || t.turn > 0;
        if !self.prefs.warn_low || !self.focused || self.toast.is_some() || conn.api() || !goes_on {
            return Task::none();
        }
        let place = self.current().ssh.as_ref().map(|far| far.space.clone());
        // The line below the box shows these two.
        let shown = self.rights().into_iter().filter(|r| r.used.is_some());
        let threshold = if self.prefs.quota_warn_at > 0 {
            f64::from(self.prefs.quota_warn_at)
        } else {
            100. - LOW
        };
        let low = |r: &Indicator| r.used.is_some_and(|used| used >= threshold);
        let new = shown.take(2).filter(low).find(|r| {
            self.low.add(Period {
                conn,
                place: place.clone(),
                name: r.name.clone(),
                reset: r.reset,
            })
        });
        let Some(words) = new.and_then(|r| words(conn, &r, time::now())) else {
            return Task::none();
        };
        // Its page shows it in red.
        if self.page == Page::Usage {
            return Task::none();
        }
        let toast = Toast::low(words);
        self.toast(toast.action("Kullanımı aç", Msg::Page(Page::Usage)))
    }
    /// Another assistant that is installed and has something left, as far as Ortak knows.
    pub(crate) fn stand_in(&self) -> Option<Connection> {
        let t = self.current();
        if t.ssh.is_some() || t.chat.native.is_some() {
            return None;
        }
        let usage = match self.usage.owner == self.usage_owner() {
            true => self.usage.report.cards.as_slice(),
            false => &[],
        };
        let now = time::now();
        programs().find(|&conn| {
            let known = [&self.library.cards[..], &self.asked.cards, usage];
            let cards = combined(conn.provider(), None, &known);
            let empty = |r: &Indicator| r.used.is_some_and(|used| used >= EMPTY);
            conn != t.chat.connection
                && self.diagnostics.installed(conn)
                && !rights_for(conn, &cards, "", now).iter().any(empty)
        })
    }
}

#[cfg(test)]
mod tests;
