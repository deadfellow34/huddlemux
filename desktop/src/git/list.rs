//! The left side: the files that changed.
use super::{
    Call, Pane, Repo, Side,
    order::{self, Fold, Row},
    repo::Part,
    sheet::{HEAD, hollow},
};
use crate::lang::text;
use crate::{
    app::{App, Msg, Popup},
    diff,
    fit::fit,
    kit::{scroll, tip},
    layer::focusable,
    theme::{Ink, control, surface, weight},
    view::{El, glyph, line, small},
};
use huddlemux_core::{
    git::status::{Change, Kind},
    model::clean,
};
use iced::{
    Alignment::Center,
    Color,
    Length::{Fill, Shrink},
    Padding, Task,
    font::Weight,
    widget::{
        Column, button, column, container, operation, responsive, row, scrollable, space, tooltip,
    },
};
use std::ops::Range;

pub(super) const LIST: &str = "git-list";
pub const ROW: f32 = 30.;
/// Rows beyond the visible ones that are built too.
const SPARE: usize = 8;
/// How far the files of an opened row stand to the right of it.
pub(super) const INSIDE: f32 = 16.;

/// The state of a file in words, and their colour.
pub fn kind(kind: Kind, c: Ink) -> (String, Color) {
    let tone = match kind {
        Kind::Added | Kind::Untracked => c.success,
        Kind::Deleted => c.red,
        Kind::Conflict => c.gold,
        Kind::Modified | Kind::Renamed | Kind::Type => c.muted,
    };
    let words = match kind {
        // Nobody has to know the index to see that a file is new.
        Kind::Untracked => Kind::Added.label(),
        other => other.label(),
    };
    (words.into(), tone)
}
pub(crate) fn sign<'a>(of: Kind, c: Ink) -> El<'a> {
    let name = match of {
        Kind::Added | Kind::Untracked => "plus",
        Kind::Deleted => "minus",
        Kind::Renamed => "arrow",
        Kind::Conflict => "warn",
        Kind::Modified | Kind::Type => "dot",
    };
    glyph(name, kind(of, c).1, 13.)
}
/// A box that is ticked, half ticked or empty.
fn tick<'a>(part: Part, hint: &'static str, call: Call, c: Ink) -> El<'a> {
    // Quiet: most boxes are ticked, and the button below is what matters.
    let square = crate::kit::tick(
        match part {
            Part::All => Some("check"),
            Part::Some => Some("minus"),
            Part::None => None,
        },
        true,
        c,
    );
    let msg = Msg::from(call);
    let face = button(container(square).center(ROW))
        .padding(0)
        .style(|_, _| button::Style::default())
        .on_press(msg.clone());
    tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
}
/// The rows that a list scrolled this far shows, in a view of this height or
/// a lower one. A list that became shorter shows its end.
fn window(count: usize, offset: f32, height: f32) -> Range<usize> {
    let end = (count as f32 * ROW - height).max(0.);
    let first = (offset.clamp(0., end) / ROW) as usize;
    let last = first + (height / ROW).ceil() as usize + 1;
    first.saturating_sub(SPARE).min(count)..(last + SPARE).min(count)
}
/// The list at the left of the page.
pub(super) fn git_rows<'a>(
    count: usize,
    offset: f32,
    height: f32,
    row: impl Fn(usize) -> El<'a>,
) -> El<'a> {
    let scrolled = |y, height| Call::Scrolled(y, height).into();
    rows(count, offset, height, LIST, scrolled, row)
}
/// A list of rows of one height. Only those in view become widgets.
pub(crate) fn rows<'a>(
    count: usize,
    offset: f32,
    height: f32,
    id: &'static str,
    scrolled: fn(f32, f32) -> Msg,
    row: impl Fn(usize) -> El<'a>,
) -> El<'a> {
    let shown = window(count, offset, height);
    let gap = |rows: usize| space().height(rows as f32 * ROW);
    let mut list = Column::new().push(gap(shown.start));
    let after = count - shown.end;
    // The key of a row is its number: a row that comes into view keeps the
    // state of none that has left it.
    for i in shown {
        list = list.push(row(i))
    }
    scroll(list.push(gap(after)).padding([0, 8]))
        .id(id)
        .on_scroll(move |v| scrolled(v.absolute_offset().y, v.bounds().height))
        .width(Fill)
        .height(Fill)
        .into()
}

