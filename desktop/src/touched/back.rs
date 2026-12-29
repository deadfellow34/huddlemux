//! Takes back what a turn changed, or makes it again. Later edits can be
//! preserved if they merge cleanly. Show the result before writing.
use super::{Act, At, Proposal};
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, blocking, focus},
    dialog::Dialog,
    fit,
    git::BUSY,
    kit::{Look, notice, press, scroll},
    theme::{Ink, mono, surface},
    toast::Toast,
    view::{El, cut, glyph, small},
};
use huddlemux_core::{
    git::snapshot::{FileChange, Kind},
    model::clean,
    turns::{Done, Row, Shown},
};
use iced::{
    Color,
    Length::Fill,
    Padding, Task,
    widget::{Column, column, container, row},
};
/// Files the question lists. All of them stand in the window with the lines.
const ROWS: usize = 40;
const WIDTH: f32 = 560.;
/// Height of the question without its list and without the line over it, and the most
/// that the list takes.
const AROUND: f32 = 222.;
const LINE: f32 = 34.;
const TALL: f32 = 420.;

/// The answers were read again while the question stood there.
pub(crate) const ANEW: &str = "Sohbet yenilendi. Bir daha dene.";

/// The question before files are written.
pub struct Ask {
    at: At,
    /// The change is made again.
    again: bool,
    /// It can also be that no file can be put back.
    plan: Result<Box<Proposal>, String>,
}
fn verb(kind: Kind, again: bool, c: Ink) -> (&'static str, Color) {
    match (kind, again) {
        (Kind::Created, _) => ("Silinecek", c.red),
        (Kind::Deleted, _) => ("Geri gelecek", c.success),
        (Kind::Modified, false) => ("Eski haline dönecek", c.fg),
        (Kind::Modified, true) => ("Yeniden değişecek", c.fg),
        (Kind::Renamed, false) => ("Eski adını alacak", c.fg),
        (Kind::Renamed, true) => ("Yeni adını alacak", c.fg),
    }
}

