//! Open changes wait aside while another branch is open. A line over the list
//! tells of them and brings them back.
use super::{
    BUSY, Call, Repo,
    card::{Deed, Plan, asking, field, note, ready},
    run::{Errand, What},
    there::is_far,
};
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    fit::fit,
    kit::{Look, press, scroll, tip},
    navigation::tool,
    theme::{Ink, surface},
    view::{El, glyph, small},
};
use huddlemux_core::git::{
    wire::errand::Lying,
    write::{Aside, PutAside},
};
use iced::{
    Length::{Fill, Shrink},
    Task,
    widget::{Column, column, container, row, tooltip},
};
use serde_json::json;
use std::path::PathBuf;

pub(crate) const PUT: &str = "Değişiklikleri kenara koy…";
pub(crate) const RETURN: &str = "Kenardakileri geri getir";
/// Files that the tip names.
const NAMES: usize = 8;

/// Changes that lie aside, here or on another computer.
#[derive(Clone, Debug)]
pub struct Away {
    pub(super) lying: Lying,
    /// None: only that computer can bring them back.
    own: Option<Box<Aside>>,
}
impl Away {
    pub(super) fn there(lying: Lying) -> Self {
        Self { lying, own: None }
    }
}
impl From<Aside> for Away {
    fn from(aside: Aside) -> Self {
        Self {
            lying: (&aside).into(),
            own: Some(aside.into()),
        }
    }
}

impl App {
    /// Asks whether all open changes go aside, and with a name whether that
    /// branch opens afterwards.
    pub(super) fn put_aside(&mut self, dir: PathBuf) -> Task<Msg> {
        if self.busy_at(&dir) {
            return self.refuse(&dir, What::Aside, BUSY.into());
        }
        if self.at_hand(&dir).is_none_or(|repo| repo.run.is_some()) {
            return Task::none();
        }
        if is_far(&dir) {
            return self.far_plan(dir, What::Aside, json!({"what":"aside"}));
        }
        let at = dir.clone();
        let look = move || PutAside::prepare(&dir).map(|plan| Deed::Aside(plan.into()).into());
        blocking(look, ready(at, What::Aside))
    }
    /// A branch did not open. Maybe only open changes are in the way.
    pub(super) fn why_not(dir: PathBuf, branch: String) -> Task<Msg> {
        let at = dir.clone();
        blocking(
            move || PutAside::for_branch(&dir, &branch).ok().flatten(),
            move |plan| Call::Stands(at.clone(), plan.map(Box::new)).into(),
        )
    }
    pub(super) fn stands(&mut self, dir: PathBuf, plan: Option<Box<PutAside>>) -> Task<Msg> {
        let Some(repo) = self.repos.get_mut(&dir) else {
            return Task::none();
        };
        // Something else may have begun since.
        let still = repo.last.as_ref();
        let still = still.is_some_and(|l| l.failed && l.what == What::Switch);
        if let Some(plan) = plan.filter(|_| still && repo.run.is_none() && repo.plan.is_none()) {
            repo.last = None;
            repo.plan = Some(Deed::Aside(plan).into())
        }
        Task::none()
    }
    pub(super) fn return_aside(&mut self, dir: PathBuf) -> Task<Msg> {
        if self.busy_at(&dir) {
            return self.refuse(&dir, What::Return, BUSY.into());
        }
        let Some(repo) = self.at_hand(&dir) else {
            return Task::none();
        };
        match repo.aside.clone() {
            Some(Away { own: Some(own), .. }) => self.set_off(dir, Errand::Return(own), false),
            Some(Away { lying, .. }) => {
                let ask = json!({"what":"return","lying":lying.id});
                self.sets_off_there(dir, What::Return, ask, false)
            }
            None if repo.status.is_none() => self.wish(dir, Call::Return),
            None => self.refuse(&dir, What::Return, "Kenarda bir şey yok.".into()),
        }
    }
    /// Asks before what lies aside is deleted for good.
    pub(super) fn forgets(&mut self, dir: PathBuf) -> Task<Msg> {
        let wire = is_far(&dir).then(|| self.wire(&dir, true));
        let Some(repo) = self.at(&dir).filter(|repo| repo.run.is_none()) else {
            return Task::none();
        };
        let plan = match (repo.aside.clone(), wire) {
            (Some(Away { own: Some(own), .. }), _) => Deed::Forget(own).into(),
            (Some(Away { lying, .. }), Some(Ok(wire))) => {
                let ask = json!({"what":"forget","lying":lying.id});
                Plan::there((&lying).into(), wire, What::Forget, ask)
            }
            (Some(_), Some(Err(why))) => return self.refuse(&dir, What::Forget, why),
            _ => return Task::none(),
        };
        repo.plan = Some(plan);
        Task::none()
    }
}

