//! What a press on the page does, for a repository of this computer and of another one alike.
use super::{
    BUSY, Call, Repo, branch_name,
    card::Plan,
    run::{Errand, What},
    save, sheet,
    there::{There, is_far},
};
use crate::app::{App, Msg, blocking};
use huddlemux_core::git::{
    wire::errand,
    write::{Source, pull_request_page},
};
use iced::Task;
use serde_json::{Value, json};
use std::{
    ops::ControlFlow::{self, Break, Continue},
    path::PathBuf,
};

/// The files of a commit as the host reads them.
pub(super) fn files(repo: &Repo) -> Value {
    let paths: Vec<_> = repo.chosen().map(|c| c.path.clone()).collect();
    let fields = format!("{{{}}}", errand::files(&paths, &repo.parts()));
    serde_json::from_str(&fields).unwrap_or_else(|_| json!({}))
}

impl Repo {
    /// What only changes how the page stands, or what the next commit takes.
    fn stands_so(&mut self, call: Call) -> ControlFlow<Task<Msg>, Call> {
        match call {
            Call::Fold(folder) => self.fold(&folder),
            Call::TickFold(folder) => self.tick_fold(&folder),
            Call::Tick(path) => self.tick(path),
            Call::TickAll => self.tick_all(),
            Call::TickBlock(block) => self.tick_block(block),
            Call::More => self.shown = self.shown.saturating_add(sheet::LINES * 3),
            Call::Edit(action) => {
                if action.is_edit() {
                    self.desk.typed()
                }
                self.message.perform(action)
            }
            Call::Aside(true) => {
                self.mend_no_more();
                self.branch.get_or_insert_default();
                return Break(iced::widget::operation::focus(save::BRANCH));
            }
            Call::Aside(false) => self.branch = None,
            Call::Onward => self.send = !self.send,
            Call::Name(name) => self.branch = Some(name),
            Call::Narrow => self.narrowed = !self.narrowed,
            Call::Focus(focus) => self.focus = focus,
            Call::Scrolled(y, height) => (self.offset, self.view) = (y, height),
            Call::Output => {
                self.turn(super::Side::Output);
            }
            Call::Stop => {
                if let Some(run) = &mut self.run {
                    run.stop()
                }
            }
            // Not while somebody reads what it printed.
            Call::Time => {
                if self.side != super::Side::Output {
                    self.last = self.last.take().filter(|last| !last.over())
                }
            }
            other => return Continue(other),
        }
        Break(Task::none())
    }
}

