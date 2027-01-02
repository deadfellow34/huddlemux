//! Which chats have something for the user, in this window and in the others: those of this
//! computer and those of every computer that has a window. One list for the bell, the small
//! window, the mark over a chat and the inbox, in the words of the list of chats.
pub(crate) mod bell;
mod windows;

use crate::{
    app::{App, Msg, Tab},
    permit::Want,
    sidebar::{LAMP, Standing},
    stand::{Crew, Stand},
    theme::Ink,
    toast::Toast,
    view::provider_name,
};
use huddlemux_core::{model::Provider, time};
use iced::Task;

/// What an answer in a chat that is not open here says after so long is no news any more.
const NEWS: i64 = 7 * 24 * 3600;
/// What the key of an open chat begins with.
pub(crate) const TAB: &str = "tab:";

/// A chat that runs or has something for the user.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    /// Leads to the chat in the window that it is from.
    pub key: String,
    /// The same for a chat in every window that knows it. Empty while it has no name yet.
    pub chat: String,
    pub stand: Stand,
    pub want: Option<Want>,
    /// What the list says, unless that has a time in it.
    pub state: String,
    pub agents: usize,
    pub since: Option<i64>,
    pub title: String,
    pub project: String,
    /// The name of the other computer, empty for this one.
    pub place: String,
    pub provider: Provider,
}
impl Row {
    /// The same words and the same colour as in the list of chats. `here`: the row is from
    /// this window, which is drawn again with every second of an answer.
    pub(crate) fn standing(&self, here: bool, c: Ink) -> Standing {
        let tone = c.provider(self.provider);
        let passed = self.since.map_or(0, |at| (time::now() - at).max(0));
        let words = |usual: &str| match self.state.is_empty() {
            true => usual.to_owned(),
            false => self.state.clone(),
        };
        match (self.stand, self.want) {
            (Stand::Waits, Some(want)) => Standing::new(want.sign(), words(want.state()), c.gold),
            (Stand::Waits, None) => Standing::new("clock", words("Seni bekliyor"), c.gold),
            (Stand::Failed, _) => Standing::new("warn", words("Hata"), c.red),
            (Stand::Ready, _) => Standing::new("check", words("Yanıt hazır"), c.success),
            (Stand::Runs, _) if self.agents > 0 => {
                let crew = Crew {
                    agents: self.agents,
                    seconds: passed as u64,
                    apart: 0,
                };
                crew.standing(self.provider, c)
            }
            (Stand::Runs, _) if self.state.is_empty() && self.since.is_some() => {
                let took = match here && self.key.starts_with(TAB) {
                    true => format!("Çalışıyor {}", time::elapsed(passed as u64)),
                    false if passed < 60 => "Çalışıyor".into(),
                    false => format!("Çalışıyor {}", time::age(passed)),
                };
                Standing::new(LAMP, took, tone)
            }
            (Stand::Runs, _) => Standing::new(LAMP, words("Çalışıyor"), tone),
        }
    }
    pub(crate) fn calls(&self) -> bool {
        self.stand != Stand::Runs
    }
    /// The project, and the computer when it is another one.
    pub(crate) fn home(&self) -> String {
        match (self.project.is_empty(), self.place.is_empty()) {
            (_, true) => self.project.clone(),
            (true, _) => self.place.clone(),
            _ => format!("{} · {}", self.project, self.place),
        }
    }
    /// Two readings of a clock differ by a moment. That is no news for the others.
    fn same(&self, other: &Self) -> bool {
        let near = match (self.since, other.since) {
            (Some(a), Some(b)) => (a - b).abs() < 5,
            (a, b) => a == b,
        };
        let other = Self {
            since: self.since,
            ..other.clone()
        };
        near && *self == other
    }
}
/// A row of this window, with what opens its chat.
#[derive(Clone)]
pub(crate) struct Said {
    pub row: Row,
    pub open: Msg,
}

