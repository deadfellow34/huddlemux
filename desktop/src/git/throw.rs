//! Changes that nobody wants any more: the menu of a file, the question before
//! they go, and the way back.
use super::{
    BUSY, Call, Repo,
    card::{Deed, asking, note, ready},
    list::sign,
    run::{Errand, What},
    split::HALF,
    there::is_far,
};
use crate::{
    app::{App, Msg, Popup, blocking},
    beside::{self, beside},
    dialog::Dialog,
    fit,
    kit::{Look, scroll},
    layer::held,
    navigation::{card, entry},
    open::Open,
    sidebar::act::Act,
    theme::{Ink, surface},
    toast::Toast,
    touched::Records,
    view::{El, icon, small},
};
use huddlemux_core::git::{
    status::{Change, Kind},
    wire::errand::{self, Face},
    write::{Discard, Done, Failure, Fate, Thrown},
};
use iced::{
    Alignment::Center,
    Border,
    Length::{Fill, Shrink},
    Task,
    advanced::widget::Id,
    widget::{Column, button, column, container, hover, mouse_area, row},
};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

pub(crate) const TITLE: &str = "Değişikliği at…";
/// The same for all files that are ticked.
pub(crate) const CHOSEN: &str = "Seçili değişiklikleri at…";
pub(crate) const BACK: &str = "Son atılanı geri getir";
/// As many can be brought back, one after the other.
const KEPT: usize = 10;
const WIDTH: f32 = 250.;
const RUNS: &str =
    "Bu projede bir Git işlemi sürüyor. Bitince Git sayfasındaki menüden geri getirebilirsin.";
const NOTHING: &str = "Geri getirilecek bir şey yok.";

/// What was thrown away in a folder. The thread that throws puts it in.
#[derive(Clone, Debug, Default)]
pub struct Bin(Arc<Mutex<Vec<Thrown>>>);
impl Bin {
    fn all(&self) -> MutexGuard<'_, Vec<Thrown>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn put(&self, thrown: Thrown) {
        let mut all = self.all();
        all.push(thrown);
        let over = all.len().saturating_sub(KEPT);
        all.drain(..over);
    }
    /// The file that comes back next, or how many do.
    pub(super) fn title(&self) -> Option<String> {
        self.all().last().map(Thrown::title)
    }
    pub(super) fn bring_back(self, records: &Records) -> Result<Done, Failure> {
        let thrown = self.all().pop().ok_or(NOTHING)?;
        let kept = thrown.clone();
        let done = records.with(|store| Ok(thrown.bring_back(store)));
        let (result, rest) = done.unwrap_or_else(|why| (Err(why.into()), Some(kept)));
        if let Some(rest) = rest {
            self.put(rest)
        }
        result
    }
}

/// Waits for a yes. The files were recorded already.
#[derive(Clone, Debug)]
pub struct Throw {
    discard: Discard,
    records: Records,
    bin: Bin,
}
impl Throw {
    pub(super) fn face(&self) -> Face {
        (&self.discard).into()
    }
    pub(super) fn run(self) -> Result<Done, Failure> {
        let discard = self.discard;
        let (mut done, thrown) = self.records.with(|store| Ok(discard.run(store)))??;
        self.bin.put(thrown);
        done.message
            .push_str(" Huddlemux kapanana kadar geri getirebilirsin.");
        Ok(done)
    }
}

fn dots(path: &str) -> Id {
    Id::from(format!("change-{path}"))
}
/// The row of a file with its dots, which are seen under the pointer.
pub(super) fn dotted<'a>(path: &str, open: bool, face: El<'a>, c: Ink) -> El<'a> {
    let menu = Msg::from(Call::Aim(path.to_owned()));
    // The button covers the counts, so it needs its own ground.
    let more = button(container(icon("more", c.fg)).center(24))
        .padding(0)
        .on_press(menu.clone())
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let edge = if hot { c.strong } else { c.edge };
            button::Style {
                background: Some(c.layer.into()),
                border: Border::default().rounded(7).width(1).color(edge),
                ..Default::default()
            }
        });
    let more = container(container(more).id(dots(path)))
        .align_right(Fill)
        .center_y(super::list::ROW)
        .padding([0, 5]);
    let row = held(hover(face, more), open);
    mouse_area(row).on_right_press(menu).into()
}