impl App {
    /// `room` is the width of the list.
    pub(super) fn git_list<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        // The list that is open keeps its tab, also with a chat that has not begun.
        let own = self.has_deeds() || repo.pane == Pane::Chat;
        let own = own.then(|| self.own_count(repo));
        let tabs = tabs(repo, own, room, c);
        let body = match repo.pane {
            Pane::Changes => self.changes(repo, room, c),
            Pane::Past => self.past(repo, room, c),
            Pane::Whole => self.brought(repo, room, c),
            Pane::Chat => self.own(repo, c),
        };
        column![tabs, line(c), self.turns_pane(body, c)].into()
    }
    fn changes<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        let changes = repo.changes();
        if changes.is_empty() {
            return self.unchanged(repo, room, c);
        }
        let cut = repo.status.as_ref().is_some_and(|s| s.truncated);
        let cut = cut.then(|| {
            let words = "Liste çok uzun, bir bölümü gösterilmiyor. .gitignore dosyasına bak.";
            container(small(words, c.gold)).padding([6, 14])
        });
        let plain = repo.halted() || repo.far && !self.far_commits();
        let rows = &repo.order.rows;
        let list = git_rows(rows.len(), repo.offset, self.height, |i| match rows[i] {
            Row::File(at) => {
                let row = self.change_row(repo, &changes[at], plain, c);
                let start = if repo.order.inside(at) { INSIDE } else { 0. };
                container(row).padding(Padding::ZERO.left(start)).into()
            }
            Row::Fold(at) => fold_row(repo, &repo.order.folds[at], plain, c),
        });
        if plain {
            let foot = (repo.far && !repo.halted()).then(|| self.far_foot(c));
            return column![summary(repo, plain, c), list, cut, foot.flatten()].into();
        }
        // The form has to know how much room the page leaves to it.
        let form = responsive(move |room| self.commit_box(repo, room, c));
        column![summary(repo, plain, c), list, cut, form.height(Shrink)].into()
    }
    /// Nothing waits for a commit. Below that stand the latest ones.
    fn unchanged<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        const NONE: &str = "Commit edilecek değişiklik yok.";
        // The last commit can get other words all the same.
        let form = repo.amend.is_some().then(|| {
            let form = responsive(move |room| self.commit_box(repo, room, c));
            form.height(Shrink)
        });
        let fresh = repo.status.as_ref().is_some_and(|s| s.oid.is_empty());
        if fresh || repo.past.is_empty() || !repo.hunt.asked.empty() {
            let more = match fresh {
                true => "Klasöre dosya eklenince burada görünür.",
                false => "Dosyalar son commit ile aynı. Eski commit’ler Geçmiş sekmesinde.",
            };
            return column![hollow("check", NONE, more, c), form].into();
        }
        let words = row![glyph("check", c.muted, 14.), small(NONE, c.fg)];
        let words = container(words.spacing(9).align_y(Center).height(ROW + 6.))
            .padding(Padding::ZERO.left(18).right(8).top(4));
        let past = self.commits(repo, room, c);
        column![words, line(c), super::past::latest(c), past, form].into()
    }
    /// A list that takes the place of another one starts at its top.
    pub(super) fn list_top(&self) -> Task<Msg> {
        operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0., y: 0. })
    }
    /// Scrolls the list just as far as the open row needs.
    pub(super) fn reveal_row(&mut self) -> Task<Msg> {
        if self.beside() {
            return self.reveal_beside();
        }
        let (wide, height, width) = (self.git_wide(), self.height, self.git_list_width());
        let Some(repo) = self.shown_mut() else {
            return Task::none();
        };
        // Rows of commits are not all of one height.
        let commit = |id: &String| {
            let at = repo.past.iter().position(|e| e.id == *id)?;
            let tops = repo.past_tops(width);
            Some((tops[at], tops[at + 1] - tops[at]))
        };
        let at = match &repo.side {
            side if repo.pane == Pane::Chat => repo.own_row(side),
            Side::File(path) => {
                let file = repo.changes().iter().position(|c| c.path == *path);
                let row = |file| repo.order.rows.iter().position(|r| *r == Row::File(file));
                file.and_then(row)
            }
            Side::Part(path) => {
                let mut files = repo.brought.files().iter();
                files.position(|f| f.path == *path)
            }
            _ => None,
        };
        let row = match &repo.side {
            Side::Commit(id) if repo.lists_past() => commit(id),
            _ => at.map(|at| (at as f32 * ROW, ROW)),
        };
        let Some((top, tall)) = row.filter(|_| wide) else {
            return Task::none();
        };
        // Until the list was scrolled its height is a guess.
        let room = if repo.view > 0. {
            repo.view
        } else {
            (height - 330.).max(3. * ROW)
        };
        let y = if top < repo.offset {
            top
        } else if top + tall > repo.offset + room {
            top + tall - room
        } else {
            return Task::none();
        };
        repo.offset = y;
        operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0., y })
    }
}