#[derive(Clone, Debug)]
pub enum Act {
    /// Shows the list under the bell, or closes it.
    Bell,
    /// Opens a chat of this window or of another one: the window, then the chat.
    Go(String, String),
    /// Another window wants this chat to be shown.
    Called(String),
    /// The word that was left for another window was heard, or not.
    Left(bool),
    Heard(windows::Told),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Msg::Waiting(act)
    }
}
#[derive(Default)]
pub(crate) struct State {
    /// Chats of this computer that are not open here and run or were not read, by their
    /// place in the library. The list of chats knows them.
    kept: Vec<usize>,
    windows: windows::Windows,
}

impl App {
    /// Another window says these.
    #[cfg(feature = "visual-test")]
    pub(crate) fn waiting_told(&mut self, rows: Vec<Row>) {
        self.waiting.windows.sample("window-2", rows)
    }
    /// The list was laid out again: these run or were not read yet.
    pub(crate) fn waiting_kept(&mut self, kept: Vec<usize>) {
        self.waiting.kept = kept
    }
    fn open_row(&self, t: &Tab) -> Option<Said> {
        let stand = t.how()?;
        let crew = t.crew_at_work();
        let now = time::now();
        let timed = t.busy || t.runs_there();
        let since = match (stand, timed) {
            (Stand::Runs, true) => {
                let there = || t.open_attempt().map_or(0, |a| a.seconds());
                let passed = t.start.map_or_else(there, |at| at.elapsed().as_secs());
                Some(now - passed as i64)
            }
            (Stand::Runs, false) if crew.agents > 0 => Some(now - crew.seconds as i64),
            _ => None,
        };
        // The words of the list, as long as they do not change by themselves.
        let state = match since {
            Some(_) => None,
            None => t.standing(self.ink()).map(|s| s.words),
        };
        let place = t.ssh.as_ref().and_then(|s| self.ssh.links.get(&s.space));
        let chat = match t.ssh {
            Some(_) => self.far_key(t),
            None => crate::notes::key(&t.chat),
        };
        Some(Said {
            row: Row {
                key: format!("{TAB}{}", t.id),
                chat: chat.unwrap_or_default(),
                stand,
                want: t.wants().or(t.proposed().map(|_| Want::Plan)),
                state: state.unwrap_or_default(),
                agents: if timed { 0 } else { crew.agents },
                since,
                title: match t.title.trim() {
                    "" => "Yeni sohbet".into(),
                    title => title.into(),
                },
                project: self.project_name(t),
                place: place.map_or_else(String::new, |l| l.profile.name.clone()),
                provider: t.chat.connection.provider(),
            },
            open: Msg::Focus(t.id),
        })
    }
    /// Chats of this computer that are not open here.
    fn closed_rows(&self) -> impl Iterator<Item = Said> + '_ {
        let fresh = time::now() - NEWS;
        let rows = self.waiting.kept.iter();
        rows.filter_map(move |&i| {
            let r = self.library.rows.get(i)?;
            let crew = self.live.crew(&r.key).unwrap_or_default();
            let runs = self.live.works(&r.key);
            let stand = if runs { Stand::Runs } else { Stand::Ready };
            let last = r.last.max(self.live.last(&r.key).unwrap_or(0));
            let row = Row {
                key: format!("kept:{}", r.key),
                chat: r.key.clone(),
                stand,
                want: None,
                state: if runs { "" } else { "Okunmadı" }.into(),
                agents: crew.agents,
                since: (crew.agents > 0).then(|| time::now() - crew.seconds as i64),
                title: r.title.clone(),
                project: self.project_of(&r.chat.cwd),
                place: String::new(),
                provider: r.chat.connection.provider(),
            };
            let open = Msg::Open(i);
            (runs || last >= fresh).then_some(Said { row, open })
        })
    }
    /// The chats of this window that run or have something for the user, those that need the
    /// user most first.
    pub(crate) fn in_window(&self) -> Vec<Said> {
        let mut all: Vec<_> = self.tabs.iter().filter_map(|t| self.open_row(t)).collect();
        all.extend(self.far_said());
        all.extend(self.closed_rows().filter(|said| !said.row.calls()));
        all.sort_by_key(|said| said.row.stand);
        all
    }
    /// The same for the bell: also what was not read in chats that are not open.
    fn in_bell(&self) -> Vec<Said> {
        let mut all = self.in_window();
        all.extend(self.closed_rows().filter(|said| said.row.calls()));
        all.sort_by_key(|said| said.row.stand);
        all
    }
    /// How many chats of this window have something for the user.
    pub(crate) fn calls(&self) -> usize {
        self.in_window()
            .iter()
            .filter(|said| said.row.calls())
            .count()
    }
    /// Every row, with the window that it is from. That is empty for this one.
    pub(crate) fn all_waiting(&self) -> Vec<(String, Row)> {
        let own = self
            .in_bell()
            .into_iter()
            .map(|said| (String::new(), said.row));
        let mut all: Vec<_> = own.collect();
        // Two windows can both know a chat. The one that has it open knows more.
        for (window, row) in self.waiting.windows.rows() {
            let same = |(_, other): &(String, Row)| !row.chat.is_empty() && row.chat == other.chat;
            let new = (window.to_owned(), row.clone());
            match all.iter().position(same) {
                None => all.push(new),
                Some(i) if row.key.starts_with(TAB) && !all[i].1.key.starts_with(TAB) => {
                    all[i] = new
                }
                Some(_) => {}
            }
        }
        all.sort_by_key(|(_, row)| row.stand);
        all
    }
    /// The first chat of another window that has something for the user.
    pub(crate) fn call_elsewhere(&self) -> Option<Msg> {
        let mut rows = self.waiting.windows.rows().filter(|(_, row)| row.calls());
        let first = rows.next()?;
        let (window, row) = rows.fold(first, |a, b| if b.1.stand < a.1.stand { b } else { a });
        Some(Act::Go(window.to_owned(), row.key.clone()).into())
    }
    pub(crate) fn waiting_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Bell => self.open_bell(),
            Act::Go(window, key) if window.is_empty() => {
                self.close_popup();
                self.open_said(&key)
            }
            Act::Go(window, key) => {
                self.close_popup();
                windows::call(window, key)
            }
            Act::Called(key) => {
                let front = self.come_forward();
                Task::batch([front, self.open_said(&key)])
            }
            Act::Left(true) => Task::none(),
            Act::Left(false) => {
                let words = "O pencere şu an yanıt vermiyor. Biraz sonra yeniden dene.";
                self.toast(Toast::new(words))
            }
            Act::Heard(told) => {
                self.waiting.windows.hear(told);
                Task::none()
            }
        }
    }
    /// The key is from this window, or from another one that read it a moment ago.
    fn open_said(&mut self, key: &str) -> Task<Msg> {
        let there = self.in_bell().into_iter().find(|said| said.row.key == key);
        let there = there.map(|said| said.open).or_else(|| {
            // It has nothing to say any more, but it is still there.
            let id = key.strip_prefix(TAB)?.parse().ok()?;
            let open = self.tabs.iter().any(|t| t.id == id);
            open.then_some(Msg::Focus(id))
        });
        match there {
            Some(open) => {
                self.extra.card = None;
                self.update(open)
            }
            None => self.toast(Toast::new("Bu sohbet artık beklemiyor.")),
        }
    }
    /// After every step: the other windows learn what has changed here.
    pub(crate) fn waiting_follows(&mut self) -> Task<Msg> {
        if !self.waiting.windows.open() {
            return Task::none();
        }
        let rows = self.in_bell().into_iter().map(|said| said.row).collect();
        self.waiting.windows.tell(rows)
    }
    /// This window can be seen by the others from now on.
    pub(crate) fn waiting_begins(&mut self) -> Task<Msg> {
        self.waiting.windows.begin()
    }
    fn project_of(&self, dir: &std::path::Path) -> String {
        let name = self.home_of(dir).file_name();
        name.unwrap_or_default().to_string_lossy().into_owned()
    }
    /// The hint of a row.
    fn row_hint(row: &Row) -> String {
        let who = provider_name(row.provider);
        match row.home() {
            home if home.is_empty() => format!("{}\n{who}", row.title),
            home => format!("{}\n{who} · {home}", row.title),
        }
    }
}

#[cfg(test)]
mod tests;
