//! A project that is in no repository itself, with some in the folders below it. The page is
//! then about one of them: the one that the user has chosen for the project, or in which the
//! open chat has worked. Git runs in none that nobody has worked in or chosen.
use super::{Call, Repo, Side};
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, Tab, blocking},
    kit::{Look, empty, press},
    navigation::choice,
    palette::{End, Entry, Item, Level, Move, Sign},
    sidebar::order::when,
    theme::{Ink, control, weight},
    view::{El, cut, glyph, small},
};
use huddlemux_core::{
    git::{
        nested::{Nested, below},
        status::NONE,
    },
    model::clean,
    remote::bridge::work::NESTED,
    time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, button, column, container, row, tooltip},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::PoisonError,
};

#[cfg(feature = "visual-test")]
pub(crate) mod scenes;

/// Projects whose choice is kept.
pub(crate) const KEPT: usize = 100;
/// Rows on the page. The others are in the list that can be searched.
const ROWS: usize = 6;
/// More than a host tells.
const MOST: usize = 200;
pub(crate) const CHOOSE: &str = "Git deposu seç…";

/// The repositories below the project of one chat.
#[derive(Clone, Debug, Default)]
pub struct Below {
    /// The project. The chat can move to another one.
    of: String,
    list: Vec<Nested>,
    /// The one that the page is about, by its path.
    open: Option<String>,
    looking: bool,
    /// The list was read.
    known: bool,
    /// One of them opens by itself when the list is there.
    pick: bool,
    /// Another computer is asked for them as soon as it has answered.
    later: bool,
}
impl Below {
    /// Those below the project. The list can have the project itself as well.
    fn others(&self) -> impl Iterator<Item = &Nested> {
        self.list.iter().filter(|one| !one.path.is_empty())
    }
    /// What opens by itself: the one with the file that somebody looks for, the one that was
    /// chosen for the project, unless the chat has worked in others only, or that of the chat.
    fn best(&self, kept: Option<&str>, file: Option<&str>) -> Option<String> {
        let holds = |one: &&Nested| file.is_some_and(|file| inside(file, &one.path).is_some());
        let mut all = self.list.iter();
        let kept = all.find(|one| Some(&*one.path) == kept);
        let worked = |one: &&Nested| one.own > 0;
        let best = (self.others().filter(holds)).max_by_key(|one| one.path.len());
        best.or(kept.filter(worked))
            .or(self.list.iter().find(worked))
            .or(kept)
            .map(|one| one.path.clone())
    }
}
/// What stands behind this folder in a path from the project on.
pub(crate) fn inside<'a>(file: &'a str, folder: &str) -> Option<&'a str> {
    file.strip_prefix(folder)?.strip_prefix('/')
}

impl Tab {
    /// The project, as what is kept for it is called.
    fn home(&self) -> String {
        match &self.ssh {
            Some(far) => far.space.clone(),
            None => self.chat.cwd.to_string_lossy().into_owned(),
        }
    }
    fn nest(&self) -> Option<&Below> {
        Some(&self.below).filter(|below| !below.of.is_empty() && below.of == self.home())
    }
    /// The repository below the project that the page is about.
    pub(crate) fn nested(&self) -> Option<&str> {
        self.nest()?.open.as_deref()
    }
    /// Where Git runs for this chat. None on another computer, and without a project.
    pub(crate) fn git_dir(&self) -> Option<PathBuf> {
        let dir = &self.chat.cwd;
        if self.ssh.is_some() || dir.as_os_str().is_empty() {
            return None;
        }
        let name = self.nested().and_then(below);
        Some(name.map_or_else(|| dir.clone(), |name| dir.join(name)))
    }
    /// Asks for the repositories below. `pick`: one of them may open by itself.
    fn asks_below(&mut self, pick: bool) {
        let of = self.home();
        if self.below.of != of {
            self.below = Below::default();
            self.far_parked.clear()
        }
        let below = &mut self.below;
        // Whoever opens the list meanwhile takes nothing away from the page.
        let pick = pick || below.looking && below.pick;
        (below.of, below.looking, below.pick) = (of, true, pick)
    }
}

