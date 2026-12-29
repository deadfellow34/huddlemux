//! The settings stay the same on the computers of the user. Two windows never see each other,
//! so they meet at a computer that both reach over SSH: that one keeps a small file
//! (`huddlemux_core::alike`), and each window looks at it now and then.
use crate::{
    app::{App, Msg, Page, SettingsTab, blocking},
    extra,
    others::News,
    platform::keeps,
    preferences::PersonaAct,
    remote::Channel,
    shelf,
    toast::Toast,
};
use huddlemux_core::{
    alike::FEATURE,
    persona::{self, Persona},
    system, time,
};
use iced::Task;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
mod list;
mod local;
mod page;
mod round;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
mod state;
#[cfg(test)]
mod tests;
use list::{CHAT, DESKTOP, PERSON, key};
use local::Why;
use round::{Done, Round, Side};
use state::{Items, Kept, State};

/// So long after a change it goes there, together with the ones that follow it.
const SOON: Duration = Duration::from_secs(3);

/// What this window knows of it.
#[derive(Default)]
pub struct Own {
    /// None until the file was read.
    state: Option<State>,
    kept: Option<Kept>,
    /// A look at the other side is on its way.
    runs: bool,
    /// Something was changed here since the last look.
    changed: bool,
    /// The connection that is there now was used already.
    met: bool,
    /// The settings that differ, until the user has said which side counts.
    asks: Option<Vec<String>>,
    failure: String,
    /// What does not go along, by its key.
    left: BTreeMap<String, Why>,
    /// The names of what came last.
    came: Vec<String>,
    #[cfg(test)]
    home: Option<PathBuf>,
}
impl Own {
    /// A setting was changed in this window.
    pub(crate) fn note(&mut self) {
        self.changed = true
    }
    fn on(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.on)
    }
}
/// Settings of the user, which do not belong into a log.
#[derive(Clone)]
pub struct Quiet<T>(T);
impl<T> fmt::Debug for Quiet<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("…")
    }
}
/// What the files of this computer say after something has come.
#[derive(Clone)]
pub struct Fresh {
    came: Items,
    news: News,
    person: Persona,
    shelf: Result<shelf::file::Kept, String>,
    /// How far the shelf of this window was then.
    turn: u64,
}
type Looked = Result<(State, Option<Kept>), String>;
type Went = Result<Option<(Done, Option<Fresh>)>, String>;

#[derive(Clone, Debug)]
pub enum Act {
    /// Reads what this computer remembers.
    Look,
    Looked(Quiet<Box<Looked>>),
    /// From time to time while there is something to do.
    Pulse,
    Turn(bool),
    Place(String),
    Side(bool),
    /// The user does not want to wait.
    Now,
    Went(Quiet<Box<Went>>),
    /// Brings back what stood here before.
    Back,
    Came(Quiet<Box<Result<Fresh, String>>>),
    Open,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Alike(act).into()
    }
}