impl App {
    pub(super) fn ask_back(&mut self, at: At, path: Option<String>, again: bool) -> Task<Msg> {
        if let Some(why) = self.refuses_back(at.tab) {
            return why;
        }
        let way = self.way_to(at);
        let Some(t) = self.touched_at(at).filter(|t| !t.busy) else {
            return Task::none();
        };
        let there = t.files.iter().any(|f| {
            let meant = path.as_ref().is_none_or(|p| *p == f.path);
            meant && t.back.contains(&f.path) == again
        });
        if t.kept.is_none() || !there {
            return Task::none();
        }
        let turn = t.turn();
        if self.works_at(&turn.dir) {
            return self.toast(Toast::error(BUSY));
        }
        if let Some(t) = self.touched_at(at) {
            t.busy = true
        }
        blocking(
            move || way?.look(turn, path, again).map(Box::new),
            move |plan| Act::Ready(at, again, plan).into(),
        )
    }
    pub(super) fn back_asked(&mut self, at: At, again: bool, plan: Result<Box<Proposal>, String>) {
        if let Some(t) = self.touched_at(at) {
            t.busy = false
        }
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == at.tab) {
            tab.restore = Some(Ask { at, again, plan })
        }
    }
    pub(super) fn back_answer(&mut self, yes: bool) -> Task<Msg> {
        let ask = self.tab().restore.take();
        let Some(Ask { at, again, plan }) = ask.filter(|_| yes) else {
            return focus();
        };
        let Some(plan) = plan.ok().filter(|p| p.shown.count > 0) else {
            return focus();
        };
        let Some(dir) = self.touched_at(at).map(|t| t.dir.clone()) else {
            return self.toast(Toast::error(ANEW));
        };
        // A turn may have begun since the question was asked.
        if self.works_at(&dir) {
            return self.toast(Toast::error(BUSY));
        }
        if let Some(t) = self.touched_at(at) {
            t.busy = true
        }
        let write = blocking(
            move || plan.run().map(Box::new),
            move |done| Act::Ended(at, again, done).into(),
        );
        Task::batch([focus(), write])
    }
    /// Looks again at what is different in this project, wherever it is.
    pub(crate) fn files_changed(&mut self, dir: std::path::PathBuf) -> Task<Msg> {
        match crate::reader::space_of(&dir) {
            None => self.look_at(dir, true),
            Some(space)
                if self
                    .current()
                    .ssh
                    .as_ref()
                    .is_some_and(|s| s.space == space) =>
            {
                self.far_again()
            }
            Some(_) => Task::none(),
        }
    }
    pub(super) fn back_ended(
        &mut self,
        at: At,
        again: bool,
        result: Result<Box<Done>, String>,
    ) -> Task<Msg> {
        let mut dir = None;
        if let Some(t) = self.touched_at(at) {
            t.busy = false;
            dir = Some(t.dir.clone());
            if let Ok(done) = &result {
                t.back.clone_from(&done.turn.back)
            }
        }
        // The card and the window with the lines say it themselves.
        let seen = self.page == Page::Chat && self.current().id == at.tab;
        let look = dir.map_or_else(Task::none, |dir| self.files_changed(dir));
        let toast = match result {
            Err(why) => Toast::error(why),
            Ok(all) => {
                let count = all.count;
                let done = if again {
                    format!("{count} dosyadaki değişiklik yeniden uygulandı.")
                } else {
                    format!("{count} dosya eski haline döndü.")
                };
                match all.rest {
                    None if seen => {
                        self.toast = None;
                        return look;
                    }
                    Some(rest) => Toast::error(leftover(&done, &rest)),
                    None if again => Toast::new(done),
                    None => Toast::new(done).action("Yeniden uygula", Act::Redo(at, None).into()),
                }
            }
        };
        Task::batch([self.toast(toast), look])
    }
    /// Files are being put back. They would stay half done if Ortak ended now.
    pub(crate) fn puts_back(&self) -> bool {
        let turns = self.tabs.iter().flat_map(|t| &t.docs);
        let turns = turns.filter_map(|d| d.attempt.as_ref()?.touched.as_ref());
        turns.into_iter().any(|t| t.busy) || self.returned.writes()
    }
    pub(crate) fn restore_form(&self, c: Ink) -> Option<El<'_>> {
        let ask = self.current().restore.as_ref()?;
        let leave = Msg::from(Act::Answer(false));
        let not = if ask.again {
            "yeniden uygulanamıyor"
        } else {
            "geri alınamıyor"
        };
        let close = || row![press("Kapat", Look::Primary, Some(leave.clone()))];
        let (title, body, bar) = match &ask.plan {
            Err(why) => {
                let why = column![notice("warn", c.gold, why, c)];
                (format!("Bu değişiklik {not}"), why, close())
            }
            Ok(plan) if plan.shown.count == 0 => match &plan.shown.left[..] {
                [one] => {
                    let title = format!("{} {not}", cut(name(&one.path), 40));
                    let why = text(one.why.as_str())
                        .size(13)
                        .line_height(1.45)
                        .color(c.fg);
                    (title, column![place(&one.path, c), why], close())
                }
                all => {
                    let title = format!("{} dosya {not}", plan.shown.stay.max(all.len()));
                    let list = self.plan_list(&plan.shown, ask.again, 0., c);
                    (title, column![list], close())
                }
            },
            Ok(plan) => {
                let plan = &plan.shown;
                let (act, look) = match ask.again {
                    true => ("Yeniden uygula", Look::Primary),
                    false => ("Geri al", Look::Danger),
                };
                let bar = row![
                    press("Vazgeç", Look::Outline, Some(leave.clone())),
                    press(act, look, Some(Act::Answer(true).into()))
                ];
                let about = |words| text(words).size(13).line_height(1.45).color(c.muted);
                if let ([row], []) = (&plan.files[..], &plan.left[..]) {
                    let one = &row.file;
                    let [mut to, mixed] = remarks(row);
                    // The title has both names, so only another folder is news.
                    to = to.filter(|_| {
                        let from = one.from.as_deref().unwrap_or_default();
                        folder(from) != folder(&one.path)
                    });
                    let notes = [to, mixed].into_iter().flatten();
                    let notes = notes.map(|note| small(note, c.muted));
                    let notes = Column::with_children(notes).spacing(4);
                    let (title, detail) = if row.merge.is_some() {
                        (act.to_owned(), MERGE)
                    } else {
                        (question(one, ask.again), alone(ask.again))
                    };
                    let body = column![place(&one.path, c).push(notes), about(detail)];
                    (title, body, bar)
                } else {
                    let count = plan.count;
                    let title = if plan.files.iter().any(|row| row.merge.is_some()) {
                        act.to_owned()
                    } else if ask.again {
                        format!("{count} dosyadaki değişiklik yeniden uygulansın mı?")
                    } else {
                        format!("{count} dosya bu turdan önceki haline dönsün mü?")
                    };
                    let stay = staying(plan);
                    let line = if stay.is_some() { LINE } else { 0. };
                    let stay =
                        stay.map(|words| text(words).size(13).line_height(1.45).color(c.gold));
                    let list = self.plan_list(plan, ask.again, line, c);
                    (title, column![stay, list, about(TOGETHER)], bar)
                }
            }
        };
        let dialog = Dialog {
            sign: glyph(if ask.again { "refresh" } else { "undo" }, c.fg, 18.),
            title,
            body,
            bar,
            width: WIDTH,
            leave,
        };
        Some(self.dialog(dialog, c))
    }
    /// What happens to every file, those that stay first. `line`: room for what is said
    /// over the list.
    pub(crate) fn plan_list<'a>(
        &'a self,
        plan: &'a Shown,
        again: bool,
        line: f32,
        c: Ink,
    ) -> El<'a> {
        let mut list = Column::new().spacing(7);
        for left in plan.left.iter().take(ROWS) {
            let notes = [Some(left.reason.clone()), None];
            list = list.push(entry("Aynı kalacak", c.gold, &left.path, notes, c))
        }
        for row in plan.files.iter().take(ROWS) {
            let file = &row.file;
            let (what, tone) = if row.merge.is_some() {
                ("Birleştirme", c.fg)
            } else {
                verb(file.kind, again, c)
            };
            let [first, mut second] = remarks(row);
            if plan.between.contains(&file.path) {
                second = Some(BETWEEN.into())
            }
            list = list.push(entry(what, tone, &file.path, [first, second], c))
        }
        let more = |count: usize| count.saturating_sub(ROWS);
        let hidden = more(plan.count) + more(plan.stay);
        if hidden > 0 {
            list = list.push(small(format!("ve {hidden} dosya daha"), c.muted))
        }
        let list = scroll(container(list).padding([10, 12]).width(Fill));
        container(list)
            .max_height((self.height - AROUND - line).clamp(80., TALL))
            .width(Fill)
            .style(move |_| surface(c.sunken, c.edge, 8.))
            .into()
    }
}
/// The words are the only trace of that folder.
pub(crate) fn leftover(done: &str, rest: &std::path::Path) -> String {
    format!(
        "{done} Geçici klasör silinemedi, onu elle sil: {}",
        rest.display()
    )
}
fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
pub(super) fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}
const TOGETHER: &str = "Bu tur sırasında senin ya da başka bir programın değiştirdiği dosyalar da listede olabilir. Commit’lerin, dalların ve commit’e hazırladıkların değişmez.";
/// The same for a single file.
fn alone(again: bool) -> &'static str {
    match again {
        true => {
            "Dosya, turun bittiği andaki haline gelir. Commit’lerin, dalların ve commit’e hazırladıkların değişmez."
        }
        false => {
            "Tur sırasında bu dosyada senin ya da başka bir programın yaptığı değişiklikler de geri alınır. Commit’lerin, dalların ve commit’e hazırladıkların değişmez."
        }
    }
}