impl App {
    /// Gives the call back when it is none that both kinds of repositories share.
    pub(super) fn deed(&mut self, dir: PathBuf, call: Call) -> ControlFlow<Task<Msg>, Call> {
        let far = is_far(&dir);
        let working = self.busy_at(&dir);
        let Some(repo) = self.at_hand(&dir) else {
            return Break(Task::none());
        };
        let call = match repo.stands_so(call) {
            Break(task) => return Break(task),
            Continue(call) => call,
        };
        let (free, tied) = (repo.run.is_none(), repo.status.is_none() || repo.tied());
        Break(match call {
            Call::Pen(pen) => self.pen(dir, pen),
            Call::Save | Call::Reviewed(_) => self.commit_call(dir, call),
            Call::Throw(path) => self.throw(dir, path),
            Call::Restore => self.throw_back(dir),
            Call::Amend => self.amend(dir),
            Call::PutAside => self.put_aside(dir),
            Call::Return => self.return_aside(dir),
            Call::Forget => self.forgets(dir),
            Call::Bind => self.ask_address(dir),
            Call::Address(typed) => {
                self.address_typed(dir, typed);
                Task::none()
            }
            Call::Tie(yes) => self.tie_to(dir, yes),
            // There is nothing to ask yet.
            Call::Fetch | Call::Pull | Call::Send if !tied => self.ask_address(dir),
            Call::Fetch => self.does(dir, Errand::Fetch, "fetch"),
            Call::Pull if working => self.refuse(&dir, What::Pull, BUSY.into()),
            Call::Pull => self.does(dir, Errand::Pull, "pull"),
            Call::Send if free => self.plan_push(dir),
            Call::Take(from) if !far || !matches!(from, Source::Branch(_)) => {
                if working {
                    self.refuse(&dir, What::Merge, BUSY.into())
                } else if !free {
                    Task::none()
                } else if far {
                    let from = match from {
                        Source::Main => "main",
                        _ => "upstream",
                    };
                    self.far_plan(dir, What::Merge, json!({"what":"take","from":from}))
                } else {
                    Plan::take(dir, from)
                }
            }
            Call::Land if free && far => self.far_plan(dir, What::Land, json!({"what":"land"})),
            Call::Land if free => Plan::land(dir),
            Call::Send | Call::Land => Task::none(),
            Call::Answer(yes) => {
                let plan = self.at(&dir).and_then(|repo| repo.plan.take());
                match plan.filter(|_| yes) {
                    Some(plan) => self.agreed_to(dir, plan),
                    None => Task::none(),
                }
            }
            Call::Older => {
                let skip = self.at(&dir).map_or(0, |repo| repo.past.len() as u32);
                self.read_past(dir, skip)
            }
            Call::Hub(ask) => self.hub(ask),
            Call::Web => self.find_page(dir, Call::Webbed),
            other => return Continue(other),
        })
    }
    /// Runs what needs no question before, here or there.
    pub(super) fn does(&mut self, dir: PathBuf, near: Errand, there: &str) -> Task<Msg> {
        match is_far(&dir) {
            true => self.sets_off_there(dir, near.what(), json!({"what":there}), false),
            false => self.set_off(dir, near, false),
        }
    }
    pub(super) fn plan_push(&mut self, dir: PathBuf) -> Task<Msg> {
        match is_far(&dir) {
            true => self.far_plan(dir, What::Push, json!({"what":"push"})),
            false => Plan::push(dir),
        }
    }
    /// Looks for the page on which a pull request starts.
    pub(super) fn find_page(
        &self,
        dir: PathBuf,
        told: impl Fn(Option<String>) -> Call + Send + 'static,
    ) -> Task<Msg> {
        if !is_far(&dir) {
            return blocking(
                move || pull_request_page(&dir),
                move |page| told(page).into(),
            );
        }
        let wire = self.wire(&dir, false).ok();
        let look = move || {
            let told = wire?.ask(json!({"what":"page"})).ok()?;
            let v: Value = serde_json::from_str(&told).ok()?;
            let page = v["page"].as_str()?;
            page.starts_with("https://").then(|| page.to_owned())
        };
        blocking(look, move |page| told(page).into())
    }
    /// Commits what is ticked. An assistant reads it before, if that is wanted.
    fn commit_call(&mut self, dir: PathBuf, call: Call) -> Task<Msg> {
        if matches!(call, Call::Save)
            && self.prefs.checks
            && !std::mem::take(&mut self.extra.checked)
        {
            return self.before_here(dir);
        }
        let review = match call {
            Call::Reviewed(patch) => Some(patch),
            _ => None,
        };
        let Some(repo) = self.at(&dir).filter(|r| r.hindrance().is_none()) else {
            return Task::none();
        };
        // The message is there, and soon there is nothing left to write about.
        repo.desk.stop();
        let send = repo.sends();
        let errand = Errand::Commit {
            review: review.clone(),
            message: repo.message.text(),
            paths: repo.chosen().map(|c| c.path.clone()).collect(),
            parts: repo.parts(),
            branch: repo.branch.as_deref().map(branch_name),
            on: repo.on(),
            amend: repo.amend.as_ref().map(|a| a.oid.clone()),
        };
        if !is_far(&dir) {
            return self.set_off(dir, errand, send);
        }
        let mut ask = files(repo);
        ask["what"] = json!("commit");
        ask["message"] = json!(repo.message.text().trim());
        ask["branch"] = json!(repo.branch.as_deref().map(branch_name));
        ask["amend"] = json!(repo.amend.as_ref().map(|a| &a.oid));
        if let Some(on) = repo.on() {
            ask["on"] = json!(on)
        }
        if let Some(review) = review {
            ask["review"] = json!(review)
        }
        let whole = repo.splits.is_empty() && repo.branch.is_none();
        let plain = whole && repo.amend.is_none() && !send;
        if plain && !self.far_able() {
            return self.old_commit(dir, ask);
        }
        self.sets_off_there(dir, What::Commit, ask, send)
    }
    /// A host from before makes a commit of whole files, and nothing more.
    fn old_commit(&mut self, dir: PathBuf, mut ask: Value) -> Task<Msg> {
        match self.old_wire(self.current().id) {
            Ok(wire) => {
                let reviewed = ask["review"].is_string();
                ask["action"] = json!(if reviewed { "reviewed" } else { "commit" });
                let there = There {
                    wire,
                    what: What::Commit,
                    ask,
                    old: true,
                };
                self.set_off(dir, Errand::There(there), false)
            }
            Err(why) => self.refuse(&dir, What::Commit, why),
        }
    }
}