impl App {
    /// Opens the menu of a file, at its dots.
    pub(super) fn aim(&mut self, path: String) -> Task<Msg> {
        let place = beside::find(dots(&path)).map(Msg::PopupAt);
        let Some(repo) = self.shown_mut() else {
            return Task::none();
        };
        repo.aimed = path;
        let _ = self.update(Msg::Popup(Some(Popup::Change)));
        place
    }
    pub(crate) fn change_menu(&self, c: Ink) -> El<'_> {
        let repo = self.shown_repo();
        let found = repo.and_then(|r| Some((r, r.change(&r.aimed)?)));
        let rows = found.map_or_else(Column::new, |(repo, change)| {
            self.change_rows(repo, change, c)
        });
        beside(card(rows.spacing(2), WIDTH, c), self.popup_at)
    }
    fn change_rows<'a>(&self, repo: &Repo, change: &Change, c: Ink) -> Column<'a, Msg> {
        let row = |sign, title: String, msg: Msg| entry(sign, title, msg, false, c);
        let path = &change.path;
        let one = Call::Throw(Some(path.clone())).into();
        let mut rows = Column::new().push(row("trash", TITLE.into(), one));
        let count = repo.chosen().count();
        if count > 1 && repo.takes(path) && repo.splits.is_empty() {
            let title = format!("Seçili {count} dosyayı at…");
            rows = rows.push(row("trash", title, Call::Throw(None).into()))
        }
        // No editor of this computer reaches the other one.
        let root = repo.status.as_ref().filter(|_| !repo.far).map(|s| &s.root);
        if let Some(root) = root.filter(|_| change.kind != Kind::Deleted) {
            let file = root.join(path).display().to_string();
            let open = Open::File(file, None).into();
            rows = rows.push(row("external", "Düzenleyicide aç".into(), open))
        }
        let copy = Act::Copy("Dosya yolu", repo.called(path)).into();
        rows.push(row("copy", "Dosya yolunu kopyala".into(), copy))
    }
    /// Asks before this file, or all that are ticked, go back to the last commit.
    pub(super) fn throw(&mut self, dir: PathBuf, path: Option<String>) -> Task<Msg> {
        let working = self.busy_at(&dir);
        let records = self.records.clone();
        let Some(repo) = self.at_hand(&dir).filter(|r| r.run.is_none()) else {
            return Task::none();
        };
        let all = path.is_none();
        if all && repo.status.is_none() {
            return self.wish(dir, Call::Throw(None));
        }
        let paths: Vec<_> = match path {
            Some(path) => vec![path],
            None => repo.chosen().map(|c| c.path.clone()).collect(),
        };
        let half = all && !repo.splits.is_empty();
        if working || half || paths.is_empty() {
            let why = if working {
                BUSY
            } else if half {
                HALF
            } else if repo.changes().is_empty() {
                "Atılacak bir değişiklik yok."
            } else {
                "Önce en az bir dosya seç."
            };
            return self.refuse(&dir, What::Throw, why.into());
        }
        if is_far(&dir) {
            let paths = format!("{{{}}}", errand::files(&paths, &[]));
            let mut ask = serde_json::from_str(&paths).unwrap_or_else(|_| json!({}));
            ask["what"] = json!("throw");
            return self.far_plan(dir, What::Throw, ask);
        }
        let (at, bin) = (dir.clone(), repo.bin.clone());
        let look = move || {
            let discard = records.with(|store| Discard::prepare(store, &dir, &paths))?;
            let throw = Throw {
                discard,
                records,
                bin,
            };
            Ok(Deed::Throw(throw.into()).into())
        };
        blocking(look, ready(at, What::Throw))
    }
    pub(super) fn throw_back(&mut self, dir: PathBuf) -> Task<Msg> {
        if self.busy_at(&dir) {
            return self.refuse(&dir, What::Restore, BUSY.into());
        }
        if is_far(&dir) {
            return self.sets_off_there(dir, What::Restore, json!({"what":"restore"}), false);
        }
        let records = self.records.clone();
        let bin = self.repos.entry(dir.clone()).or_default().bin.clone();
        self.set_off(dir, Errand::Restore(bin, records), false)
    }
    /// From the line over another page, which stays open. The answer comes there as well.
    pub(super) fn restore_in(&mut self, dir: PathBuf) -> Task<Msg> {
        let runs = self.at(&dir).is_some_and(|r| r.run.is_some());
        if self.busy_at(&dir) || runs {
            let why = if runs { RUNS } else { BUSY };
            return self.toast(Toast::error(why));
        }
        self.throw_back(dir)
    }
}

/// What happens to a file, and the sign it has in the list.
fn told(fate: Fate) -> (&'static str, Kind) {
    match fate {
        Fate::Old => ("son commit’teki haline döner", Kind::Modified),
        Fate::Gone => ("silinir", Kind::Deleted),
        Fate::Back => ("geri gelir", Kind::Added),
        Fate::Name => ("eski adını alır", Kind::Renamed),
    }
}
/// How many files there are, whether all of them are new, and whether they are on another
/// computer.
pub(super) fn throwing<'a>(
    files: &'a [(String, Fate)],
    (total, new, far): (usize, bool, bool),
    room: f32,
    c: Ink,
) -> Dialog<'a> {
    let title = match (files, new) {
        ([(one, _)], true) => format!("{one} silinsin mi?"),
        ([(one, _)], _) => format!("{one} dosyasındaki değişiklik atılsın mı?"),
        (_, true) => format!("{total} yeni dosya silinsin mi?"),
        _ => format!("{total} dosyadaki değişiklikler atılsın mı?"),
    };
    let mut list = Column::new().spacing(7);
    for (path, fate) in files {
        let (words, kind) = told(*fate);
        let tone = if *fate == Fate::Gone { c.red } else { c.muted };
        let name = fit::own(path.clone()).size(13.).color(c.fg).width(Fill);
        let row = row![sign(kind, c), name, small(words, tone)].spacing(9);
        list = list.push(row.align_y(Center))
    }
    if let more @ 1.. = total.saturating_sub(files.len()) {
        list = list.push(small(format!("{more} dosya daha"), c.muted))
    }
    let list = scroll(container(list).padding([10, 12]).width(Fill)).height(Shrink);
    let list = container(list)
        .max_height(room)
        .width(Fill)
        .style(move |_| surface(c.sunken, c.edge, 8.));
    let words = match far {
        true => {
            "Bir kopyaları alındı, bağlantı kapanana kadar geri getirebilirsin. Sonra geri dönüşü yok."
        }
        false => {
            "Bir kopyaları alındı, Huddlemux kapanana kadar geri getirebilirsin. Sonra geri dönüşü yok."
        }
    };
    let yes = if new { "Sil" } else { "At" };
    let body = column![list, note(words, c.muted)];
    asking("trash", title, body, (yes, Look::Danger), c)
}
