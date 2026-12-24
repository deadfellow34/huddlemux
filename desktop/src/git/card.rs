//! What a push or a merge will do, before it does it.
use super::{Call, away, run::What, throw};
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    kit::{Look, press, scroll},
    sidebar::order::short,
    theme::{Ink, surface},
    view::{El, glyph, small},
};
use huddlemux_core::{
    git::write::{Aside, Done, Failure, Land, Merge, Push, PutAside, Source, Step},
    model::clean,
};
use iced::{
    Color,
    Length::{Fill, Shrink},
    Task,
    widget::{Column, column, container, row},
};
use std::{path::PathBuf, sync::atomic::AtomicBool};

const WIDTH: f32 = 520.;

/// What the page shows before it happens.
#[derive(Clone, Debug)]
pub enum Plan {
    Push(Box<Push>),
    Take(Box<Merge>),
    Land(Box<Land>),
    /// Changes go away.
    Throw(Box<throw::Throw>),
    /// They go aside, maybe on the way to another branch.
    Aside(Box<PutAside>),
    /// What lies aside is deleted.
    Forget(Box<Aside>),
}
impl Plan {
    pub(super) fn what(&self) -> What {
        match self {
            Self::Push(_) => What::Push,
            Self::Take(_) => What::Merge,
            Self::Land(_) => What::Land,
            Self::Throw(_) => What::Throw,
            Self::Aside(_) => What::Aside,
            Self::Forget(_) => What::Forget,
        }
    }
    pub(super) fn run(
        self,
        report: &mut dyn FnMut(Step),
        cancel: &AtomicBool,
    ) -> Result<Done, Failure> {
        match self {
            Self::Push(push) => push.run(report, cancel),
            Self::Take(merge) => merge.run(report, cancel),
            Self::Land(land) => land.run(report, cancel),
            Self::Throw(throw) => throw.run(),
            Self::Aside(plan) => plan.run(report, cancel),
            Self::Forget(aside) => Ok(aside.forget()?),
        }
    }
    pub(super) fn push(dir: PathBuf) -> Task<Msg> {
        let at = dir.clone();
        let look = move || Push::prepare(&dir).map(|push| Self::Push(push.into()));
        blocking(look, ready(at, What::Push))
    }
    pub(super) fn take(dir: PathBuf, from: Source) -> Task<Msg> {
        let at = dir.clone();
        let look = move || Merge::prepare(&dir, from).map(|merge| Self::Take(merge.into()));
        blocking(look, ready(at, What::Merge))
    }
    pub(super) fn land(dir: PathBuf) -> Task<Msg> {
        let at = dir.clone();
        let look = move || Land::prepare(&dir).map(|land| Self::Land(land.into()));
        blocking(look, ready(at, What::Land))
    }
}
/// The page hears what would happen, or why it cannot.
pub(super) fn ready(
    dir: PathBuf,
    what: What,
) -> impl Fn(Result<Plan, String>) -> Msg + Send + 'static {
    move |plan| Call::Ready(dir.clone(), what, plan).into()
}

