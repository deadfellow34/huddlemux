//! Old chats of Claude Code, here and on every computer that is connected: how long they
//! stay, how much room they take, and an archive before they go. Both kinds of computers
//! are asked the same questions, `huddlemux_core::storage` answers them.
use crate::{
    app::{App, Msg, SettingsTab, blocking},
    extra,
    remote::Channel,
    toast::Toast,
};
use huddlemux_core::{
    accounts::{Account, Entry},
    connection::Connection,
    json,
    model::Provider,
    storage::{self, Ask, Change, GB, Plan, State, settings},
};
use iced::Task;
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
mod page;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// The name under which this computer stands among the others.
const HERE: &str = "";
/// So often a computer is reminded to clear up. It knows itself whether a day is over.
const REMIND: Duration = Duration::from_secs(6 * 3600);
/// An answer that did not come in this time does not come any more.
const LOST: Duration = Duration::from_secs(120);
/// Tests and pictures know only what they are told.
const REAL: bool = !cfg!(any(test, feature = "visual-test"));
const BEHIND: &str = "eski sohbetler için ayar bilmiyor";

/// What is known of one computer, and what is typed for it.
#[derive(Default)]
pub struct Known {
    state: Option<State>,
    failure: String,
    asked: Option<Instant>,
    reminded: Option<Instant>,
    /// The chats that are open or pinned, as it was told last.
    keeps: Vec<String>,
    days: Option<String>,
    limit: Option<String>,
}
impl Known {
    fn waits(&self) -> bool {
        self.asked.is_some_and(|at| at.elapsed() < LOST)
    }
}
/// A choice that costs chats and waits for a yes.
pub struct Sure {
    place: String,
    name: String,
    change: Change,
    plan: Plan,
    archive: bool,
}
#[derive(Default)]
pub struct Own(HashMap<String, Known>);

#[derive(Clone, Debug)]
pub enum Act {
    /// Asks how things stand, for the page and while something is done.
    Look,
    /// The page, from the hint.
    Open,
    Told(String, Result<State, String>),
    Pick(String, Change),
    Planned(String, Change, Result<Plan, String>),
    /// Yes to the open question, maybe with the archive.
    Sure(bool),
    /// Another number than those in the list. None takes the field away.
    Days(String, Option<String>),
    Limit(String, Option<String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Storage(act).into()
    }
}
/// A connected computer.
struct Place {
    id: String,
    /// Each account has a folder and choices of its own.
    account: Account,
    name: String,
    /// None where it is this computer.
    road: Option<Arc<crate::ssh::Pipe>>,
    /// Its Huddlemux is too old for this, with what to do.
    behind: Option<String>,
    /// The connection may change something there.
    write: bool,
}
/// Between a computer and one of its accounts in the name of a place. None of both has it.
const OF: char = '|';
impl Place {
    /// The same computer with another account.
    fn of(&self, e: &Entry) -> Self {
        Self {
            id: format!("{}{OF}{}", self.id, e.id),
            account: e.id,
            name: format!("{}, “{}” hesabı", self.name, e.name),
            road: self.road.clone(),
            behind: self.behind.clone(),
            write: self.write,
        }
    }
}
/// The computer of a place.
fn computer(place: &str) -> &str {
    place.split(OF).next().unwrap_or(place)
}
fn days(days: Option<u32>) -> Change {
    Change {
        days: Some(days),
        ..Change::default()
    }
}
fn limit(limit: u64) -> Change {
    Change {
        limit: Some(limit),
        ..Change::default()
    }
}
/// A question that this computer answers itself.
fn here(ask: &str) -> Result<String, String> {
    let ask = format!("{{{ask}}}");
    storage::answer(&json::parse(ask.as_bytes()).ok_or("İstek okunamadı.")?)
}