/// "Değişiklikler", what the chat did itself, "Geçmiş", and what the branch adds up to. All
/// four stand close, and their counts only where the list has `room` for them. The lists
/// begin with the same numbers.
fn tabs<'a>(repo: &Repo, own: Option<usize>, room: f32, c: Ink) -> El<'a> {
    let close = own.is_some() && repo.whole().is_some();
    let fits = |pane| match pane {
        Pane::Changes => room >= 385.,
        _ => room >= 350.,
    };
    let tab = |title: &'static str, count: usize, pane: Pane| {
        let on = repo.pane == pane;
        let words = text(title)
            .size(13)
            .font(weight(if on { Weight::Semibold } else { Weight::Medium }))
            .color(if on { c.fg } else { c.muted })
            .wrapping(text::Wrapping::None);
        let count = (count > 0 && (!close || fits(pane))).then(|| {
            container(small(count.to_string(), c.muted))
                .padding([0, 6])
                .style(move |_| surface(c.active, Color::TRANSPARENT, 7.))
        });
        let msg = Msg::from(Call::Pane(pane));
        let face = button(row![words, count].spacing(7).align_y(Center).height(Fill))
            .height(30)
            .padding([0, if close { 6 } else { 10 }])
            .style(move |t, s| control(t, s, on))
            .on_press(msg.clone());
        focusable(face.into(), msg)
    };
    let whole = repo.whole().map(|whole| {
        let hint = format!("{} dalından beri değişen her şey", clean(&whole.main));
        let tab = tab("Tüm dal", 0, Pane::Whole);
        tip(tab, hint, tooltip::Position::Bottom)
    });
    let own = own.map(|count| {
        let hint = "Bu sohbetin commit’leri ve commit’lenmemiş dosyaları";
        let tab = tab("Bu sohbet", count, Pane::Chat);
        tip(tab, hint, tooltip::Position::Bottom)
    });
    let bar = row![
        tab("Değişiklikler", repo.changes().len(), Pane::Changes),
        own,
        tab("Geçmiş", 0, Pane::Past),
        whole
    ];
    container(bar.spacing(if close { 0 } else { 2 }).align_y(Center))
        .center_y(HEAD)
        .padding([0, if close { 4 } else { 8 }])
        .into()
}
/// Above the files: a tick for all of them, and what they add up to.
fn summary<'a>(repo: &Repo, plain: bool, c: Ink) -> El<'a> {
    let hint = match repo.part() {
        Part::All => "Hepsini bırak",
        _ => "Hepsini seç",
    };
    let tick = (!plain).then(|| tick(repo.part(), hint, Call::TickAll, c));
    container(row![tick, sum(repo, plain, c)].align_y(Center).height(ROW))
        .padding(Padding::ZERO.left(8).right(8).top(4))
        .into()
}
/// What the files add up to. `plain`: there are no boxes, and all of them count.
pub(super) fn sum<'a>(repo: &Repo, plain: bool, c: Ink) -> El<'a> {
    let (all, torn) = (repo.changes().len(), repo.torn());
    let (mut count, mut added, mut removed) = (0, 0, 0);
    // The lines of a conflict are no change yet.
    for change in repo.changes()[torn..].iter() {
        if !plain && !repo.takes(&change.path) {
            continue;
        }
        count += 1;
        added += change.added.unwrap_or(0);
        removed += change.removed.unwrap_or(0);
    }
    let new = repo.changes().iter().filter(|c| c.is_new()).count();
    let words = match count {
        _ if torn > 0 => format!("{all} dosya değişti, {torn} tanesinde çakışma var"),
        _ if plain && new == all => format!("{} yeni dosya", order::number(new)),
        _ if plain && new > 0 => {
            format!("{} dosya değişti, {} yeni", all - new, order::number(new))
        }
        _ if plain => format!("{all} dosya değişti"),
        0 => format!("{all} dosyadan hiçbiri seçili değil"),
        n if n == all => format!("{n} dosya seçili"),
        n => format!("{all} dosyadan {n} tanesi seçili"),
    };
    // The sum leads to all that it sums up.
    let on = repo.side == Side::All;
    let tone = if on { c.fg } else { c.muted };
    let words = row![
        container(fit(words).size(12.5).color(tone)).width(Fill),
        diff::counts(added, removed, c)
    ];
    // Without the boxes the words begin where the names do.
    let start = if plain { 10. } else { 6. };
    let sum = lead(words.into(), (on, start), Call::All.into());
    tip(sum, "Tüm farkları göster", tooltip::Position::Bottom)
}
/// The part of a row that opens something. It is open already, and its words
/// begin so far from its edge.
fn lead<'a>(words: El<'a>, (on, start): (bool, f32), msg: Msg) -> El<'a> {
    let face = button(container(words).center_y(Fill))
        .width(Fill)
        .height(ROW)
        .padding(Padding::ZERO.left(start).right(10))
        .style(move |t, s| control(t, s, on))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