impl App {
    /// A question of the page. It covers the page.
    pub(crate) fn git_card(&self, c: Ink) -> Option<El<'_>> {
        let repo = self.repo()?;
        if repo.tie.open {
            return Some(self.tie_card(repo, c));
        }
        if let Some(quit) = &repo.solve.quit {
            return Some(self.quit_card(quit, c));
        }
        if repo.plan.is_none() && repo.hub.asks() {
            return self.request_card(repo, c);
        }
        let room = (self.height - 380.).clamp(80., 260.);
        let card = match repo.plan.as_ref()? {
            Plan::Push(push) => sending(push, room, c),
            Plan::Take(merge) => taking(merge, room, c),
            Plan::Land(land) => landing(land, repo.changes().len(), room, c),
            Plan::Throw(plan) => throw::throwing(plan, room, c),
            Plan::Aside(plan) => away::putting(plan, room, c),
            Plan::Forget(aside) => away::forgetting(aside, room, c),
        };
        Some(self.dialog(card, c))
    }
    pub(crate) fn git_asks(&self) -> bool {
        let asks = |r: &super::Repo| {
            r.plan.is_some() || r.tie.open || r.solve.quit.is_some() || r.hub.asks()
        };
        self.git_shown() && self.repo().is_some_and(asks)
    }
}
pub(super) fn field<'a>(name: &'a str, value: impl text::IntoFragment<'a>, c: Ink) -> El<'a> {
    let value = text(value)
        .size(13)
        .color(c.fg)
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph);
    row![container(small(name, c.muted)).width(64), value]
        .spacing(10)
        .into()
}
pub(super) fn note<'a>(words: impl text::IntoFragment<'a>, tone: Color) -> El<'a> {
    let words = text(words)
        .size(13)
        .line_height(1.45)
        .color(tone)
        .width(Fill);
    container(row![glyph("info", tone, 15.), words].spacing(9))
        .padding([9, 11])
        .width(Fill)
        .style(move |_| surface(tone.scale_alpha(0.1), Color::TRANSPARENT, 8.))
        .into()
}
/// The commits that go somewhere, in a list of this height at most.
pub(super) fn commits<'a>(names: &'a [String], total: u32, room: f32, c: Ink) -> Option<El<'a>> {
    let mut list = Column::new().spacing(7);
    for commit in names {
        let words = crate::lang::own(commit)
            .size(13)
            .color(c.fg)
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph);
        list = list.push(row![glyph("commit", c.muted, 14.), words].spacing(9))
    }
    let rest = total.saturating_sub(names.len() as u32);
    if rest > 0 {
        list = list.push(small(format!("{rest} commit daha"), c.muted))
    }
    (total > 0).then(|| {
        let list = scroll(container(list).padding([10, 12]).width(Fill)).height(Shrink);
        container(list)
            .max_height(room)
            .width(Fill)
            .style(move |_| surface(c.sunken, c.edge, 8.))
            .into()
    })
}
pub(super) fn asking<'a>(
    sign: &'static str,
    title: String,
    body: Column<'a, Msg>,
    (yes, look): (&'static str, Look),
    c: Ink,
) -> Dialog<'a> {
    let leave = Msg::from(Call::Answer(false));
    Dialog {
        sign: glyph(sign, c.fg, 18.),
        title,
        body,
        bar: row![
            press("Vazgeç", Look::Outline, Some(leave.clone())),
            press(yes, look, Some(Call::Answer(true).into()))
        ],
        width: WIDTH,
        leave,
    }
}
fn sending<'a>(push: &'a Push, room: f32, c: Ink) -> Dialog<'a> {
    let title = match push.total {
        0 => "Dal gönderilsin mi?".to_owned(),
        n => format!("{n} commit gönderilsin mi?"),
    };
    let places = column![
        field("Dal", &push.destination, c),
        field("Adres", &push.address, c)
    ]
    .spacing(7);
    let warned = push.default.then(|| {
        note(
            "Bu, deponun varsayılan dalı. Commit’ler incelenmeden doğrudan ona eklenir.",
            c.gold,
        )
    });
    let first = push
        .first
        .then(|| note("Bu dal uzak depoda yok, ilk kez oluşturulacak.", c.muted));
    let list = commits(&push.commits, push.total, room, c);
    let body = column![places, warned, first, list];
    asking("push", title, body, ("Gönder", Look::Primary), c)
}
fn taking<'a>(merge: &'a Merge, room: f32, c: Ink) -> Dialog<'a> {
    let title = format!("{} commit bu dala alınsın mı?", merge.total);
    let places = column![
        field("Nereden", &merge.name, c),
        field("Nereye", clean(&merge.branch), c)
    ]
    .spacing(7);
    let words = if merge.moves_on() {
        "Bu dalda başka commit yok, bu yüzden dal yalnızca ileri alınır."
    } else {
        "İki dal aynı satırları değiştirdiyse birleştirme yarıda durur. Çakışmaları burada çözüp bitirebilir ya da vazgeçebilirsin."
    };
    let list = commits(&merge.commits, merge.total, room, c);
    let body = column![places, note(words, c.muted), list];
    asking("pull", title, body, ("Bu dala al", Look::Primary), c)
}
/// `left` files are not committed.
fn landing<'a>(land: &'a Land, left: usize, room: f32, c: Ink) -> Dialog<'a> {
    let title = format!(
        "{} commit {} dalına birleştirilsin mi?",
        land.total, land.main
    );
    let home = land.home.as_ref().map(|dir| {
        let dir = clean(&short(dir));
        field("Klasör", dir, c)
    });
    let places = column![
        field("Nereden", clean(&land.branch), c),
        field("Nereye", &land.main, c),
        home
    ]
    .spacing(7);
    let words = match &land.home {
        Some(_) => "Bu klasördeki dosyalar da yeni haline geçer. Uzak depoya bir şey gönderilmez.",
        None => "Uzak depoya bir şey gönderilmez.",
    };
    let left = (left > 0).then(|| {
        let words = format!("Commit etmediğin {left} dosya bu birleştirmeye girmez.");
        note(words, c.gold)
    });
    let list = commits(&land.commits, land.total, room, c);
    let body = column![places, note(words, c.muted), left, list];
    asking("merge", title, body, ("Birleştir", Look::Primary), c)
}