impl App {
    /// This computer, and every other one that is connected, once.
    fn storage_places(&self) -> Vec<Place> {
        let mut all = vec![Place {
            id: HERE.into(),
            account: Account::USUAL,
            name: "Bu bilgisayar".into(),
            road: None,
            behind: None,
            write: true,
        }];
        let links = self.ssh.links.values().filter(|l| !l.pipe.closed());
        for link in links {
            let (id, able) = (link.computer(), link.knows(storage::FEATURE));
            let place = Place {
                account: Account::USUAL,
                name: match link.profile.name.trim() {
                    "" => link.profile.host.clone(),
                    name => name.to_owned(),
                },
                road: Some(link.road()),
                behind: (!able).then(|| link.behind(BEHIND)),
                write: link.write,
                id,
            };
            match all.iter_mut().find(|known| known.id == place.id) {
                // One connection can be older than the program over there, or only look.
                Some(known) if (able, place.write) > (known.behind.is_none(), known.write) => {
                    *known = place
                }
                Some(_) => {}
                None => all.push(place),
            }
        }
        all[1..].sort_by(|a, b| a.name.cmp(&b.name));
        let with = |place: Place| {
            let known = self.accounts_at(&place.id).open();
            let further = known.filter(|e| e.provider == Provider::Claude);
            let further: Vec<_> = further.map(|e| place.of(e)).collect();
            std::iter::once(place).chain(further)
        };
        all.into_iter().flat_map(with).collect()
    }
    /// The chats of a computer that stay whatever happens: open in this window or pinned.
    fn storage_keeps(&self, place: &str) -> Vec<String> {
        let place = computer(place);
        let start = match place {
            HERE => crate::notes::key_of(Connection::Claude, ""),
            id => format!("{id}/{}", crate::notes::key_of(Connection::Claude, "")),
        };
        let pins = self.prefs.pinned.iter().filter_map(|key| {
            let id = key.strip_prefix(&start)?;
            Some(id.to_owned())
        });
        let open = self.tabs.iter().filter(|t| {
            let far = t.ssh.as_ref();
            let far = far.map_or(HERE, |s| crate::ssh::list::computer_of(&s.space));
            far == place && t.chat.connection == Connection::Claude
        });
        let open = open.filter_map(|t| t.listed_id().map(str::to_owned));
        let uuid = |id: &String| id.len() == 36;
        let mut all: Vec<_> = pins.chain(open).filter(uuid).collect();
        all.sort();
        all.dedup();
        all
    }
    fn storage_ask<T: Send + 'static>(
        &mut self,
        place: &str,
        ask: &Ask,
        read: fn(&json::Value<'_>) -> Option<T>,
        then: impl Fn(Result<T, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let there = self.storage_places().into_iter().find(|p| p.id == place);
        let Some(there) = there.filter(|p| p.behind.is_none()) else {
            return Task::none();
        };
        if there.road.is_none() && !REAL {
            return Task::none();
        }
        let ask = ask.encode_of(there.account, &self.storage_keeps(place));
        let known = self.extra.storage.0.entry(place.to_owned()).or_default();
        known.asked = Some(Instant::now());
        blocking(
            move || {
                let told = match there.road {
                    None => here(&ask)?,
                    Some(road) => {
                        let ask = serde_json::from_str(&format!("{{{ask}}}"));
                        road.exchange(ask.map_err(|e| e.to_string())?)?
                            .1
                            .to_string()
                    }
                };
                let told = json::parse(told.as_bytes()).and_then(|v| read(&v));
                told.ok_or_else(|| "Bilgisayarın yanıtı okunamadı.".to_owned())
            },
            then,
        )
    }
    fn storage_state(&mut self, place: &str, ask: &Ask) -> Task<Msg> {
        let own = place.to_owned();
        let then = move |told| Act::Told(own.clone(), told).into();
        self.storage_ask(place, ask, State::parse, then)
    }
    /// Every minute: a computer that was not asked for some hours clears up if a day is over.
    pub(crate) fn storage_remind(&mut self) -> Task<Msg> {
        // Somebody may set a limit there in a terminal, so it knows what stays here.
        let keeps = |place: &str| self.storage_keeps(place).into_iter();
        let due = |place: &str| {
            let known = self.extra.storage.0.get(place);
            let late = |known: &Known| {
                let at = known.reminded;
                at.is_none_or(|at| at.elapsed() >= REMIND)
                    || !keeps(place).all(|id| known.keeps.contains(&id))
            };
            known.is_none_or(late)
        };
        // A connection that is at work is asked the next time.
        let free = |p: &Place| {
            let own = p.road.as_ref();
            p.behind.is_none() && own.is_none_or(|road| Arc::strong_count(road) <= 2)
        };
        let places = self.storage_places().into_iter().filter(free);
        let places: Vec<_> = places.filter(|p| due(&p.id)).collect();
        let asks = places.iter().map(|place| {
            // The computer clears up for all of its accounts at once.
            let ask = match place.account.usual() {
                true => Ask::Sweep,
                false => Ask::State,
            };
            let place = &place.id;
            let keeps = self.storage_keeps(place);
            let known = self.extra.storage.0.entry(place.clone()).or_default();
            (known.reminded, known.keeps) = (Some(Instant::now()), keeps);
            self.storage_state(place, &ask)
        });
        Task::batch(asks.collect::<Vec<_>>())
    }
    /// How often the page asks again while something moves there.
    pub(crate) fn storage_pulse(&self) -> Option<Duration> {
        let moves = |known: &Known| {
            let state = known.state.as_ref();
            state.is_some_and(|s| s.busy.is_some() || s.folder.is_none())
        };
        let shown = self.page == crate::app::Page::Settings
            && self.preferences == SettingsTab::Storage
            && !self.settings_index;
        let shown = shown || self.welcome_shows("chats");
        (shown && self.extra.storage.0.values().any(moves)).then_some(Duration::from_secs(2))
    }
    pub(crate) fn storage_look(&mut self) -> Task<Msg> {
        let idle = |p: &Place| !self.extra.storage.0.get(&p.id).is_some_and(Known::waits);
        let places: Vec<_> = self.storage_places().into_iter().filter(idle).collect();
        let asks = places
            .iter()
            .map(|p| self.storage_state(&p.id, &Ask::State));
        Task::batch(asks.collect::<Vec<_>>())
    }
    /// Tells once for each computer that Claude Code deletes chats there.
    fn storage_hint(&mut self, place: &str) -> Task<Msg> {
        let known = self.extra.storage.0.get(place);
        let Some(state) = known.and_then(|known| known.state.as_ref()) else {
            return Task::none();
        };
        let chosen = state.source != settings::Source::Usual || state.archive || state.limit > 0;
        let shown = self.page == crate::app::Page::Settings || self.welcome_open();
        let told = self.prefs.old_chats.iter().any(|known| known == place);
        let Some(days) = state
            .ends()
            .filter(|_| !chosen && !shown && !told && state.soon > 0)
        else {
            return Task::none();
        };
        let words = format!(
            "Claude {days} gün dokunulmayan sohbetleri siliyor. {} sohbet bu hafta silinecek.",
            state.soon
        );
        let there = self.storage_places().into_iter().find(|p| p.id == place);
        let words = match there.filter(|p| p.road.is_some() || !p.account.usual()) {
            Some(there) => format!("{}: {words}", there.name),
            None => words,
        };
        self.prefs.old_chats.push(place.to_owned());
        let hint = Toast::note(words).action("Ayarla", Act::Open.into());
        Task::batch([self.save(), self.toast(hint)])
    }
    fn storage_set(&mut self, place: &str, change: Change, sure: bool) -> Task<Msg> {
        self.storage_state(place, &Ask::Set { change, sure })
    }
    pub(crate) fn storage_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Look => return self.storage_look(),
            Act::Open => return self.update(Msg::Preferences(SettingsTab::Storage)),
            Act::Told(place, told) => {
                let known = self.extra.storage.0.entry(place.clone()).or_default();
                known.asked = None;
                match told {
                    Ok(state) => {
                        known.failure.clear();
                        known.state = Some(state);
                        return self.storage_hint(&place);
                    }
                    Err(why) => known.failure = why,
                }
            }
            Act::Pick(place, change) => {
                self.extra.welcome.touched |= self.welcome_open();
                let known = self.extra.storage.0.entry(place.clone()).or_default();
                (known.days, known.limit) = (None, None);
                known.failure.clear();
                let less = change.days.is_some() || change.limit.is_some_and(|n| n > 0);
                // Without the archive the next ones go for good.
                if !less && change.archive != Some(false) {
                    return self.storage_set(&place, change, false);
                }
                let own = place.clone();
                let then = move |told| Act::Planned(own.clone(), change, told).into();
                return self.storage_ask(&place, &Ask::Plan(change), Plan::parse, then);
            }
            Act::Planned(place, change, plan) => {
                let known = self.extra.storage.0.entry(place.clone()).or_default();
                known.asked = None;
                match plan {
                    Err(why) => known.failure = why,
                    Ok(plan) if plan.chats == 0 => return self.storage_set(&place, change, false),
                    Ok(plan) => {
                        let kept = known.state.as_ref().is_some_and(|s| s.archive);
                        let archive = change.archive.unwrap_or(kept);
                        let there = self.storage_places().into_iter().find(|p| p.id == place);
                        let sure = Sure {
                            name: there.map(|p| p.name).unwrap_or_default(),
                            place,
                            change,
                            plan,
                            archive,
                        };
                        self.extra.card = Some(extra::Card::Storage(sure))
                    }
                }
            }
            Act::Sure(archive) => {
                if let Some(extra::Card::Storage(sure)) = self.extra.card.take() {
                    let change = Change {
                        archive: (archive || sure.archive)
                            .then_some(true)
                            .or(sure.change.archive),
                        ..sure.change
                    };
                    return self.storage_state(
                        &sure.place,
                        &Ask::Confirmed {
                            change,
                            plan: sure.plan,
                        },
                    );
                }
            }
            Act::Days(place, text) => {
                let known = self.extra.storage.0.entry(place).or_default();
                known.days = text.map(|text| digits(&text))
            }
            Act::Limit(place, text) => {
                let known = self.extra.storage.0.entry(place).or_default();
                known.limit = text.map(|text| digits(&text))
            }
        }
        Task::none()
    }
}
/// What is typed for a number.
fn digits(text: &str) -> String {
    let digits = text.chars().filter(char::is_ascii_digit);
    digits.take(5).collect()
}
/// The days that are typed, if Claude Code takes them.
fn typed_days(text: &str) -> Option<Change> {
    let n = text.parse().ok();
    let n = n.filter(|n| (1..=settings::MOST).contains(n))?;
    Some(days(Some(n)))
}
fn typed_limit(text: &str) -> Option<Change> {
    let n = text.parse::<u64>().ok().filter(|n| *n > 0)?;
    n.checked_mul(GB).map(limit)
}
