//! The choice of the shell that a terminal opens with, in the panel and in a window of its
//! own. Every computer keeps its own, so over SSH the one over there is chosen.
use crate::{
    app::{App, Msg, blocking},
    extra,
    kit::{self, setting},
    remote::Channel,
    theme::Ink,
    toast::Toast,
    view::El,
};
use huddlemux_core::jobs::shells;
use iced::Task;
use serde_json::{Value, json};
use std::{collections::HashMap, fmt};

const AUTO: &str = "Otomatik";
const TITLE: &str = "Terminal kabuğu";

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    /// Empty for the usual one.
    id: String,
    name: String,
}
impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shells {
    now: String,
    all: Vec<Entry>,
}
/// By the computer, "" for this one.
pub type Known = HashMap<String, Shells>;
#[derive(Clone, Debug)]
pub enum Act {
    Found(String, Result<Shells, String>),
    Choose(String, String),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Shells(act).into()
    }
}
impl Shells {
    fn here() -> Self {
        let all = shells::listed().into_iter();
        let entry = |s: shells::Shell| Entry {
            id: s.id.into(),
            name: s.name.into(),
        };
        Self {
            now: shells::look().unwrap_or_default().into(),
            all: all.map(entry).collect(),
        }
    }
    /// What a host has told. Its names go into a menu, so they are short and plain.
    fn read(v: &Value) -> Self {
        let plain = |text: &str| {
            let fits = |c: char| c.is_alphanumeric() || " .-_".contains(c);
            (1..=40).contains(&text.chars().count()) && text.chars().all(fits)
        };
        let entry = |v: &Value| {
            let (id, name) = (v[0].as_str()?, v[1].as_str()?);
            (plain(id) && plain(name)).then(|| Entry {
                id: id.into(),
                name: name.into(),
            })
        };
        let all = v["all"].as_array().into_iter().flatten();
        Self {
            now: v["now"].as_str().unwrap_or_default().into(),
            all: all.filter_map(entry).take(12).collect(),
        }
    }
}

impl App {
    /// The computer of the open chat, if its Ortak lets one choose.
    fn shell_place(&self) -> Option<String> {
        let own = self.current().ssh.as_ref();
        own.map_or(Some(String::new()), |_| {
            let link = self.ssh_link()?;
            link.knows(shells::FEATURE).then(|| link.computer())
        })
    }
    /// Looks which shells this computer has, and the one of the open chat.
    pub(crate) fn shells_look(&self) -> Task<Msg> {
        let here = blocking(Shells::here, |found| {
            Act::Found(String::new(), Ok(found)).into()
        });
        let there = self.shell_place().filter(|place| !place.is_empty());
        let there = there.map(|place| self.shells_ask(place, None));
        Task::batch([here].into_iter().chain(there))
    }
    fn shells_ask(&self, place: String, set: Option<String>) -> Task<Msg> {
        let Some(pipe) = self.ssh_link().map(|link| link.road()) else {
            return Task::none();
        };
        let mut ask = json!({"op":shells::FEATURE});
        if let Some(id) = set {
            ask["set"] = json!(id)
        }
        blocking(
            move || pipe.exchange(ask).map(|(_, v)| Shells::read(&v)),
            move |told| Act::Found(place.clone(), told).into(),
        )
    }
    pub(crate) fn shells_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Found(place, Ok(found)) => {
                self.extra.shells.insert(place, found);
                Task::none()
            }
            Act::Found(_, Err(why)) => self.toast(Toast::error(why)),
            Act::Choose(place, id) => {
                if let Some(known) = self.extra.shells.get_mut(&place) {
                    known.now = id.clone()
                }
                if !place.is_empty() {
                    return self.shells_ask(place, Some(id));
                }
                blocking(
                    move || shells::choose(&id).map(|()| Shells::here()),
                    |told| Act::Found(String::new(), told).into(),
                )
            }
        }
    }
    /// The key of the one that was chosen on a computer, as far as it is known here.
    pub(crate) fn shell_of(&self, place: &str) -> &str {
        let known = self.extra.shells.get(place);
        known.map_or("", |known| known.now.as_str())
    }
    fn shell_picker(&self, place: String, c: Ink) -> Option<El<'_>> {
        let known = self
            .extra
            .shells
            .get(&place)
            .filter(|k| !k.all.is_empty())?;
        let auto = Entry {
            id: String::new(),
            name: AUTO.into(),
        };
        let all: Vec<_> = std::iter::once(auto).chain(known.all.clone()).collect();
        let chosen = all.iter().find(|entry| entry.id == known.now);
        let chosen = chosen.or(all.first()).cloned();
        let choose = move |entry: Entry| Act::Choose(place.clone(), entry.id).into();
        Some(kit::pick(all, chosen, choose, c))
    }
    /// The one of the computer whose commands are typed here.
    pub(crate) fn shell_here(&self, c: Ink) -> Option<El<'_>> {
        self.shell_picker(self.shell_place()?, c)
    }
    /// The rows of the settings: this computer, and the one of the open chat.
    pub(crate) fn shell_settings(&self, c: Ink) -> [Option<El<'_>>; 2] {
        let words = match cfg!(windows) {
            true => {
                "Yeni terminaller bununla açılır. Otomatik: varsa PowerShell 7, yoksa Windows’un PowerShell’i."
            }
            false => "Yeni terminaller bununla açılır, ! ile yazdığın satırlar da bunda çalışır.",
        };
        let here = self.shell_picker(String::new(), c);
        let here = here.map(|pick| setting(TITLE, words, pick, c));
        let place = self.shell_place().filter(|place| !place.is_empty());
        let there = place.and_then(|place| self.shell_picker(place, c));
        let there = there.zip(self.far_place()).map(|(pick, (_, _, name))| {
            let words =
                "Bu bilgisayardaki yeni terminaller bununla açılır. Seçimi o bilgisayar tutar.";
            setting(format!("{TITLE}: {name}"), words, pick, c)
        });
        [here, there]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Window, answers};

    #[test]
    fn a_host_tells_its_shells_and_keeps_the_choice() {
        let mut a = App::new().0;
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        let told =
            json!({"now":"zsh","all":[["zsh","zsh"],["bash","bash"],["x\n","kötü"],["y","<b>"]]});
        let heard = a.far_tells_back(move |_| told.clone());
        assert!(a.shell_here(a.ink()).is_none());
        let run = |a: &mut App, task| {
            for msg in answers(task) {
                let _ = a.update(msg);
            }
        };
        let task = a.shells_ask(a.shell_place().unwrap(), None);
        run(&mut a, task);
        let place = a.shell_place().unwrap();
        assert_eq!(a.extra.shells[&place].all.len(), 2);
        assert!(a.shell_here(a.ink()).is_some());
        let task = a.shells_act(Act::Choose(place, "bash".into()));
        run(&mut a, task);
        let heard = heard.lock().unwrap();
        assert_eq!(heard.last(), Some(&json!({"op":"shell","set":"bash"})));
        drop(heard);
        a.page = crate::app::Page::Settings;
        a.preferences = crate::app::SettingsTab::General;
        let texts = Window::new().texts(&a);
        assert!(
            texts.iter().any(|t| t == "Terminal kabuğu: Ofis"),
            "{texts:?}"
        );
    }
    #[test]
    fn an_older_host_offers_no_choice() {
        let mut a = App::new().0;
        a.ssh_saved();
        a.far_from("Ofis", "/srv/proje".into(), true);
        assert_eq!(a.shell_place(), None);
        assert!(a.shell_here(a.ink()).is_none());
    }
}
