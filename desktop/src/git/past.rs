//! The commits that led here, and a search among them.
use super::{
    Call, Pane, Repo, Side,
    list::ROW,
    look::PAST,
    rows::{self, height, long, tops},
    sheet::hollow,
};
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    fit,
    kit::{Look, badge, empty, field, pills, press, searching, tip, tip_card},
    layer::focusable,
    navigation::{toggle, tool},
    sidebar::order::when,
    theme::{Ink, control, weight},
    toast::Toast,
    view::{El, cut, glyph, line, small},
};
use huddlemux_core::{
    git::log::{self, Entry, Found, Query},
    model::clean,
    time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{Column, button, column, container, row, space, tooltip},
};
use std::path::{Path, PathBuf};

/// Width of the card that shows a whole subject.
const TIP: f32 = 440.;

/// How far back a search goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    #[default]
    All,
    Today,
    Week,
    Month,
    Year,
}
impl Span {
    const EACH: [(Self, &str, u32); 5] = [
        (Self::All, "Hepsi", 0),
        (Self::Today, "Bugün", 1),
        (Self::Week, "7 gün", 7),
        (Self::Month, "30 gün", 30),
        (Self::Year, "1 yıl", 365),
    ];
    /// The moment it begins. Zero is the first commit.
    fn since(self, now: i64) -> i64 {
        let days = Self::EACH.iter().find(|(span, ..)| *span == self);
        match days.map_or(0, |(.., days)| *days) {
            0 => 0,
            days => time::since(now, days),
        }
    }
}
/// What somebody does with the search.
#[derive(Clone, Debug)]
pub enum Seek {
    Words(String),
    Author(String),
    Path(String),
    Branch(String),
    Since(Span),
    /// Shows the fields behind the button, or puts them away.
    Fields,
    /// Every commit again.
    Clear,
    /// Looks for what is typed, or once more after a failure.
    Go,
}
impl From<Seek> for Msg {
    fn from(seek: Seek) -> Self {
        Call::Seek(seek).into()
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Unread,
    Reads,
    Read,
    Failed(String),
}
/// What is looked for, and how far that is.
#[derive(Default)]
pub(super) struct Hunt {
    typed: Query,
    /// The list is about this.
    pub asked: Query,
    span: Span,
    fields: bool,
    stage: Stage,
    /// Older commits were not looked at.
    cut: bool,
}
impl Hunt {
    pub fn begins(&mut self) {
        self.stage = Stage::Reads
    }
    pub fn ends(&mut self, cut: bool) {
        (self.stage, self.cut) = (Stage::Read, cut)
    }
    pub fn fails(&mut self, why: String) {
        self.stage = Stage::Failed(why)
    }
    /// Notes what was typed. True when the list has to be read again.
    fn takes(&mut self, seek: Seek, now: i64) -> bool {
        match seek {
            Seek::Words(words) => self.typed.words = words,
            Seek::Author(name) => self.typed.author = name,
            Seek::Path(path) => self.typed.path = path,
            Seek::Branch(name) => self.typed.branch = name,
            Seek::Fields => self.fields = !self.fields,
            Seek::Since(span) => {
                (self.span, self.typed.since) = (span, span.since(now));
                return true;
            }
            Seek::Clear => {
                (self.typed, self.span) = Default::default();
                return true;
            }
            Seek::Go => return true,
        }
        false
    }
}

impl App {
    pub(super) fn seek(&mut self, seek: Seek) -> Task<Msg> {
        let Some(dir) = self.git_place() else {
            return Task::none();
        };
        let Some(repo) = self.at_hand(&dir) else {
            return Task::none();
        };
        if !repo.hunt.takes(seek, time::now()) {
            return Task::none();
        }
        repo.hunt.asked = repo.hunt.typed.clone();
        repo.past.clear();
        repo.past_ends = false;
        repo.turn(Side::Nothing);
        repo.offset = 0.;
        Task::batch([self.list_top(), self.read_past(dir, 0)])
    }
    pub(super) fn read_past(&mut self, dir: PathBuf, skip: u32) -> Task<Msg> {
        if super::there::is_far(&dir) {
            return self.far_past(skip);
        }
        let Some(repo) = self.at_hand(&dir) else {
            return Task::none();
        };
        repo.hunt.begins();
        let (at, sent) = (dir.clone(), repo.hunt.asked.clone());
        let query = sent.clone();
        blocking(
            move || log::search(&dir, &query, skip as usize, PAST as usize),
            move |found| Call::Past(at.clone(), skip, sent.clone(), found).into(),
        )
    }
    pub(super) fn past_came(
        &mut self,
        dir: &Path,
        skip: u32,
        (query, found): (&Query, Result<Found, String>),
    ) -> Task<Msg> {
        let wide = self.git_wide() && self.git_place().as_deref() == Some(dir);
        // Something else is looked for by now.
        let Some(repo) = self.at(dir).filter(|r| r.hunt.asked == *query) else {
            return Task::none();
        };
        let found = match found {
            Ok(found) => found,
            Err(why) if repo.past.is_empty() => {
                repo.hunt.fails(why);
                return Task::none();
            }
            // What is there stays.
            Err(why) => {
                repo.hunt.ends(false);
                return self.toast(Toast::error(why));
            }
        };
        repo.hunt.ends(found.cut);
        super::look::keep_past(repo, skip as usize, found.commits, !found.more);
        let clean = repo.pane == Pane::Changes && repo.changes().is_empty();
        let first = repo.first();
        let first = first.filter(|_| wide && (clean || repo.pane == Pane::Past));
        first.map_or_else(Task::none, |side| self.shows(side))
    }

