//! What a push or a merge will do, before it does it.
use super::{Call, Repo, away, run::What, solve::Act, throw};
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, blocking},
    dialog::Dialog,
    kit::{Look, press, scroll},
    sidebar::order::short,
    ssh::errands::Wire,
    theme::{Ink, surface},
    view::{El, glyph, small},
};
use huddlemux_core::{
    git::{
        wire::errand::{Face, Lying},
        write::{Aside, Done, Failure, Land, Merge, Push, PutAside, Source, Step},
    },
    model::clean,
};
use iced::{
    Color,
    Length::{Fill, Shrink},
    Task,
    widget::{Column, column, container, row},
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const WIDTH: f32 = 520.;

/// What the page shows before it happens.
#[derive(Clone, Debug)]
pub struct Plan {
    face: Face,
    deed: Deed,
}
#[derive(Clone, Debug)]
pub(super) enum Deed {
    Push(Box<Push>),
    Take(Box<Merge>),
    Land(Box<Land>),
    /// Changes go away.
    Throw(Box<throw::Throw>),
    /// They go aside, maybe on the way to another branch.
    Aside(Box<PutAside>),
    /// What lies aside is deleted.
    Forget(Box<Aside>),
    /// Another computer has prepared it, and does it with this request.
    There(Wire, What, Value),
}
impl From<Deed> for Plan {
    fn from(deed: Deed) -> Self {
        let face = match &deed {
            Deed::Push(push) => (&**push).into(),
            Deed::Take(merge) => (&**merge).into(),
            Deed::Land(land) => (&**land).into(),
            Deed::Throw(throw) => throw.face(),
            Deed::Aside(plan) => (&**plan).into(),
            Deed::Forget(aside) => (&Lying::from(&**aside)).into(),
            // Its question came with it, see `there`.
            Deed::There(..) => Face::Forget {
                files: vec![],
                total: 0,
            },
        };
        Self { face, deed }
    }
}
impl Plan {
    pub(super) fn there(face: Face, wire: Wire, what: What, ask: Value) -> Self {
        let deed = Deed::There(wire, what, ask);
        Self { face, deed }
    }
    pub(super) fn what(&self) -> What {
        match &self.deed {
            Deed::Push(_) => What::Push,
            Deed::Take(_) => What::Merge,
            Deed::Land(_) => What::Land,
            Deed::Throw(_) => What::Throw,
            Deed::Aside(_) => What::Aside,
            Deed::Forget(_) => What::Forget,
            Deed::There(_, what, _) => *what,
        }
    }
    /// The main branch that moves on, and the folder of this computer that has it open.
    pub(super) fn lands(&self) -> Option<(String, Option<PathBuf>)> {
        match &self.deed {
            Deed::Land(land) => Some((land.main.clone(), land.home.clone())),
            _ => None,
        }
    }
    /// Other files come into the folder.
    pub(super) fn moves(&self) -> bool {
        matches!(
            self.what(),
            What::Merge | What::Throw | What::Aside | What::Quit
        )
    }
    pub(super) fn run(
        self,
        report: &mut dyn FnMut(Step),
        cancel: &AtomicBool,
    ) -> Result<Done, Failure> {
        match self.deed {
            Deed::Push(push) => push.run(report, cancel),
            Deed::Take(merge) => merge.run(report, cancel),
            Deed::Land(land) => land.run(report, cancel),
            Deed::Throw(throw) => throw.run(),
            Deed::Aside(plan) => plan.run(report, cancel),
            Deed::Forget(aside) => Ok(aside.forget()?),
            Deed::There(wire, _, ask) => wire.work(ask, report, cancel),
        }
    }
    pub(super) fn push(dir: PathBuf) -> Task<Msg> {
        let at = dir.clone();
        let look = move || Push::prepare(&dir).map(|push| Deed::Push(push.into()).into());
        blocking(look, ready(at, What::Push))
    }
    pub(super) fn take(dir: PathBuf, from: Source) -> Task<Msg> {
        let at = dir.clone();
        let look = move || Merge::prepare(&dir, from).map(|merge| Deed::Take(merge.into()).into());
        blocking(look, ready(at, What::Merge))
    }
    pub(super) fn land(dir: PathBuf) -> Task<Msg> {
        let at = dir.clone();
        let look = move || Land::prepare(&dir).map(|land| Deed::Land(land.into()).into());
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
        let repo = self.shown_repo()?;
        if repo.tie.open {
            return Some(self.tie_card(repo, c));
        }
        if let Some(quit) = &repo.solve.quit {
            let files = quit.files().map(clean).collect();
            let answer = |yes| Act::Answer(yes).into();
            return Some(self.quit_card(quit.operation, files, answer, c));
        }
        if repo.plan.is_none() && repo.hub.asks() {
            return self.request_card(repo, c);
        }
        let room = (self.height - 380.).clamp(80., 260.);
        let plan = repo.plan.as_ref()?;
        let card = match &plan.face {
            face @ Face::Push { .. } => sending(face, room, c),
            face @ Face::Take { .. } => taking(face, repo.far, room, c),
            face @ Face::Land { .. } => landing(face, repo, room, c),
            Face::Throw { files, total, new } => {
                throw::throwing(files, (*total, *new, repo.far), room, c)
            }
            Face::Aside {
                files,
                total,
                target,
            } => away::putting(files, *total, target.as_ref(), room, c),
            Face::Forget { files, total } => away::forgetting(files, *total, room, c),
            Face::Quit { operation, files } => {
                let answer = |yes| Call::Answer(yes).into();
                return Some(self.quit_card(*operation, files.clone(), answer, c));
            }
        };
        Some(self.dialog(card, c))
    }
    pub(crate) fn git_asks(&self) -> bool {
        let asks =
            |r: &Repo| r.plan.is_some() || r.tie.open || r.solve.quit.is_some() || r.hub.asks();
        self.page == Page::Git && self.shown_repo().is_some_and(asks)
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
fn sending<'a>(face: &'a Face, room: f32, c: Ink) -> Dialog<'a> {
    let Face::Push {
        to,
        address,
        first,
        default,
        commits: names,
        total,
    } = face
    else {
        unreachable!("the card for a push")
    };
    let title = match total {
        0 => "Dal gönderilsin mi?".to_owned(),
        n => format!("{n} commit gönderilsin mi?"),
    };
    let places = column![field("Dal", to, c), field("Adres", address, c)].spacing(7);
    let warned = default.then(|| {
        note(
            "Bu, deponun varsayılan dalı. Commit’ler incelenmeden doğrudan ona eklenir.",
            c.gold,
        )
    });
    let first = first.then(|| note("Bu dal uzak depoda yok, ilk kez oluşturulacak.", c.muted));
    let list = commits(names, *total, room, c);
    let body = column![places, warned, first, list];
    asking("push", title, body, ("Gönder", Look::Primary), c)
}
fn taking<'a>(face: &'a Face, far: bool, room: f32, c: Ink) -> Dialog<'a> {
    let Face::Take {
        from,
        to,
        ahead,
        commits: names,
        total,
    } = face
    else {
        unreachable!("the card for a merge")
    };
    let title = format!("{total} commit bu dala alınsın mı?");
    let places = column![field("Nereden", from, c), field("Nereye", to, c)].spacing(7);
    let words = match (ahead, far) {
        (true, _) => "Bu dalda başka commit yok, bu yüzden dal yalnızca ileri alınır.",
        (_, true) => {
            "İki dal aynı satırları değiştirdiyse birleştirme yarıda durur. Çakışmaları uzak bilgisayardaki asistana çözdürebilir ya da vazgeçebilirsin."
        }
        _ => {
            "İki dal aynı satırları değiştirdiyse birleştirme yarıda durur. Çakışmaları burada çözüp bitirebilir ya da vazgeçebilirsin."
        }
    };
    let list = commits(names, *total, room, c);
    let body = column![places, note(words, c.muted), list];
    asking("pull", title, body, ("Bu dala al", Look::Primary), c)
}
fn landing<'a>(face: &'a Face, repo: &Repo, room: f32, c: Ink) -> Dialog<'a> {
    let Face::Land {
        from,
        to,
        home,
        commits: names,
        total,
    } = face
    else {
        unreachable!("the card for the way into the main branch")
    };
    let title = format!("{total} commit {to} dalına birleştirilsin mi?");
    let open = home.is_some();
    let home = home.as_ref().map(|dir| {
        // The home folder there is not the one of this computer.
        let dir = match repo.far {
            true => dir.clone(),
            false => clean(&short(Path::new(dir))),
        };
        field("Klasör", dir, c)
    });
    let places = column![field("Nereden", from, c), field("Nereye", to, c), home].spacing(7);
    let words = match open {
        true => "Bu klasördeki dosyalar da yeni haline geçer. Uzak depoya bir şey gönderilmez.",
        false => "Uzak depoya bir şey gönderilmez.",
    };
    let left = repo.changes().len();
    let left = (left > 0).then(|| {
        let words = format!("Commit etmediğin {left} dosya bu birleştirmeye girmez.");
        note(words, c.gold)
    });
    let list = commits(names, *total, room, c);
    let body = column![places, note(words, c.muted), left, list];
    asking("merge", title, body, ("Birleştir", Look::Primary), c)
}