/// Many files that nobody has to look at one by one.
pub(super) fn fold_row<'a>(repo: &Repo, fold: &Fold, plain: bool, c: Ink) -> El<'a> {
    let part = repo.part_of(fold);
    let (tone, more) = match part {
        Part::None if !plain => (c.muted, c.muted),
        _ => (c.fg, c.muted),
    };
    let (name, count) = match fold.folder.as_str() {
        "" => (fold.words.as_str(), ""),
        folder => (folder, fold.words.as_str()),
    };
    let words = row![
        glyph(if fold.open { "down" } else { "next" }, c.muted, 13.),
        crate::fit::own(clean(name))
            .size(13.)
            .font(weight(Weight::Medium))
            .color(tone),
        fit(count.to_owned()).size(12.).color(more).width(Fill),
        small(order::size(fold.size), c.muted)
    ];
    let msg = Msg::from(Call::Fold(fold.folder.clone()));
    let start = if plain { 10. } else { 6. };
    let face = lead(words.spacing(8).align_y(Center).into(), (false, start), msg);
    let hint = match (plain, part) {
        (true, _) => return face,
        (_, Part::All) => "Hepsini bırak",
        _ => "Hepsini seç",
    };
    row![
        tick(part, hint, Call::TickFold(fold.folder.clone()), c),
        face
    ]
    .align_y(Center)
    .into()
}
impl App {
    /// `plain`: it is only looked at, so nothing is chosen or done with it here.
    pub(super) fn change_row<'a>(
        &self,
        repo: &Repo,
        change: &Change,
        plain: bool,
        c: Ink,
    ) -> El<'a> {
        let on = matches!(&repo.side, Side::File(path) if *path == change.path);
        let takes = plain || repo.takes(&change.path);
        let (part, blocks) = repo.share(&change.path);
        let state = match change.kind {
            Kind::Conflict => small(change.kind.label(), c.gold),
            _ if blocks.is_some() => small(blocks.unwrap_or_default(), c.muted),
            _ if change.bulk.is_some() => small(
                order::size(change.bulk.map_or(0, |(_, size)| size)),
                c.muted,
            ),
            _ => diff::counts(change.added.unwrap_or(0), change.removed.unwrap_or(0), c),
        };
        let msg = Msg::from(Call::Open(change.path.clone()));
        let face = file_face(
            &change.path,
            Some(change.kind),
            state,
            (on, takes, plain),
            msg,
            c,
        );
        if plain {
            return face;
        }
        let hint = match part {
            Part::All => "Commit’e alma",
            Part::Some => "Dosyanın tamamını commit’e al",
            Part::None => "Commit’e al",
        };
        let open = self.popup == Some(Popup::Change) && repo.aimed == change.path;
        let row = row![tick(part, hint, Call::Tick(change.path.clone()), c), face];
        super::throw::dotted(&change.path, open, row.align_y(Center).into(), c)
    }
}
/// The name of a file with its kind before and its counts behind it. The row
/// is the open one, its file goes into the commit, and no box stands before
/// it.
pub(super) fn file_face<'a>(
    path: &str,
    kind: Option<Kind>,
    state: El<'a>,
    (on, takes, plain): (bool, bool, bool),
    msg: Msg,
    c: Ink,
) -> El<'a> {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let words = row![
        kind.map(|kind| sign(kind, c)),
        crate::fit::own(clean(name))
            .size(13.)
            .font(weight(Weight::Medium))
            .color(if takes { c.fg } else { c.muted }),
        crate::fit::own(clean(dir))
            .size(12.)
            .color(c.muted)
            .width(Fill),
        state
    ];
    let face = button(words.spacing(8).align_y(Center).height(Fill))
        .width(Fill)
        .height(ROW)
        .padding(Padding::ZERO.left(if plain { 10 } else { 6 }).right(10))
        .style(move |t, s| control(t, s, on))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_builds_only_the_rows_in_view() {
        assert_eq!(window(4, 0., 600.), 0..4);
        let top = window(5000, 0., 600.);
        assert!(top.start == 0 && top.len() < 40, "{top:?}");
        let middle = window(5000, 3000., 600.);
        assert!(middle.contains(&100) && middle.contains(&120));
        assert!(!middle.contains(&80) && !middle.contains(&140));
        // The list became shorter under the place it was scrolled to.
        assert_eq!(window(3, 3000., 600.), 0..3);
        let end = window(100, 9000., 600.);
        assert!(end.end == 100 && end.contains(&80), "{end:?}");
        assert_eq!(window(0, 0., 600.), 0..0);
    }
}