/// The words for an assistant, with the repository below its folder that they are about.
pub(super) fn placed_in(nested: Option<&str>, words: &str) -> String {
    match nested.filter(|name| !name.is_empty()) {
        Some(name) => format!(
            "`{}` klasöründeki Git deposunda çalış.\n\n{words}",
            clean(name)
        ),
        None => words.into(),
    }
}

impl App {
    /// It was looked for repositories below the project of the open chat.
    pub(super) fn knows_below(&self) -> bool {
        self.current().nest().is_some_and(|below| below.known)
    }
    /// The folder of this computer in which Git runs for the open chat.
    pub(crate) fn git_folder(&self) -> Option<PathBuf> {
        self.current().git_dir()
    }
    /// What stands before the names of the files of this repository when they are called from
    /// the project. Nothing when the project is the repository, or a folder in it.
    pub(crate) fn outer(&self) -> String {
        let name = self.current().nested();
        name.map_or_else(String::new, |name| format!("{name}/"))
    }
    /// It is known that the project is in no repository, but not in this chat which ones are
    /// below it.
    pub(super) fn seek_unknown(&mut self, dir: &Path) -> Task<Msg> {
        let here = self.git_folder().as_deref() == Some(dir) && self.current().nested().is_none();
        let none = self.repos.get(dir).is_some_and(|repo| repo.trouble == NONE);
        match here && none && !self.knows_below() {
            true => self.seek_below(true),
            false => Task::none(),
        }
    }
    /// The project of the open chat is in no repository.
    pub(super) fn seek_below(&mut self, pick: bool) -> Task<Msg> {
        let t = self.current();
        if t.ssh.is_some() {
            return self.far_seek(pick);
        }
        if t.below.looking && t.nest().is_some() {
            return Task::none();
        }
        let (id, chat, deeds) = (t.id, t.chat.clone(), self.deeds.clone());
        if chat.cwd.as_os_str().is_empty() {
            return Task::none();
        }
        self.tab().asks_below(pick);
        let of = self.current().home();
        blocking(
            move || {
                let mut deeds = deeds.lock().unwrap_or_else(PoisonError::into_inner);
                deeds.nested(&chat)
            },
            move |list| Call::Nested(id, of.clone(), list).into(),
        )
    }
    fn far_seek(&mut self, pick: bool) -> Task<Msg> {
        if !self.ssh_link().is_some_and(|l| l.knows(NESTED)) {
            return Task::none();
        }
        let t = self.tab();
        t.asks_below(pick);
        // Only one request waits for its turn, and that is one that somebody looks at.
        t.below.later = t.ssh.as_ref().is_some_and(|s| s.working);
        if t.below.later {
            return Task::none();
        }
        let mine = self.has_deeds();
        self.ssh_work(json!({"action":NESTED,"mine":mine}), true)
    }
    /// The other computer has nothing else to do any more.
    pub(crate) fn far_seeks(&mut self, id: u64) -> Option<Task<Msg>> {
        let t = self.tab();
        let due = t.id == id && t.approval.is_none() && std::mem::take(&mut t.below.later);
        let pick = t.below.pick;
        due.then(|| self.far_seek(pick))
    }
    /// A host could not answer about a repository or selection the page has left since.
    pub(crate) fn far_left(&self, id: u64) -> bool {
        let t = self.tabs.iter().find(|t| t.id == id);
        let sent = |t: &Tab| {
            let sent = &t.ssh.as_ref()?.sent;
            Some(sent["superseded"] == true || sent["repo"].as_str() != t.nested())
        };
        t.and_then(sent).unwrap_or_default()
    }
    /// It matters only when something was to be done there.
    pub(crate) fn far_missed(&mut self, id: u64, why: String) -> Task<Msg> {
        let t = self.tabs.iter().find(|t| t.id == id);
        let looks = t.and_then(|t| Some(t.ssh.as_ref()?.only_looks()));
        match looks {
            Some(false) => self.toast(crate::toast::Toast::error(why)),
            _ => Task::none(),
        }
    }
    /// A host has no repository at the place that it was asked about, but it can tell of those
    /// below the project.
    pub(crate) fn far_lacks(&self, id: u64, why: &str) -> bool {
        why == NONE && self.current().id == id && self.ssh_link().is_some_and(|l| l.knows(NESTED))
    }
    /// Why a host tells of none.
    pub(super) fn far_blind(&self) -> Option<String> {
        let link = self.ssh_link().filter(|l| !l.knows(NESTED))?;
        let none = self.current().git_error == NONE;
        none.then(|| link.behind("alt klasörlerdeki depoları gösteremiyor"))
    }
    pub(crate) fn far_lost(&mut self, id: u64) -> Task<Msg> {
        if self.current().id != id {
            return Task::none();
        }
        let (seen, chat) = (self.git_seen(), self.page == Page::Chat);
        let t = self.tab();
        // One that was open and has gone does not open once more.
        let pick = t.below.open.take().is_none();
        t.far = Repo::default();
        t.git_error = NONE.into();
        let asked = |tells: fn(&crate::ssh::Target) -> bool| t.ssh.as_ref().is_some_and(tells);
        let (there, agreed) = (
            asked(crate::ssh::Target::asked_on_git),
            asked(crate::ssh::Target::changed),
        );
        // Whoever has typed a command in the chat reads on the page why nothing came of it.
        if chat && !seen && !there {
            self.page = Page::Git
        }
        let told = match agreed {
            true => self.toast(crate::toast::Toast::error(
                "Depo artık yerinde değil. Onayladığın değişiklik yapılmadı.",
            )),
            false => Task::none(),
        };
        Task::batch([told, self.far_seek(pick)])
    }
    /// A host has told them.
    pub(crate) fn far_nested(&mut self, id: u64, v: &Value) -> Task<Msg> {
        let read = |row: &Value| {
            let row = row.to_string();
            Nested::read(&huddlemux_core::json::parse(row.as_bytes())?)
        };
        let rows = v["rows"].as_array().into_iter().flatten();
        let list = rows.take(MOST).filter_map(read).collect();
        let t = self.tabs.iter().find(|t| t.id == id);
        let of = t.map(Tab::home).unwrap_or_default();
        self.nested_came(id, &of, list)
    }
    pub(super) fn nested_came(&mut self, id: u64, of: &str, list: Vec<Nested>) -> Task<Msg> {
        let front = self.current().id == id && self.git_seen();
        let kept = self.prefs.nested.iter().find(|(home, _)| home == of);
        let kept = kept.map(|(_, name)| name.clone());
        let file = self.panel.seek.clone().filter(|_| front);
        let file = file.map(|file| crate::details::below(&file, &self.chat_dir()));
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        t.below.looking = false;
        if t.below.of != of || t.home() != of {
            return Task::none();
        }
        (t.below.list, t.below.known) = (list, true);
        if t.below.others().next().is_some() && t.git_error == NONE {
            t.git_error.clear()
        }
        let pick = std::mem::take(&mut t.below.pick) && t.below.open.is_none();
        let best = t.below.best(kept.as_deref(), file.as_deref());
        if self.palette_open() && self.palette.level == Level::Nested {
            self.refill()
        }
        match best.filter(|_| pick) {
            Some(name) => self.go_into(id, name, front),
            None => Task::none(),
        }
    }
    /// The page is about this one from now on.
    fn go_into(&mut self, id: u64, name: String, front: bool) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let old = t.nested().unwrap_or_default().to_owned();
        t.git_error.clear();
        if t.ssh.is_some() && old != name {
            let next = t.far_parked.remove(&name).unwrap_or_default();
            let mut left = std::mem::replace(&mut t.far, next);
            // An answer that is on its way does not find it any more, and the answer of the
            // chat will be about another one.
            (left.looking, left.again) = (false, false);
            if matches!(left.side, Side::Report(_)) {
                left.turn(Side::Nothing);
            }
            t.far_parked.insert(old, left);
        }
        t.below.open = Some(name).filter(|name| !name.is_empty());
        if !front {
            return Task::none();
        }
        match self.git_folder() {
            Some(dir) => self.look_at(dir, true),
            None => {
                self.tab().far.outer = self.outer();
                self.far_look()
            }
        }
    }
    /// An open chat whose project has this repository below it, though its page is about
    /// another one now.
    pub(super) fn nested_at(&self, dir: &Path) -> Option<(u64, String)> {
        self.tabs.iter().filter(|t| t.ssh.is_none()).find_map(|t| {
            let here = |one: &&Nested| below(&one.path).is_some_and(|p| t.chat.cwd.join(p) == dir);
            let one = t.nest()?.list.iter().find(here)?;
            Some((t.id, one.path.clone()))
        })
    }
    pub(super) fn go_in_nested(&mut self, id: u64, name: String, msg: Msg) -> Task<Msg> {
        let focus = match self.current().id == id {
            true => Task::none(),
            false => self.update(Msg::Focus(id)),
        };
        let front = self.git_seen();
        Task::batch([focus, self.go_into(id, name, front), self.update(msg)])
    }
    /// A message about the repository on the page, for an assistant that works in the project.
    pub(super) fn placed(&self, words: &str) -> String {
        placed_in(self.current().nested(), words)
    }
    /// Somebody has chosen it. It stays the one of the project.
    pub(super) fn choose_nested(&mut self, name: String) -> Task<Msg> {
        let t = self.current();
        let known = t
            .nest()
            .is_some_and(|b| b.list.iter().any(|o| o.path == name));
        if !known {
            return Task::none();
        }
        let (id, home) = (t.id, t.home());
        let all = &mut self.prefs.nested;
        all.retain(|(of, _)| *of != home);
        // The project itself needs no choice.
        if !name.is_empty() {
            all.push((home, name.clone()))
        }
        let more = all.len().saturating_sub(KEPT);
        all.drain(..more);
        let front = self.git_seen();
        Task::batch([self.go_into(id, name, front), self.save()])
    }
    /// The one that is open has gone, or Git cannot read it. The others are still there.
    pub(super) fn nested_lost(&mut self) -> Task<Msg> {
        self.tab().below.open = None;
        self.seek_below(false)
    }
    /// Goes to the repository that has this file, when the page is about another one.
    pub(super) fn follow_file(&mut self, path: &str) -> Task<Msg> {
        let file = crate::details::below(path, &self.chat_dir());
        let t = self.current();
        let Some(below) = t.nest().filter(|below| below.open.is_some()) else {
            return Task::none();
        };
        let holds = |one: &&Nested| inside(&file, &one.path).is_some();
        let best = (below.others().filter(holds)).max_by_key(|one| one.path.len());
        match best.filter(|one| below.open.as_ref() != Some(&one.path)) {
            Some(one) => self.go_into(t.id, one.path.clone(), true),
            None => Task::none(),
        }
    }

    /// The rows of the list that can be searched.
    pub(crate) fn nested_entries(&self) -> Vec<Entry> {
        let Some(below) = self.current().nest() else {
            return Vec::new();
        };
        let now = time::now();
        let entry = |one: &Nested| {
            let name = match one.name() {
                ("", _) => "Projenin kendi klasörü",
                (name, _) => name,
            };
            let on = below.open.as_deref().unwrap_or_default() == one.path;
            let item = Item {
                id: one.path.clone(),
                note: about(one),
                end: match (on, one.at) {
                    (true, _) => End::On,
                    (_, 0) => End::Nothing,
                    (_, at) => End::Text(when(at, now)),
                },
                ..Item::say(
                    Sign::Icon("branch"),
                    clean(name),
                    Call::Into(one.path.clone()).into(),
                )
            };
            let entry = Entry::new(item);
            entry.also(&one.path, 0.6).also(&one.branch, 0.4)
        };
        below.list.iter().map(entry).collect()
    }
    /// Why there are none to choose from.
    pub(crate) fn no_nested(&self) -> Option<&'static str> {
        let nest = self.current().nest();
        let some = nest.is_some_and(|below| below.others().next().is_some());
        (!some).then_some("Alt klasörlerde bulunan depo yok")
    }
    /// Which repository it is, before the branch.
    pub(super) fn nested_button(&self, narrow: bool, c: Ink) -> Option<El<'_>> {
        let open = self.current().nested()?;
        let name = open.rsplit('/').next().unwrap_or(open);
        let name = crate::lang::own(cut(&clean(name), if narrow { 16 } else { 30 }))
            .size(14)
            .color(c.fg)
            .wrapping(text::Wrapping::None);
        let face = row![name, glyph("down", c.muted, 14.)];
        let msg = Msg::from(Call::Repos);
        let face = button(face.spacing(6).align_y(Center).height(Fill))
            .height(30)
            .padding([0, 8])
            .style(|t, s| control(t, s, false))
            .on_press(msg.clone());
        let face = crate::layer::focusable(face.into(), msg);
        let hint = format!("{}\nBaşka bir depo seç", clean(open));
        Some(crate::kit::tip(face, hint, tooltip::Position::Bottom))
    }
    /// The project is in no repository. None when nothing is known of others below it.
    pub(super) fn choose_page(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let below = t.nest().filter(|below| below.open.is_none())?;
        // The connection has another trouble.
        if !["", NONE].contains(&&*t.git_error) {
            return None;
        }
        if !below.known {
            let words = "Alt klasörlerdeki depolara bakılıyor…";
            // A connection that broke has taken the question with it.
            let asked = |s: &crate::ssh::Target| s.asks();
            let looking = below.looking && t.ssh.as_ref().is_none_or(asked);
            return looking.then(|| super::sheet::hollow("clock", words, "", c));
        }
        let count = below.others().count();
        if count == 0 {
            return None;
        }
        let now = time::now();
        let rows = below.others().take(ROWS).map(|one| {
            let at = (one.at > 0).then(|| small(when(one.at, now), c.muted));
            let msg = Call::Into(one.path.clone()).into();
            let (name, _) = one.name();
            let sign = glyph("branch", c.muted, 16.);
            choice(sign, clean(name), &about(one), at, Some(msg), c)
        });
        let title = match count {
            1 => "Bir alt klasörde Git deposu var.".to_owned(),
            n => format!("Alt klasörlerde {n} Git deposu var."),
        };
        let title = text(title)
            .size(16)
            .font(weight(Weight::Medium))
            .color(c.fg);
        let more = "Projenin kendi klasörü bir depo değil. Hangisine bakmak istediğini seç, Huddlemux bu proje için hatırlar.";
        let more = text(more).size(13).line_height(1.5).color(c.muted);
        let all = (count > ROWS).then(|| {
            let words = format!("Hepsini göster ({count})");
            press(words, Look::Outline, Some(Call::Repos.into()))
        });
        let start = t.ssh.is_none().then(|| {
            let words = "Bu klasörde yeni depo başlat";
            press(words, Look::Plain, Some(Call::Start.into()))
        });
        let list = Column::with_children(rows).spacing(2);
        let foot = row![all, start].spacing(8).align_y(Center);
        let body = column![
            column![title, more].spacing(6).padding([0, 10]),
            list,
            container(foot).padding([0, 10])
        ];
        let body = container(body.spacing(16)).max_width(560).width(Fill);
        Some(crate::kit::scroll(container(body).center_x(Fill).padding([32, 16])).into())
    }
    /// No repository is here and none is below.
    pub(super) fn start_page<'a>(&self, c: Ink) -> El<'a> {
        empty(
            "branch",
            "Bu klasörde Git deposu yok.",
            "Depo başlatınca değişiklikleri burada görür, commit eder ve eski hallerine dönebilirsin. Dosyaların aynı kalır.",
            Some(press(
                "Depo başlat",
                Look::Primary,
                Some(Call::Start.into()),
            )),
            c,
        )
    }
    pub(super) fn list_nested(&mut self) -> Task<Msg> {
        self.palette_event(Move::Open(Level::Nested, String::new()))
    }
    /// Looks again when their list opens.
    pub(crate) fn read_nested(&mut self) -> Task<Msg> {
        match self.current().nest().is_some() {
            true => self.seek_below(false),
            false => Task::none(),
        }
    }
}
/// Its branch and the folders that it is in.
fn about(one: &Nested) -> String {
    let (_, before) = one.name();
    let branch = match one.branch.as_str() {
        "" => String::new(),
        name => format!("{} dalı", clean(name)),
    };
    match (branch.as_str(), before) {
        (_, "") => branch,
        ("", _) => format!("{} içinde", clean(before)),
        _ => format!("{branch}, {} içinde", clean(before)),
    }
}