    /// The history. `room` is the width of the list.
    pub(super) fn past<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        if repo.bare {
            return hollow(
                "commit",
                "Liste çıktı olarak geldi.",
                "Commit’lerin içini görmek için o bilgisayardaki Huddlemux’u güncelle.",
                c,
            );
        }
        let list = match repo.past.is_empty() {
            true => self.no_past(&repo.hunt, c),
            false => self.commits(repo, room, c),
        };
        column![bar(&repo.hunt, c), line(c), space().height(4), list].into()
    }
    /// Why there is nothing in the list.
    fn no_past<'a>(&'a self, hunt: &'a Hunt, c: Ink) -> El<'a> {
        match &hunt.stage {
            Stage::Unread | Stage::Reads => hollow("clock", "Okunuyor…", "", c),
            Stage::Failed(why) => {
                let again = press("Yeniden dene", Look::Outline, Some(Seek::Go.into()));
                empty("warn", why, "", Some(again), c)
            }
            Stage::Read if hunt.asked.empty() => hollow("commit", "Henüz commit yok.", "", c),
            Stage::Read => {
                let more = match hunt.cut {
                    true => "Geçmiş çok uzun, en eski commit’lere bakılmadı.",
                    false => "Başka bir kelime dene ya da filtreleri temizle.",
                };
                let clear = press("Temizle", Look::Outline, Some(Seek::Clear.into()));
                empty("search", "Commit bulunamadı.", more, Some(clear), c)
            }
        }
    }
    /// The rows of the commits. The last one leads to older ones.
    pub(super) fn commits<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        let now = time::now();
        let tops = repo.past_tops(room);
        rows::rows(&tops, repo.offset, self.height, |i| {
            match repo.past.get(i) {
                Some(entry) => commit(repo, entry, now, long(&entry.subject, room), c),
                None => older(repo.hunt.stage == Stage::Reads, c),
            }
        })
    }
}
impl Repo {
    /// Where each commit stands in a list of this width.
    pub(super) fn past_tops(&self, room: f32) -> Vec<f32> {
        let rows = self.past.iter().map(|e| height(long(&e.subject, room)));
        let more = (!self.past_ends).then_some(ROW);
        tops(rows.chain(more))
    }
    /// The commits stand in the list: in the history, or below the word that nothing changed.
    pub(super) fn lists_past(&self) -> bool {
        self.pane == Pane::Past || self.pane == Pane::Changes && self.changes().is_empty()
    }
}

/// One field for everything, and more exact ones behind the button beside it.
fn bar<'a>(hunt: &'a Hunt, c: Ink) -> El<'a> {
    let words = field("Kelime, yazar, tarih, dosya, kimlik", &hunt.typed.words)
        .on_input(|s| Seek::Words(s).into())
        .on_submit(Seek::Go.into())
        .size(13);
    let set = Query {
        words: String::new(),
        ..hunt.typed.clone()
    };
    let any = hunt.typed != Query::default() || !hunt.asked.empty();
    let clear = any.then(|| tool("close", "Aramayı temizle", Seek::Clear.into(), c));
    let hint = if set.empty() {
        "Yazar, dosya, dal ve tarihe göre süz"
    } else {
        "Filtre açık. Yazar, dosya, dal ve tarihe göre süz"
    };
    let on = hunt.fields || !set.empty();
    let more = toggle("filter", hint, Seek::Fields.into(), on, c);
    let top = row![container(searching(words, c)).width(Fill), clear, more];
    let fields = hunt.fields.then(|| fields(hunt, c));
    let cut = (hunt.cut && hunt.stage == Stage::Read && !hunt.asked.empty())
        .then(|| small("Geçmiş çok uzun, en eski commit’lere bakılmadı.", c.muted));
    let all = Column::new()
        .push(top.spacing(4).align_y(Center))
        .push(fields)
        .push(cut)
        .spacing(8);
    container(all).padding([8, 10]).into()
}
fn fields<'a>(hunt: &'a Hunt, c: Ink) -> El<'a> {
    let one = |title: &'a str, hint: &'a str, value: &str, to: fn(String) -> Seek| {
        let input = field(hint, value)
            .on_input(move |s| to(s).into())
            .on_submit(Seek::Go.into())
            .size(13)
            .padding([6, 9]);
        let title = container(small(title, c.muted)).width(48);
        row![title, input].spacing(8).align_y(Center)
    };
    let days = Span::EACH.map(|(span, title, _)| (title, span == hunt.span, Seek::Since(span)));
    let days = days.map(|(title, on, seek)| (title, on, Msg::from(seek)));
    let go = press("Ara", Look::Outline, Some(Seek::Go.into()));
    let typed = &hunt.typed;
    column![
        one("Yazar", "Adı veya e-postası", &typed.author, Seek::Author),
        one("Dosya", "Dosya veya klasör adı", &typed.path, Seek::Path),
        one("Dal", "Açık olan dal", &typed.branch, Seek::Branch),
        pills(days, c),
        container(go).align_right(Fill)
    ]
    .spacing(6)
    .into()
}

