//! Takes back what a turn changed, or makes it again. Later edits can be
//! preserved if they merge cleanly. Show the result before writing.
use super::{Act, At};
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
    git::snapshot::{FileChange, Kind, Restore},
    model::clean,
};
use iced::{
    Color,
    Length::Fill,
    Padding, Task,
    widget::{Column, column, container, row},
};
use std::path::PathBuf;

/// Files the question lists. All of them stand in the window with the lines.
const ROWS: usize = 40;
const WIDTH: f32 = 560.;
/// Height of the question without its list and without the line over it, and the most
/// that the list takes.
const AROUND: f32 = 222.;
const LINE: f32 = 34.;
const TALL: f32 = 420.;

/// The question before files are written.
pub struct Ask {
    at: At,
    /// The change is made again.
    again: bool,
    /// It can also be that no file can be put back.
    plan: Result<Box<Restore>, String>,
}
/// To make a change again, the turn is read backwards: a file that it renamed goes
/// by its old name there, and by its new one on the card. This leads from one to
/// the other.
fn named(file: &FileChange, again: bool) -> String {
    let other = file.from.as_ref().filter(|_| again);
    other.unwrap_or(&file.path).clone()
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
        let records = self.records.clone();
        let Some(t) = self.touched_at(at).filter(|t| !t.busy) else {
            return Task::none();
        };
        let Some((before, after)) = t.kept.clone() else {
            return Task::none();
        };
        let dir = t.dir.clone();
        let files = t.files.iter().filter(|f| {
            let meant = path.as_ref().is_none_or(|p| *p == f.path);
            meant && t.back.contains(&f.path) == again
        });
        let paths: Vec<_> = files.map(|f| named(f, again)).collect();
        if paths.is_empty() {
            return Task::none();
        }
        if self.at_work(&dir) {
            return self.toast(Toast::error(BUSY));
        }
        if let Some(t) = self.touched_at(at) {
            t.busy = true
        }
        blocking(
            move || {
                let (from, to) = if again {
                    (&after, &before)
                } else {
                    (&before, &after)
                };
                let plan = |store: &_| Restore::selective(store, &dir, from, to, &paths);
                records.with(plan).map(Box::new)
            },
            move |plan| Act::Ready(at, again, plan).into(),
        )
    }
    pub(super) fn back_asked(&mut self, at: At, again: bool, plan: Result<Box<Restore>, String>) {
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
        let Some(plan) = plan.ok().filter(|p| !p.files().is_empty()) else {
            return focus();
        };
        let Some(dir) = self.touched_at(at).map(|t| t.dir.clone()) else {
            return focus();
        };
        // A turn may have begun since the question was asked.
        if self.at_work(&dir) {
            return self.toast(Toast::error(BUSY));
        }
        if let Some(t) = self.touched_at(at) {
            t.busy = true
        }
        let paths: Vec<_> = plan.files().iter().map(|f| named(f, again)).collect();
        let write = blocking(
            move || plan.run(),
            move |done| Act::Ended(at, again, paths.clone(), done).into(),
        );
        Task::batch([focus(), write])
    }
    pub(super) fn back_ended(
        &mut self,
        at: At,
        again: bool,
        paths: Vec<String>,
        result: Result<(usize, Option<PathBuf>), String>,
    ) -> Task<Msg> {
        let mut dir = None;
        if let Some(t) = self.touched_at(at) {
            t.busy = false;
            dir = Some(t.dir.clone());
            if result.is_ok() {
                for path in paths {
                    if again {
                        t.back.remove(&path);
                    } else {
                        t.back.insert(path);
                    }
                }
            }
        }
        // The card and the window with the lines say it themselves.
        let seen = self.page == Page::Chat && self.current().id == at.tab;
        let toast = match result {
            Err(why) => Toast::error(why),
            Ok((_, None)) if seen => {
                self.toast = None;
                return dir.map_or_else(Task::none, |dir| self.look_at(dir, true));
            }
            Ok((count, rest)) => {
                let done = if again {
                    format!("{count} dosyadaki değişiklik yeniden uygulandı.")
                } else {
                    format!("{count} dosya eski haline döndü.")
                };
                match rest {
                    // The words are the only trace of that folder.
                    Some(rest) => Toast::error(format!(
                        "{done} Geçici klasör silinemedi, onu elle sil: {}",
                        rest.display()
                    )),
                    None if again => Toast::new(done),
                    None => Toast::new(done).action("Yeniden uygula", Act::Redo(at, None).into()),
                }
            }
        };
        let look = dir.map_or_else(Task::none, |dir| self.look_at(dir, true));
        Task::batch([self.toast(toast), look])
    }
    /// Files are being put back. They would stay half done if Ortak ended now.
    pub(crate) fn puts_back(&self) -> bool {
        let turns = self.tabs.iter().flat_map(|t| &t.docs);
        let turns = turns.filter_map(|d| d.attempt.as_ref()?.touched.as_ref());
        turns.into_iter().any(|t| t.busy)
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
            Ok(plan) if plan.files().is_empty() => match plan.left() {
                [one] => {
                    let title = format!("{} {not}", cut(name(&one.path), 40));
                    let why = text(one.why()).size(13).line_height(1.45).color(c.fg);
                    (title, column![place(&one.path, c), why], close())
                }
                all => {
                    let title = format!("{} dosya {not}", all.len());
                    (
                        title,
                        column![self.plan_list(plan, ask.again, 0., c)],
                        close(),
                    )
                }
            },
            Ok(plan) => {
                let (act, look) = match ask.again {
                    true => ("Yeniden uygula", Look::Primary),
                    false => ("Geri al", Look::Danger),
                };
                let bar = row![
                    press("Vazgeç", Look::Outline, Some(leave.clone())),
                    press(act, look, Some(Act::Answer(true).into()))
                ];
                let about = |words| text(words).size(13).line_height(1.45).color(c.muted);
                if let ([one], []) = (plan.files(), plan.left()) {
                    let [mut to, mixed] = remarks(plan, one);
                    // The title has both names, so only another folder is news.
                    to = to.filter(|_| {
                        let from = one.from.as_deref().unwrap_or_default();
                        folder(from) != folder(&one.path)
                    });
                    let notes = [to, mixed].into_iter().flatten();
                    let notes = notes.map(|note| small(note, c.muted));
                    let notes = Column::with_children(notes).spacing(4);
                    let (title, detail) = if plan.merge_preview(&one.path).is_some() {
                        (act.to_owned(), MERGE)
                    } else {
                        (question(one, ask.again), alone(ask.again))
                    };
                    let body = column![place(&one.path, c).push(notes), about(detail)];
                    (title, body, bar)
                } else {
                    let count = plan.files().len();
                    let title = if plan
                        .files()
                        .iter()
                        .any(|f| plan.merge_preview(&f.path).is_some())
                    {
                        act.to_owned()
                    } else if ask.again {
                        format!("{count} dosyadaki değişiklik yeniden uygulansın mı?")
                    } else {
                        format!("{count} dosya bu turdan önceki haline dönsün mü?")
                    };
                    // What does not go along is said first.
                    let stay = match plan.left() {
                        [] => None,
                        [one] => Some(format!(
                            "1 dosya aynı kalacak: {}. {}",
                            clean(&one.path),
                            one.why()
                        )),
                        all => Some(format!(
                            "{} dosya aynı kalacak, nedenleri listenin başında.",
                            all.len()
                        )),
                    };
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
    fn plan_list<'a>(&'a self, plan: &'a Restore, again: bool, line: f32, c: Ink) -> El<'a> {
        let mut list = Column::new().spacing(7);
        for left in plan.left().iter().take(ROWS) {
            let notes = [Some(left.reason.to_owned()), None];
            list = list.push(entry("Aynı kalacak", c.gold, &left.path, notes, c))
        }
        for file in plan.files().iter().take(ROWS) {
            let (what, tone) = if plan.merge_preview(&file.path).is_some() {
                ("Birleştirme", c.fg)
            } else {
                verb(file.kind, again, c)
            };
            list = list.push(entry(what, tone, &file.path, remarks(plan, file), c))
        }
        let more = |count: usize| count.saturating_sub(ROWS);
        let hidden = more(plan.files().len()) + more(plan.left().len());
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
/// What else happens to a file.
fn remarks(plan: &Restore, file: &FileChange) -> [Option<String>; 2] {
    if let Some(preview) = plan.merge_preview(&file.path) {
        return [None, Some(preview.to_owned())];
    }
    let to = file.from.as_ref();
    let to = to.map(|to| format!("{} olacak", clean(to)));
    let mixed = plan.mixed(file);
    let mixed = mixed.then(|| "Karışık satır sonları tek türe çevrilecek".to_owned());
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
