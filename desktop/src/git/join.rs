//! Brings the open branch and the main one together. The foot of the list with
//! all that the branch brings has the next step for it: first the commits that
//! are missing here, so that conflicts are solved in this branch, and then the
//! way into the main one.
use super::{BUSY, Call, Repo, card::Plan, run::Errand};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    kit::{Look, press_wide},
    theme::{Ink, surface},
    view::{El, cut},
};
use huddlemux_core::{
    git::{log::Whole, write::Source},
    model::clean,
};
use iced::{
    Length::Fill,
    Task,
    widget::{column, container},
};
use std::path::{Path, PathBuf};

const THERE: &str = "Ana dalın açık olduğu klasörde bir yanıt sürüyor. Dosyalar altından değişmesin diye önce bitmesini bekle ya da durdur.";
/// Characters of a branch name on a button.
const NAME: usize = 18;

/// What comes next for the branch, in words, on a button and as a click.
fn next(whole: &Whole) -> (String, String, Call) {
    let (main, brief) = (clean(&whole.main), cut(&clean(&whole.main), NAME));
    match whole.behind {
        0 => (
            format!("{main} dalındaki her şey burada da var."),
            format!("{brief} dalına birleştir…"),
            Call::Land,
        ),
        n => (
            format!("{main} dalında burada olmayan {n} commit var."),
            format!("{brief} dalındakileri al…"),
            Call::Take(Source::Main),
        ),
    }
}

impl App {
    /// The foot of the list. On another computer it only tells how things are.
    pub(super) fn join_box<'a>(&self, repo: &Repo, c: Ink) -> Option<El<'a>> {
        let whole = repo.whole().filter(|_| !repo.halted())?;
        if repo.far && whole.behind == 0 {
            return None;
        }
        let (words, title, call) = next(whole);
        let words = text(words)
            .size(12.5)
            .line_height(1.4)
            .color(c.muted)
            .width(Fill);
        let free = repo.run.is_none();
        let button = (!repo.far).then(|| {
            let msg = free.then(|| Msg::from(call));
            press_wide(title, Look::Primary, msg)
        });
        let body = column![container(words).padding([2, 4]), button].spacing(8);
        let card = container(body)
            .padding(8)
            .width(Fill)
            .style(move |_| surface(c.layer, c.edge, 12.));
        Some(container(card).padding(10).into())
    }
    /// Nobody works in the folder whose files would change.
    pub(super) fn free(&self, plan: Plan) -> Result<Plan, String> {
        match &plan {
            Plan::Land(land) if land.home.as_ref().is_some_and(|dir| self.at_work(dir)) => {
                Err(THERE.into())
            }
            _ => Ok(plan),
        }
    }
    /// The user said yes. An answer may have begun since the question came.
    pub(super) fn agreed_to(&mut self, dir: PathBuf, plan: Plan) -> Task<Msg> {
        let what = plan.what();
        let plan = match plan {
            Plan::Take(_) | Plan::Throw(_) | Plan::Aside(_) if self.at_work(&dir) => {
                Err(BUSY.into())
            }
            plan => self.free(plan),
        };
        match plan {
            Ok(plan) => self.set_off(dir, Errand::Plan(plan), false),
            Err(why) => {
                let repo = self.repos.entry(dir).or_default();
                repo.say(what, Err(why.into()));
                Task::none()
            }
        }
    }
    /// The main branch has the commits now. Its folder looks different, and the
    /// branch has done its work.
    pub(super) fn landed(&mut self, dir: &Path, main: String, home: Option<PathBuf>) -> Task<Msg> {
        let copy = self.is_copy(dir);
        if let Some(last) = self.repos.get_mut(dir).and_then(|r| r.last.as_mut()) {
            let clear = crate::apart::Act::Clear(dir.to_owned());
            last.then = match (&home, copy) {
                (_, true) => Some(("Kopyayı kaldır…".into(), clear.into())),
                // It is open nowhere, so it can be opened here.
                (None, false) => {
                    let title = format!("{} dalına geç", cut(&main, NAME));
                    Some((title, Call::Switch(main, false).into()))
                }
                _ => None,
            }
        }
        let Some(home) = home else {
            return Task::none();
        };
        let near = |at: &&PathBuf| at.starts_with(&home) || home.starts_with(at);
        let folders: Vec<_> = self.repos.keys().filter(near).cloned().collect();
        let looks = folders.into_iter().map(|at| self.look_at(at, true));
        Task::batch(looks.collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicts_are_solved_in_the_branch_before_it_goes_on() {
        let whole = |behind| Whole {
            main: "main".into(),
            base: "a".repeat(40),
            commits: 2,
            behind,
        };
        let (words, title, call) = next(&whole(3));
        assert_eq!(words, "main dalında burada olmayan 3 commit var.");
        assert_eq!(title, "main dalındakileri al…");
        assert!(matches!(call, Call::Take(Source::Main)));
        let (_, title, call) = next(&whole(0));
        assert_eq!(title, "main dalına birleştir…");
        assert!(matches!(call, Call::Land));
    }
}