/// `two`: its subject has two lines.
pub(super) fn commit<'a>(repo: &Repo, entry: &'a Entry, now: i64, two: bool, c: Ink) -> El<'a> {
    let on = matches!(&repo.side, Side::Commit(id) if *id == entry.id);
    let sign = if entry.unsent {
        let sign = glyph("push", c.gold, 14.);
        tip(sign, "Henüz gönderilmedi", tooltip::Position::Bottom)
    } else {
        glyph("commit", c.muted, 14.)
    };
    // Where the branch left the main one.
    let main = repo.whole().filter(|whole| whole.base == entry.id);
    let main = main.map(|whole| {
        let name = badge(cut(&clean(&whole.main), 18), c.muted);
        tip(name, "Bu dal buradan ayrıldı", tooltip::Position::Bottom)
    });
    let subject: El = match two {
        // The tooltip has what does not fit into two lines either.
        true => container(
            crate::lang::own(&entry.subject)
                .size(13)
                .line_height(iced::Pixels(17.))
                .color(c.fg)
                .wrapping(text::Wrapping::WordOrGlyph),
        )
        .width(Fill)
        .max_height(34)
        .clip(true)
        .into(),
        false => fit::own(&entry.subject)
            .size(13.)
            .color(c.fg)
            .width(Fill)
            .into(),
    };
    let words = row![sign, subject, main, small(when(entry.at, now), c.muted)];
    let msg = Msg::from(Call::Commit(entry.id.clone()));
    let face = button(words.spacing(9).align_y(Center).height(Fill))
        .width(Fill)
        .height(height(two))
        .padding([0, 10])
        .style(move |t, s| control(t, s, on))
        .on_press(msg.clone());
    let made = format!("{}, {}", entry.author, time::told(entry.at, now));
    let whole = crate::view::small_style(crate::lang::own(&entry.subject)).color(c.fg);
    let card = container(column![whole, small(made, c.muted)].spacing(4)).max_width(TIP);
    let face = focusable(face.into(), msg);
    tip_card(face, card, tooltip::Position::Bottom)
}
fn older<'a>(reads: bool, c: Ink) -> El<'a> {
    let title = if reads { "Okunuyor…" } else { "Daha eskiler" };
    let msg = Msg::from(Call::Older);
    let face = button(container(small(title, c.fg)).center(Fill))
        .width(Fill)
        .height(ROW)
        .padding(0)
        .style(|t, s| control(t, s, false))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
/// A quiet title over the commits of a clean tree.
pub(super) fn latest<'a>(c: Ink) -> El<'a> {
    let words = text("Son commit’ler")
        .size(12)
        .font(weight(Weight::Medium))
        .color(c.muted);
    container(words)
        .padding(Padding::ZERO.left(18).top(10).bottom(6))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_waits_for_enter_and_a_date_is_looked_for_at_once() {
        let now = 1_800_000_000;
        let mut hunt = Hunt::default();
        assert!(!hunt.takes(Seek::Words("düğme".into()), now));
        assert!(!hunt.takes(Seek::Fields, now) && hunt.fields);
        assert!(hunt.takes(Seek::Since(Span::Week), now));
        assert!(hunt.typed.since > now - 8 * time::DAY && hunt.typed.since < now);
        assert!(hunt.takes(Seek::Go, now));
        assert!(hunt.takes(Seek::Clear, now));
        assert!(hunt.typed.empty() && hunt.span == Span::All && hunt.fields);
        assert_eq!(Span::All.since(now), 0);
    }
}
