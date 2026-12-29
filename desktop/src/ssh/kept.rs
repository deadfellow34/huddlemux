//! Yeses that outlive this window: writing in a project of another computer, and full access
//! in a project of any computer. One over SSH is bound to the address, the project, its folder
//! and the keys by which OpenSSH knew that computer when the yes was given. With any other
//! computer, folder or key it is as if nothing was ever kept.
use super::*;
use crate::{
    composer::modes,
    kit::{Look, press_small},
    platform::keeps,
    shared::{self, Changes},
    theme::Ink,
    view::{El, small},
};
use huddlemux_core::system;
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{Column, column, container, row},
};
use std::path::Path;

mod identity;

const NAME: &str = "kept-permissions.json";
/// More than the list can have.
const MOST: usize = 256 * 1024;
const ROWS: usize = 256;
const KEYS: usize = 16;
static CHANGES: Changes<Change> = Changes::new();
const UNKNOWN: &str = "Bu bilgisayarın kimlik kaydı burada bulunamadı. İzin yalnızca bu pencere açıkken geçerli, kapanınca yeniden sorulur.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Write,
    Full,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Yes {
    /// The id of the other computer. Empty for this one.
    computer: String,
    /// The id that the project has over there.
    project: String,
    dir: String,
    /// The host keys that were on record. Empty for this computer.
    keys: Vec<String>,
    write: bool,
    full: bool,
}
impl Yes {
    fn new(space: &str, dir: &str, keys: Vec<String>, what: What) -> Self {
        let (computer, project) = space.rsplit_once('#').unwrap_or_default();
        Self {
            computer: computer.into(),
            project: project.into(),
            dir: dir.into(),
            keys,
            write: what == What::Write,
            full: what == What::Full,
        }
    }
    fn space(&self) -> String {
        format!("{}#{}", self.computer, self.project)
    }
    fn far(&self) -> bool {
        !self.computer.is_empty()
    }
    fn same_place(&self, other: &Self) -> bool {
        (&self.computer, &self.project, &self.dir) == (&other.computer, &other.project, &other.dir)
    }
    /// Every key that is on record now was there when the user said yes. A new one may be
    /// that of somebody else.
    fn holds(&self, dir: &str, keys: &[String]) -> bool {
        self.dir == dir && !keys.is_empty() && keys.iter().all(|key| self.keys.contains(key))
    }
    fn encode(&self) -> Value {
        json!({"computer":self.computer,"project":self.project,"dir":self.dir,"keys":self.keys,"write":self.write,"full":self.full})
    }
    fn decode(v: &Value) -> Option<Self> {
        let keys = items(&v["keys"]).iter().filter_map(Value::as_str);
        let yes = Self {
            computer: get(v, "computer"),
            project: get(v, "project"),
            dir: v["dir"].as_str()?.to_owned(),
            keys: keys.take(KEYS).map(str::to_owned).collect(),
            write: v["write"] == true,
            full: v["full"] == true,
        };
        // One for another computer is worth nothing without what it is bound to.
        let bound = !yes.far() || !yes.keys.is_empty() && !yes.project.is_empty();
        (bound && !yes.dir.is_empty() && (yes.write && yes.far() || yes.full)).then_some(yes)
    }
}
#[derive(Clone, PartialEq)]
enum Change {
    Keep(Yes),
    /// This yes is taken back, in a project over there or in a folder of this computer.
    Drop(String, What),
    /// Everything that was kept for a computer.
    Forget(String),
    /// Full access is not remembered any more.
    NoFull,
}
impl Change {
    fn apply(&self, all: &mut Vec<Yes>) {
        match self {
            Self::Keep(new) => {
                let old = all.iter().position(|yes| yes.same_place(new));
                let old = old.map(|i| all.remove(i));
                let mut new = new.clone();
                // What was said to a computer with other keys is over.
                if let Some(old) = old.filter(|old| old.keys == new.keys) {
                    new.write |= old.write;
                    new.full |= old.full;
                }
                all.insert(0, new);
                all.truncate(ROWS)
            }
            Self::Drop(place, what) => {
                for yes in all.iter_mut() {
                    let here = match yes.far() {
                        true => yes.space() == *place,
                        false => yes.dir == *place,
                    };
                    match what {
                        What::Write if here => yes.write = false,
                        What::Full if here => yes.full = false,
                        _ => {}
                    }
                }
            }
            Self::Forget(id) => all.retain(|yes| yes.computer != *id),
            Self::NoFull => all.iter_mut().for_each(|yes| yes.full = false),
        }
        all.retain(|yes| yes.write || yes.full)
    }
}
fn read_in(home: &Path) -> Result<Vec<Yes>, String> {
    let text = shared::text(&home.join(NAME)).map_err(|e| format!("{NAME} okunamadı. {e}"))?;
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    let list = || serde_json::from_slice::<Vec<Value>>(&text).ok();
    let broken = || format!("{NAME} bozuk. Huddlemux bu dosyaya dokunmaz, düzelt ya da taşı.");
    let list = (text.len() <= MOST).then(list).flatten();
    let list = list.ok_or_else(broken)?;
    Ok(list.iter().take(ROWS).filter_map(Yes::decode).collect())
}
fn store(home: &Path, changes: &[Change]) -> Result<Vec<Yes>, String> {
    let failed = "İzin kaydedilemedi.";
    system::private(home).map_err(|_| failed)?;
    let _lock = shared::hold(home, "kept-permissions")?;
    let old = read_in(home)?;
    let mut all = old.clone();
    changes.iter().for_each(|change| change.apply(&mut all));
    if all == old {
        return Ok(all);
    }
    let list: Vec<_> = all.iter().map(Yes::encode).collect();
    system::atomic(&home.join(NAME), json!(list).to_string().as_bytes()).map_err(|_| failed)?;
    Ok(all)
}
fn save() -> Result<Option<Vec<Yes>>, String> {
    CHANGES.write(|all| store(&system::own()?, all))
}
/// What was kept for a project of a computer that proves to be the same one.
fn prove(profile: &Profile, space: &str, dir: &str) -> Option<Yes> {
    let all = system::own().and_then(|home| read_in(&home)).ok()?;
    let yes = all.into_iter().find(|yes| yes.space() == space)?;
    yes.holds(dir, &identity::keys(profile)).then_some(yes)
}