/// The question about a single file says what happens to it.
fn question(file: &FileChange, again: bool) -> String {
    let short = |path: &str| cut(&clean(name(path)), 40);
    let one = short(&file.path);
    match (file.kind, &file.from) {
        (Kind::Created, _) => format!("{one} silinsin mi?"),
        (Kind::Deleted, _) => format!("{one} geri gelsin mi?"),
        (Kind::Renamed, Some(to)) if short(to) != one => {
            format!("{one} yeniden {} olsun mu?", short(to))
        }
        (Kind::Renamed, _) => format!("{one} yeniden taşınsın mı?"),
        (Kind::Modified, _) if again => format!("{one} yeniden değişsin mi?"),
        (Kind::Modified, _) => format!("{one} bu turdan önceki haline dönsün mü?"),
    }
}
const MERGE: &str =
    "Sonraki bağımsız düzenlemeler korunacak. İlk değişen satır yukarıda gösteriliyor.";
const BETWEEN: &str = "Yanıtlar arasında senin yaptığın değişiklik de geri alınır";
/// What does not go along is said first.
pub(crate) fn staying(plan: &Shown) -> Option<String> {
    match (&plan.left[..], plan.stay) {
        ([], _) => None,
        ([one], 0..=1) => Some(format!(
            "1 dosya aynı kalacak: {}. {}",
            clean(&one.path),
            one.why
        )),
        (_, all) => Some(format!(
            "{} dosya aynı kalacak, nedenleri listenin başında.",
            all
        )),
    }
}
/// What else happens to a file.
fn remarks(row: &Row) -> [Option<String>; 2] {
    if let Some(preview) = &row.merge {
        return [None, Some(preview.clone())];
    }
    let to = row.file.from.as_ref();
    let to = to.map(|to| format!("{} olacak", clean(to)));
    let mixed = row
        .mixed
        .then(|| "Karışık satır sonları tek türe çevrilecek".to_owned());
    [to, mixed]
}
/// Where the only file of the question lies.
fn place<'a>(path: &str, c: Ink) -> Column<'a, Msg> {
    let path = fit::own(clean(path)).size(12.5).font(mono()).color(c.muted);
    column![path.width(Fill)].spacing(4)
}
/// What happens to one file, and why or how.
fn entry<'a>(what: &'a str, tone: Color, path: &str, notes: [Option<String>; 2], c: Ink) -> El<'a> {
    let mut words = column![fit::own(clean(path)).size(13.).color(c.fg).width(Fill)].spacing(2);
    for note in notes.into_iter().flatten() {
        words = words.push(text(note).size(12).line_height(1.4).color(c.muted))
    }
    let what = container(small(what, tone)).width(132);
    row![what.padding(Padding::ZERO.top(1)), words]
        .spacing(10)
        .into()
}
