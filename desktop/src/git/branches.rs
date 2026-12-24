//! The branches as a list of the palette: to go to one, to open a new one, or
//! to merge one into the open one.
use super::{Call, branch_name};
use crate::{
    app::{App, Msg, blocking},
    palette::{End, Entry, Go, Item, Level, Sign},
};
use huddlemux_core::{
    git::{
        branch::{self, Branch},
        status::NONE,
        write::Source,
    },
    model::clean,
};
use iced::Task;

impl App {
    /// Asks Git for the branches, when their list opens.
    pub(crate) fn read_branches(&self) -> Task<Msg> {
        if self.current().ssh.is_some() {
            return self.read_roads();
        }
        let Some(dir) = self.git_folder() else {
            return Task::none();
        };
        let at = dir.clone();
        blocking(
            move || branch::branches(&dir).map(|(list, _)| list),
            move |r| Call::Listed(at.clone(), r).into(),
        )
    }
    /// They were read. A list of them may be the one in front.
    pub(super) fn branches_came(&mut self) {
        let shown = matches!(self.palette.level, Level::Branches | Level::Merge);
        if self.palette_open() && shown {
            self.refill()
        }
    }
    /// Those of the folder of the open chat, once they were read.
    fn listed(&self) -> Option<&Vec<Branch>> {
        if self.current().ssh.is_some() {
            return self.far_branches();
        }
        self.branches.get(&self.git_folder()?)
    }
    /// Those to go to. Where a local one follows one of a remote, it is the
    /// local one.
    pub(crate) fn branch_entries(&self) -> Vec<Entry> {
        let all = self.listed().into_iter().flatten();
        let own = all.filter(|b| !b.followed);
        own.map(|b| entry(b, switch(b))).collect()
    }
    /// Those that can come into the open one.
    pub(crate) fn merge_entries(&self) -> Vec<Entry> {
        let all = self.listed().into_iter().flatten();
        let others = all.filter(|b| !b.current);
        others.map(|b| entry(b, merge(b))).collect()
    }
    /// Why there are none to choose from.
    pub(crate) fn no_branches(&self) -> Option<&'static str> {
        if self.current().ssh.is_some() {
            return self.no_roads();
        }
        if self.git_folder().is_none() {
            return Some("Önce klasör aç");
        }
        if self.current().free() {
            return Some(crate::free::NO_GIT);
        }
        let none = self.repo().is_some_and(|repo| repo.trouble == NONE);
        none.then(|| match self.no_nested() {
            None => "Önce Git deposu seç",
            Some(_) => "Bu klasörde Git deposu yok",
        })
    }
    /// A row that opens a branch with the name that was typed, unless there
    /// is one already.
    pub(crate) fn new_branch(&self, typed: &str) -> Option<Item> {
        let name = branch_name(typed);
        let mut own = self.listed()?.iter().filter(|b| !b.followed);
        let known = own.any(|b| b.name == name);
        if name.is_empty() || known {
            return None;
        }
        let title = format!("“{}” adında yeni dal aç", clean(&name));
        Some(Item {
            id: "branch-new".into(),
            ..Item::say(Sign::Icon("plus"), title, Call::Switch(name, true).into())
        })
    }
}
/// Where a row leads in the list for switching.
fn switch(branch: &Branch) -> Go {
    if branch.worktree.is_some() {
        // Git allows a branch in one folder only.
        return Go::Not("Başka klasörde açık");
    }
    Go::Say(Box::new(if branch.current {
        Msg::Popup(None)
    } else {
        Call::Switch(branch.name.clone(), false).into()
    }))
}
/// The same in the list for merging. It does not matter where else the branch
/// is open, and the page asks before anything happens.
fn merge(branch: &Branch) -> Go {
    let from = Source::Branch(branch.full());
    Go::Say(Box::new(Call::Take(from).into()))
}
fn entry(branch: &Branch, go: Go) -> Entry {
    let far = branch.remote.is_some();
    let sign = Sign::Icon(if far { "globe" } else { "branch" });
    let item = Item {
        id: branch.full(),
        note: branch.subject.clone(),
        end: match (branch.current, branch.default, far) {
            (true, ..) => End::On,
            (_, true, _) => End::Text("Varsayılan".into()),
            (_, _, true) => End::Text("Uzakta".into()),
            _ => End::Nothing,
        },
        ..Item::new(sign, clean(&branch.name), go)
    };
    Entry::new(item).also(&branch.subject, 0.3)
}