/// How things stand with the computer in the middle.
enum Link {
    None,
    /// Its Huddlemux does not know this yet, with what to do.
    Old(String),
    Ready(Arc<crate::ssh::Pipe>),
}
impl App {
    fn alike_home(&self) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(home) = &self.extra.alike.home {
            return Some(home.clone());
        }
        keeps().then(|| system::own().ok())?
    }
    fn alike_place(&self) -> &str {
        let state = self.extra.alike.state.as_ref();
        state.map_or("", |state| &state.place)
    }
    fn alike_link(&self) -> Link {
        let place = self.alike_place();
        let there = |link: &&crate::ssh::Link| !link.pipe.closed() && link.computer() == place;
        let mut old = Link::None;
        for link in self.ssh.links.values().filter(there) {
            if link.knows(FEATURE) {
                return Link::Ready(link.road());
            }
            old = Link::Old(link.behind("ayarları eşitleyemiyor"))
        }
        old
    }
    /// How soon there is something to do.
    pub(crate) fn alike_pulse(&self) -> Option<Duration> {
        let own = &self.extra.alike;
        let due = match &own.state {
            None => self.alike_home().is_some(),
            Some(state) => {
                let news = own.changed || !own.met;
                state.on && news && !own.runs && matches!(self.alike_link(), Link::Ready(_))
            }
        };
        (self.ready && due).then_some(SOON)
    }
    /// A minute has passed. The other side may have something new.
    pub(crate) fn alike_minute(&mut self) -> Task<Msg> {
        if !self.extra.alike.on() {
            return self.alike_look();
        }
        match self.alike_link() {
            // A connection that is at work is asked the next time.
            Link::Ready(road) if Arc::strong_count(&road) > 2 => Task::none(),
            Link::Ready(road) => self.alike_go(road, None),
            _ => {
                self.extra.alike.met = false;
                self.alike_notice()
            }
        }
    }
    /// Without a connection: when something was changed is known later as well.
    fn alike_notice(&mut self) -> Task<Msg> {
        let Some(home) = self.alike_home().filter(|_| self.extra.alike.changed) else {
            return Task::none();
        };
        self.extra.alike.changed = false;
        let does = move || {
            written()?;
            let state = round::notice(&home, time::now())?;
            Ok((state, Kept::read(&home)))
        };
        blocking(does, |told| Act::Looked(Quiet(Box::new(told))).into())
    }
    pub(crate) fn alike_look(&self) -> Task<Msg> {
        let Some(home) = self.alike_home() else {
            return Task::none();
        };
        let does = move || Ok((State::read(&home)?, Kept::read(&home)));
        blocking(does, |told| Act::Looked(Quiet(Box::new(told))).into())
    }
    /// Changes what this computer remembers, and shows it at once.
    fn alike_set(&mut self, does: impl Fn(&mut State) + Send + 'static) -> Task<Msg> {
        let Some(home) = self.alike_home() else {
            return Task::none();
        };
        let own = &mut self.extra.alike;
        does(own.state.get_or_insert_default());
        (own.asks, own.met) = (None, false);
        own.failure.clear();
        own.left.clear();
        own.came.clear();
        let does = move || Ok((State::change(&home, does)?, Kept::read(&home)));
        blocking(does, |told| Act::Looked(Quiet(Box::new(told))).into())
    }
    /// Settings that somebody is changing in this window right now.
    fn alike_busy(&self) -> BTreeSet<String> {
        let mut busy = BTreeSet::new();
        let mut add = |kind: &str, name: &str| {
            busy.insert(key(kind, name));
        };
        if self.extra.typed.is_some() || self.extra.picker.is_some() {
            add(DESKTOP, "colors")
        }
        if self.rekey.is_some() {
            add(DESKTOP, "keys");
            add(DESKTOP, "summon")
        }
        if self.extra.persona.written() {
            for name in ["name", "work", "about", "rules"] {
                add(PERSON, name)
            }
        }
        if let Some(name) = self.naming.as_ref().and_then(|naming| {
            let tab = |id| self.tabs.iter().find(|t| Some(t.id) == id);
            let open = tab(naming.tab).and_then(|t| self.far_key(t));
            let name = naming.key.clone().or(open)?;
            let name = name.strip_prefix(self.alike_place())?.strip_prefix('/')?;
            Some(name.to_owned())
        }) {
            add(CHAT, &name)
        }
        if let Some(name) = self.saved.written() {
            busy.insert(list::prompt_key(name));
        }
        busy
    }
    /// Asks the computer in the middle, and gives it what is new here.
    fn alike_go(&mut self, road: Arc<crate::ssh::Pipe>, side: Option<Side>) -> Task<Msg> {
        let Some(home) = self.alike_home().filter(|_| !self.extra.alike.runs) else {
            return Task::none();
        };
        let (place, busy) = (self.alike_place().to_owned(), self.alike_busy());
        let files = self.alike_files(&home);
        let own = &mut self.extra.alike;
        (own.runs, own.met, own.changed) = (true, true, false);
        let does = move || {
            written()?;
            let ask = |v| road.exchange(v).map(|(_, v)| v);
            let round = Round {
                home: &home,
                place: &place,
                side,
                busy: &busy,
                now: time::now(),
                ask: &ask,
            };
            let Some(mut done) = round.run()? else {
                return Ok(None);
            };
            let came = std::mem::take(&mut done.came);
            let fresh = (!came.is_empty()).then(|| files(came)).transpose()?;
            Ok(Some((done, fresh)))
        };
        blocking(does, |told| Act::Went(Quiet(Box::new(told))).into())
    }
    /// Reads the files of this computer again, for this window.
    fn alike_files(
        &self,
        home: &std::path::Path,
    ) -> impl FnOnce(Items) -> Result<Fresh, String> + Send + 'static {
        let (home, asked) = (home.to_owned(), self.prefs.known());
        let (notes, turn) = (self.notes.turn(), self.saved.turn());
        move |came| {
            Ok(Fresh {
                came,
                news: News::read_in(&home, asked, notes),
                person: persona::load_in(&home),
                shelf: shelf::file::read_in(&home),
                turn,
            })
        }
    }
    fn alike_back(&mut self) -> Task<Msg> {
        let Some(home) = self.alike_home() else {
            return Task::none();
        };
        let place = self.alike_place().to_owned();
        let files = self.alike_files(&home);
        let does = move || {
            written()?;
            files(round::back(&home, &place, time::now())?)
        };
        blocking(does, |told| Act::Came(Quiet(Box::new(told))).into())
    }
    /// Shows what has come, as if another window of this computer had changed it.
    fn alike_show(&mut self, fresh: Fresh) -> (Vec<String>, Task<Msg>) {
        let Fresh {
            came,
            news,
            person,
            shelf,
            turn,
        } = fresh;
        if let Some(usual) = came.get(&key(DESKTOP, "usual")) {
            self.prefs.begin_with(&usual["usual"])
        }
        let mut names: Vec<_> = came
            .iter()
            .filter_map(|(key, value)| list::title(key, Some(value)))
            .collect();
        names.dedup();
        let tasks = [
            self.others_said(news),
            self.persona_act(PersonaAct::Looked(person)),
            self.shelf_act(shelf::Act::Read(turn, shelf)),
        ];
        (names, Task::batch(tasks))
    }
    fn alike_went(&mut self, went: Went) -> Task<Msg> {
        self.extra.alike.runs = false;
        let (done, fresh) = match went {
            Ok(Some(done)) => done,
            // Another window does it, or it was turned off meanwhile.
            Ok(None) => return self.alike_look(),
            Err(why) => {
                self.extra.alike.failure = why;
                return Task::none();
            }
        };
        let own = &mut self.extra.alike;
        let known = own.asks.is_some() || done.asks.is_none();
        own.failure.clear();
        (own.state, own.asks) = (Some(done.state), done.asks);
        own.left = done.here.left;
        let mut tasks = vec![self.alike_look()];
        if !known && !self.alike_shown() {
            let words = "Ayarların öbür bilgisayardakilerden farklı.";
            let asks = Toast::note(words).action("Seç", Act::Open.into());
            tasks.push(self.toast(asks))
        }
        if let Some(fresh) = fresh {
            let (names, shown) = self.alike_show(fresh);
            tasks.push(shown);
            let words = match names.as_slice() {
                [] => None,
                [one] => Some(format!("“{one}” öbür bilgisayardan geldi.")),
                all => Some(format!("Öbür bilgisayardan {} ayar geldi.", all.len())),
            };
            if let Some(words) = words {
                self.extra.alike.came = names;
                tasks.push(self.toast(Toast::note(words)))
            }
        }
        Task::batch(tasks)
    }
    fn alike_shown(&self) -> bool {
        let page = self.page == Page::Settings && self.preferences == SettingsTab::Sync;
        page && !self.settings_index
    }
    /// The computer that is offered first: the one that is connected.
    fn alike_first(&self) -> Option<String> {
        let link = self.ssh.links.values().find(|link| !link.pipe.closed());
        let link = link.map(|link| link.computer());
        let saved = |id: &String| self.ssh.profiles.iter().any(|p| p.id() == *id);
        let first = || self.ssh.profiles.first().map(|p| p.id());
        link.filter(saved).or_else(first)
    }
    fn alike_now(&mut self, side: Option<Side>) -> Task<Msg> {
        match self.alike_link() {
            Link::Ready(road) if self.extra.alike.on() => self.alike_go(road, side),
            _ => Task::none(),
        }
    }
    pub(crate) fn alike_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Look => return self.alike_look(),
            Act::Pulse if self.extra.alike.state.is_none() => return self.alike_look(),
            Act::Pulse | Act::Now => return self.alike_now(None),
            Act::Looked(Quiet(told)) => match *told {
                Ok((state, kept)) => {
                    let own = &mut self.extra.alike;
                    (own.state, own.kept) = (Some(state), kept);
                    if own.on() && !own.met {
                        return self.alike_now(None);
                    }
                }
                Err(why) => self.extra.alike.failure = why,
            },
            Act::Turn(on) => {
                let place = self.alike_place().to_owned();
                let saved = self.ssh.profiles.iter().any(|p| p.id() == place);
                let first = if saved {
                    Some(place)
                } else {
                    self.alike_first()
                };
                let Some(place) = first.or((!on).then(String::new)) else {
                    return Task::none();
                };
                return self.alike_set(move |state| *state = State::fresh(on, place.clone()));
            }
            Act::Place(place) => {
                if place == self.alike_place() {
                    return Task::none();
                }
                return self.alike_set(move |state| *state = State::fresh(state.on, place.clone()));
            }
            Act::Side(here) => {
                return self.alike_now(Some(if here { Side::Here } else { Side::There }));
            }
            Act::Went(Quiet(went)) => return self.alike_went(*went),
            Act::Back => return self.alike_back(),
            Act::Came(Quiet(told)) => match *told {
                Ok(fresh) if fresh.came.is_empty() => {
                    let words = "Ayarlar zaten öyle, değişen bir şey yok.";
                    return self.toast(Toast::note(words));
                }
                Ok(fresh) => {
                    let (_, shown) = self.alike_show(fresh);
                    // The other computer gets them as well.
                    self.extra.alike.changed = true;
                    let words = Toast::new("Önceki ayarlar geri geldi.");
                    return Task::batch([shown, self.alike_look(), self.toast(words)]);
                }
                Err(why) => return self.toast(Toast::error(why)),
            },
            Act::Open => return self.update(Msg::Preferences(SettingsTab::Sync)),
        }
        Task::none()
    }
}
/// What this window has changed stands in the files.
fn written() -> Result<(), String> {
    crate::platform::many::save()?;
    crate::notes::save()
}