#[derive(Clone)]
pub enum Act {
    Read(Vec<Yes>),
    Stored(Result<Option<Vec<Yes>>, String>),
    /// Writing in the open project, for good or not.
    Write(bool),
    /// The keys on record for a computer, for what is to be kept in one of its projects.
    Known(String, String, What, Vec<String>),
    /// What was kept for this project, on the connection with this number.
    Proved(String, u64, Option<Yes>),
    /// Taken back in the list of the settings.
    Drop(Yes),
}
fn msg(act: Act) -> Msg {
    message(Ui::Kept(act))
}
impl State {
    pub(crate) fn keeps_writing(&self, space: &str) -> bool {
        self.kept
            .iter()
            .any(|y| y.write && y.far() && y.space() == space)
    }
}
impl App {
    /// Another window may have kept what this one does not know, so what is taken back is
    /// always looked for in the file too.
    fn keep_change(&mut self, change: Change) -> Task<Msg> {
        change.apply(&mut self.ssh.kept);
        if !keeps() {
            return Task::none();
        }
        CHANGES.add(change);
        blocking(save, |done| msg(Act::Stored(done)))
    }
    /// What was kept before, when the window starts.
    pub(crate) fn kept_begin(&self) -> Task<Msg> {
        if !keeps() {
            return Task::none();
        }
        let read = || system::own().and_then(|home| read_in(&home));
        blocking(read, |list| match list {
            Ok(list) => msg(Act::Read(list)),
            Err(why) => Msg::Say(Toast::error(why)),
        })
    }
    /// A project was reached. What was kept for it counts only if the computer is still the
    /// one that it was kept for.
    pub(super) fn kept_prove(&self, space: &str) -> Task<Msg> {
        let link = self.ssh.links.get(space).filter(|_| keeps());
        let Some(link) = link else {
            return Task::none();
        };
        let (space, line) = (space.to_owned(), link.generation);
        let (profile, dir, place) = (link.profile.clone(), link.dir.clone(), space.clone());
        blocking(
            move || prove(&profile, &place, &dir),
            move |yes| msg(Act::Proved(space.clone(), line, yes)),
        )
    }
    /// Looks up the keys of the computer, which the yes is bound to.
    fn kept_bind(&self, space: &str, what: What) -> Task<Msg> {
        let Some(link) = self.ssh.links.get(space).filter(|_| keeps()) else {
            return Task::none();
        };
        let (profile, dir) = (link.profile.clone(), link.dir.clone());
        let space = space.to_owned();
        blocking(
            move || identity::keys(&profile),
            move |keys| msg(Act::Known(space.clone(), dir.clone(), what, keys)),
        )
    }
    /// Full access is to be remembered for the project of this chat, or not any more.
    pub(crate) fn keep_full(&mut self, tab: u64, on: bool) -> Task<Msg> {
        let Some(t) = self.tabs.iter().find(|t| t.id == tab) else {
            return Task::none();
        };
        let space = t.ssh.as_ref().map(|s| s.space.clone());
        let dir = t.chat.cwd.display().to_string();
        match (space, on) {
            (Some(space), true) => self.kept_bind(&space, What::Full),
            (space, false) => self.keep_change(Change::Drop(space.unwrap_or(dir), What::Full)),
            (None, true) => {
                self.keep_change(Change::Keep(Yes::new("", &dir, Vec::new(), What::Full)))
            }
        }
    }
    /// Another choice than the project: nothing of that is kept.
    pub(crate) fn forget_full(&mut self) -> Task<Msg> {
        self.extra.bypass_projects.clear();
        self.keep_change(Change::NoFull)
    }
    pub(super) fn kept_forget(&mut self, id: &str) -> Task<Msg> {
        self.keep_change(Change::Forget(id.to_owned()))
    }
    /// Writing was closed by the user.
    pub(super) fn kept_close(&mut self, space: &str) -> Task<Msg> {
        self.ssh.shut.insert(space.to_owned());
        self.keep_change(Change::Drop(space.to_owned(), What::Write))
    }
    pub(super) fn kept_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Read(list) | Act::Stored(Ok(Some(list))) => {
                self.ssh.kept = list;
                self.kept_here();
                Task::none()
            }
            Act::Stored(Ok(None)) => Task::none(),
            Act::Stored(Err(why)) => self.toast(Toast::error(why)),
            Act::Write(on) => self.keep_writing(on),
            Act::Known(space, dir, what, keys) => self.kept_known(space, &dir, what, keys),
            Act::Proved(space, line, Some(yes)) => self.kept_proved(&space, line, &yes),
            Act::Proved(_, _, None) => Task::none(),
            Act::Drop(yes) => self.kept_drop(&yes),
        }
    }
    /// Those of this computer need no proof.
    fn kept_here(&mut self) {
        let here = self.ssh.kept.iter().filter(|yes| yes.full && !yes.far());
        let here = here.map(|yes| modes::local_key(&yes.dir));
        self.extra.bypass_projects.extend(here)
    }
    fn keep_writing(&mut self, on: bool) -> Task<Msg> {
        let Some(space) = self.current().ssh.as_ref().map(|s| s.space.clone()) else {
            return Task::none();
        };
        if !on {
            return self.kept_close(&space);
        }
        let write = self.ssh_link().is_some_and(|l| l.write);
        let grant = match write {
            true => Task::none(),
            false => self.ssh_event(Ui::Grant(true)),
        };
        Task::batch([grant, self.kept_bind(&space, What::Write)])
    }
    fn kept_known(&mut self, space: String, dir: &str, what: What, keys: Vec<String>) -> Task<Msg> {
        // It may have been taken back while the keys were looked up.
        let still = match what {
            What::Write => self.ssh.granted.contains(&space),
            What::Full => self.extra.bypass_projects.contains(&modes::far_key(&space)),
        };
        if !still {
            return Task::none();
        }
        if keys.is_empty() {
            return self.toast(Toast::new(UNKNOWN));
        }
        self.keep_change(Change::Keep(Yes::new(&space, dir, keys, what)))
    }
    fn kept_proved(&mut self, space: &str, line: u64, yes: &Yes) -> Task<Msg> {
        let link = self.ssh.links.get_mut(space);
        let link = link.filter(|l| l.generation == line && l.dir == yes.dir && !l.pipe.closed());
        let Some(link) = link else {
            return Task::none();
        };
        // The user may have closed it while the keys were looked up.
        let write = yes.write && !self.ssh.shut.contains(space);
        let asks = write && self.ssh.granted.insert(space.to_owned());
        link.write_asked |= asks;
        if yes.full && self.prefs.bypass_policy == 2 {
            self.extra.bypass_projects.insert(modes::far_key(space));
            self.free_empty(space)
        }
        match asks {
            true => self.ssh_grant_again(space),
            false => Task::none(),
        }
    }
    /// The empty chat that came with the connection was there before the proof.
    fn free_empty(&mut self, space: &str) {
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            let here = t
                .ssh
                .as_ref()
                .is_some_and(|s| s.space == space && s.key == 0);
            if here && t.welcome() && !t.busy && self.remembers_full(t) {
                self.tabs[i].begin_full()
            }
        }
    }
    fn kept_drop(&mut self, yes: &Yes) -> Task<Msg> {
        let mut tasks = Vec::new();
        let place = match yes.far() {
            true => yes.space(),
            false => yes.dir.clone(),
        };
        if yes.write {
            tasks.push(self.keep_change(Change::Drop(place.clone(), What::Write)))
        }
        if yes.full {
            self.extra.bypass_projects.remove(&match yes.far() {
                true => modes::far_key(&place),
                false => modes::local_key(&place),
            });
            tasks.push(self.keep_change(Change::Drop(place, What::Full)))
        }
        Task::batch(tasks)
    }
    /// What is kept for a computer, under its name in the settings.
    pub(super) fn kept_rows(&self, computer: &str, c: Ink) -> Option<El<'_>> {
        let own = self.ssh.kept.iter().filter(|yes| yes.computer == computer);
        let rows: Vec<El<'_>> = own.map(|yes| kept_row(yes, c)).collect();
        (!rows.is_empty()).then(|| {
            let head = small("Her zaman açık izinler", c.muted);
            column![head, Column::with_children(rows).spacing(4)]
                .spacing(6)
                .into()
        })
    }
}
fn kept_row(yes: &Yes, c: Ink) -> El<'_> {
    let what = match (yes.write, yes.full) {
        (true, true) => "Yazma ve tam yetki",
        (true, false) => "Yazma",
        _ => "Tam yetki",
    };
    let words = column![
        crate::fit::raw(super::computers::folder(&yes.dir))
            .size(13.)
            .color(c.fg),
        crate::fit::raw(yes.dir.as_str()).size(12.).color(c.muted)
    ];
    let off = press_small("Geri al", Look::Outline, Some(msg(Act::Drop(yes.clone()))));
    row![
        container(words.spacing(1)).width(Fill),
        small(what, c.muted),
        off
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}

#[cfg(test)]
mod tests;
