//! What a chat hears about a quota that ends: a word while there is still something
//! left, and who could go on once it is used up.
use super::card::LOW;
use crate::{
    app::{App, Msg, Page},
    probes::programs,
    toast::Toast,
    view::{in_name, of_name},
};
use huddlemux_core::{
    allowance::{Card, combined_of, pct},
    connection::{Connection, Profile},
    failure::Kind,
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

/// The name of a quota inside of a sentence. Only the words of Ortak begin with a small
/// letter there.
fn lower(name: &str) -> String {
    match name.split_once(" · ") {
        Some((first, rest)) => format!("{} · {rest}", lower(first)),
        None => match name {
            "Haftalık" => "haftalık".into(),
            "Oturum" => "oturum".into(),
            name => name.into(),
        },
    }
}
/// "Claude’un haftalık kotasında %8 kaldı. 3sa sonra yenilenir."
fn words(whose: String, quota: &Indicator, now: i64) -> Option<String> {
    let left = 100. - quota.used?;
    let name = lower(&quota.name);
    let state = match 100. - left >= EMPTY {
        true => "kotası doldu.".to_owned(),
        false => format!("kotasında %{} kaldı.", pct(left)),
    };
    let again = quota
        .reset
        .map(|at| format!(" {}.", super::card::again(at, now)));
    let again = again.unwrap_or_default();
    Some(format!("{} {name} {state}{again}", whose))
}

/// The quota page shows every group, but warnings and handoffs should only
/// use limits applicable to this model. A single unnamed-model AGY group
/// may be the only quota the CLI reports, even with no configured model.
fn applicable(cards: &mut Vec<Card>, model: &str) {
    let automatic = matches!(model, "" | "auto" | "otomatik" | "Asistan varsayılanı");
    let single = cards.len() == 1;
    cards.retain_mut(|card| {
        if automatic {
            card.windows.retain(|w| w.scope.is_empty());
        }
        if card.group.is_empty() && card.models.is_empty() {
            return true;
        }
        if automatic {
            return single
                && card.models.is_empty()
                && card.provider == Connection::LocalAcp(Profile::Antigravity).provider();
        }
        card.covers(model)
    });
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
        // Each account has periods of its own.
        let place = match t.chat.account.usual() {
            true => place,
            false => Some(format!("{}{}", place.unwrap_or_default(), t.chat.account)),
        };
        let whose = match self.account_name(t) {
            Some(whose) => format!("{} “{whose}” hesabının", crate::view::short_name(conn)),
            None => of_name(conn),
        };
        let model = t.model_id().unwrap_or_default();
        let mut cards = self.quota_cards_of(t);
        applicable(&mut cards, model);
        // An absolute counter of zero proves exhaustion even when the CLI
        // supplied no percentage. Positive counts can't be converted.
        for w in cards.iter_mut().flat_map(|c| &mut c.windows) {
            if w.units == Some(0) {
                w.remaining = Some(0.);
            }
        }
        let mut limits = rights_for(conn, &cards, model, time::now());
        let threshold = if self.prefs.quota_warn_at > 0 {
            f64::from(self.prefs.quota_warn_at)
        } else {
            100. - LOW
        };
        limits.retain(|r| r.used.is_some_and(|used| used >= threshold));
        limits.sort_by(|a, b| {
            b.used
                .partial_cmp(&a.used)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let new = limits.into_iter().find(|r| {
            self.low.add(Period {
                conn,
                place: place.clone(),
                name: r.name.clone(),
                reset: r.reset,
            })
        });
        let Some(words) = new.and_then(|r| words(whose, &r, time::now())) else {
            return Task::none();
        };
        // Its page shows it in red, and the card of the answer says it already.
        if self.page == Page::Usage || self.shows_quota_card() {
            return Task::none();
        }
        let toast = Toast::low(words);
        self.toast(toast.action("Kullanımı aç", Msg::Page(Page::Usage)))
    }
    /// Match exactly the model and computer that would receive the handoff.
    fn alternative_cards(&self, conn: Connection) -> Option<(Vec<Card>, String)> {
        let far = self.current().ssh.is_some();
        let mut account = Default::default();
        let model = if far {
            let link = self.ssh_link()?;
            let provider = link
                .providers
                .as_array()?
                .iter()
                .find(|row| row["bin"] == conn.provider().bin())?;
            provider["default"].as_str().unwrap_or_default().to_owned()
        } else {
            let target = self.fresh_chat(conn, self.current().chat.cwd.clone());
            account = target.account;
            self.library.catalog.current(&target).id
        };
        let owner = self.usage_owner();
        let mut sources: Vec<&[Card]> = Vec::new();
        if !far {
            sources.extend([self.library.cards.as_slice(), self.asked.cards.as_slice()]);
        }
        if self.usage.owner == owner {
            sources.push(self.usage.report.cards.as_slice());
        }
        for t in &self.tabs {
            if t.chat.connection == conn
                && t.chat.native.is_none()
                && t.ssh.as_ref().map_or(!far, |s| far && !s.lost)
                && self.owner_of(t) == owner
            {
                sources.push(&t.limits);
            }
        }
        let mut cards = combined_of((conn.provider(), account), None, &sources);
        applicable(&mut cards, &model);
        Some((cards, model))
    }

    pub(crate) fn alternative_quota(&self, conn: Connection, now: i64) -> Option<bool> {
        let (cards, model) = self.alternative_cards(conn)?;
        let mut known = false;
        for reading in rights_for(conn, &cards, &model, now) {
            if let Some(used) = reading.used {
                if used >= EMPTY {
                    return Some(false);
                }
                known = true;
            }
        }
        // Antigravity can give an absolute count without a percentage.
        for card in &cards {
            for w in &card.windows {
                if let Some(left) = w.units.filter(|_| !w.stale(card.at, now)) {
                    if left == 0 {
                        return Some(false);
                    }
                    known = true;
                }
            }
        }
        known.then_some(true)
    }

    /// What the assistant that could go on has left, "Codex’te haftalık %42, 5 saatlik %74
    /// kaldı". None when nobody has measured that.
    pub(crate) fn alternative_line(&self) -> Option<String> {
        let (conn, unknown) = self.stand_in_choice()?;
        if unknown {
            return None;
        }
        let now = time::now();
        let (cards, model) = self.alternative_cards(conn)?;
        let rights = rights_for(conn, &cards, &model, now).into_iter();
        let left = rights.filter_map(|r| Some((lower(&r.name), pct(100. - r.used?))));
        let mut parts: Vec<_> = left.map(|(name, left)| format!("{name} %{left}")).collect();
        if parts.is_empty() {
            // Antigravity can give an absolute count without a percentage.
            let windows = cards.iter().flat_map(|card| {
                let fresh = card.windows.iter().filter(|w| !w.stale(card.at, now));
                fresh.filter_map(|w| w.units)
            });
            parts.extend(windows.min().map(|n| format!("{n} istek")))
        }
        parts.truncate(2);
        (!parts.is_empty()).then(|| format!("{} {} kaldı", in_name(conn), parts.join(", ")))
    }
    /// The answer in view ended at the quota, and its card says all of this.
    fn shows_quota_card(&self) -> bool {
        let last = self.current().docs.last().and_then(|d| d.attempt.as_ref());
        let failure = last.and_then(|a| a.failure.as_ref());
        self.page == Page::Chat && failure.is_some_and(|f| f.kind == Kind::Quota)
    }

    pub(crate) fn stand_in(&self) -> Option<Connection> {
        self.stand_in_choice().map(|(conn, _)| conn)
    }

    fn alternative_installed(&self, conn: Connection, far: bool) -> bool {
        if far {
            self.ssh_installed(conn)
        } else {
            self.diagnostics.installed(conn)
        }
    }

    /// Prefer a measured allowance. The flag marks an unverified fallback.
    pub(crate) fn stand_in_choice(&self) -> Option<(Connection, bool)> {
        let t = self.current();
        let now = time::now();
        let others = programs().filter(|&c| c != t.chat.connection);
        if let Some(s) = &t.ssh {
            if s.lost || self.ssh_link()?.pipe.closed() {
                return None;
            }
        } else if t.chat.native.is_some() {
            return None;
        }
        let mut unknown = None;
        for conn in others.filter(|&c| self.alternative_installed(c, t.ssh.is_some())) {
            match self.alternative_quota(conn, now) {
                Some(true) => return Some((conn, false)),
                Some(false) => continue,
                None => {
                    unknown.get_or_insert((conn, true));
                }
            }
        }
        unknown
    }
}

#[cfg(test)]
mod tests;