/// The line over the list, as long as something of ours lies aside.
pub(super) fn away_line<'a>(repo: &Repo, c: Ink) -> Option<El<'a>> {
    let aside = &repo.aside.as_ref()?.lying;
    let place = match aside.branch.as_str() {
        "" => String::new(),
        branch => format!("{branch} dalındaki "),
    };
    let more = match aside.more {
        0 => String::new(),
        n => format!(" Daha eskiden konmuş {n} tane daha var."),
    };
    let words = format!(
        "{place}{} dosyanın değişiklikleri kenarda duruyor.{more}",
        aside.total
    );
    let words = fit(words).size(13.).color(c.fg).width(Fill);
    let mut names = aside.files.iter().take(NAMES).cloned().collect::<Vec<_>>();
    let rest = aside.total.saturating_sub(names.len());
    if rest > 0 {
        names.push(format!("ve {rest} dosya daha"))
    }
    let free = repo.run.is_none();
    let back = press(
        "Geri getir",
        Look::Outline,
        free.then(|| Call::Return.into()),
    );
    let hint = format!("Şu an açık olan dala geri getirir:\n{}", names.join("\n"));
    let bar = row![
        glyph("archive", c.muted, 16.),
        words,
        tip(back, hint, tooltip::Position::Bottom),
        tool("trash", "Kenardakileri sil…", Call::Forget.into(), c)
    ];
    Some(super::view::stripe(bar.spacing(9), 6.))
}

fn files<'a>(names: &'a [String], total: usize, room: f32, c: Ink) -> El<'a> {
    let mut list = Column::new().spacing(6);
    for name in names {
        list = list.push(
            crate::fit::own(name.clone())
                .size(13.)
                .color(c.fg)
                .width(Fill),
        )
    }
    let rest = total.saturating_sub(names.len());
    if rest > 0 {
        list = list.push(small(format!("{rest} dosya daha"), c.muted))
    }
    let list = scroll(container(list).padding([10, 12]).width(Fill)).height(Shrink);
    container(list)
        .max_height(room)
        .width(Fill)
        .style(move |_| surface(c.sunken, c.edge, 8.))
        .into()
}
pub(super) fn putting<'a>(
    names: &'a [String],
    total: usize,
    target: Option<&(String, Vec<String>)>,
    room: f32,
    c: Ink,
) -> Dialog<'a> {
    let all = files(names, total, room, c);
    let words = "Commit etmediğin bütün değişiklikler kenara konur. Bu sayfadaki bir satırdan istediğin zaman, istediğin dala geri getirirsin.";
    let Some((branch, stops)) = target else {
        let title = format!("{total} dosyadaki değişiklikler kenara konsun mu?");
        let body = column![all, note(words, c.muted)];
        return asking("archive", title, body, ("Kenara koy", Look::Primary), c);
    };
    let title = format!("{branch} dalına geçmek için değişiklikler kenara konsun mu?");
    let stops = match &stops[..] {
        [one] => one.clone(),
        [one, rest @ ..] => format!("{one} ve {} dosya daha", rest.len()),
        [] => String::new(),
    };
    let places = column![field("Engel", stops, c)];
    let body = column![places, all, note(words, c.muted)];
    asking(
        "branch",
        title,
        body,
        ("Kenara koy ve geç", Look::Primary),
        c,
    )
}
pub(super) fn forgetting<'a>(names: &'a [String], total: usize, room: f32, c: Ink) -> Dialog<'a> {
    let title = format!("Kenardaki {total} dosyanın değişiklikleri silinsin mi?");
    let words = "Bu değişiklikler başka bir yerde yok. Silince geri getiremezsin.";
    let list = files(names, total, room, c);
    let body = column![list, note(words, c.gold)];
    asking("trash", title, body, ("Sil", Look::Danger), c)
}
