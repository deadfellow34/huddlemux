//! The right side: what changed in a file or in a commit, or what Git printed.
use super::{Call, Pane, Repo, Side, check, order, run::Last, split, whole};
use crate::lang::text;
use crate::{
    along::Board,
    app::{App, Msg},
    diff::{self, File, Kind},
    fit::fit,
    kit::{badge, scroll, scroll_both, tip},
    layer::focusable,
    navigation::{toggle, tool},
    theme::{Ink, control, surface, weight},
    view::{El, glyph, icon, line, small},
};
use huddlemux_core::{
    git::{
        log,
        status::{self, Change, Status},
        tear::{self, Tear},
    },
    model::clean,
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{button, column, container, operation, row, scrollable, space, tooltip},
};
use std::{collections::HashSet, fmt::Write as _, path::Path};

/// Lines of a file that are drawn at first.
pub const LINES: u32 = 1500;
/// Height of the bar over each side.
pub const HEAD: f32 = 44.;
pub(crate) const LIST: &str = "git-sheet";

/// Scrolls the side to this place.
pub fn to(y: f32) -> Task<Msg> {
    operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0., y })
}
/// Text between fences that nothing in it can close.
pub fn fenced(language: &str, text: &str) -> String {
    let (mut longest, mut run) = (0, 0);
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run)
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{language}\n{}\n{fence}", text.trim_end())
}
/// One block of a file for a message, with the place it is at.
pub fn quote(file: &File, path: &str, block: usize) -> Option<String> {
    let hunk = file.hunks.get(block)?;
    let first = hunk.runs.iter().find(|r| r.kind != Kind::Same)?;
    let mut lines = String::new();
    for run in &hunk.runs {
        let sign = match run.kind {
            Kind::Same | Kind::Either => ' ',
            Kind::Added => '+',
            Kind::Removed => '-',
        };
        for line in run.text.split('\n') {
            let _ = writeln!(lines, "{sign}{line}");
        }
    }
    let place = format!("{path}:{}", first.new.max(1));
    Some(format!("`{place}`\n{}\n", fenced("diff", &lines)))
}

/// A patch that was read for the right side.
#[derive(Debug, Default)]
pub struct Sheet {
    pub files: Vec<File>,
    /// Stands above the files, or in place of them.
    pub words: String,
    /// Some files are missing at the end.
    pub(super) cut: bool,
    /// What is known about the file when it has a conflict.
    pub(super) tear: Option<Tear>,
    /// Stands for the lines of a file whose blocks can be ticked.
    pub(super) mark: Option<u64>,
    /// Why more of its lines, which were wanted, are not there.
    pub(super) tight: Option<&'static str>,
}
impl Sheet {
    pub fn file(dir: &Path, change: &Change) -> Result<Self, String> {
        // Looked at before the lines are read. If somebody writes to the file
        // in between, a choice is refused and does not hit what nobody saw.
        let torn = change.kind == status::Kind::Conflict;
        let tear = torn.then(|| tear::look(dir, &change.path)).transpose()?;
        let text = status::file_diff(dir, change)?;
        if !text.starts_with("diff --git ") {
            return Ok(Self {
                words: text,
                tear,
                ..Self::default()
            });
        }
        let mut files = diff::read(&text).0;
        // The patch may write the name with escapes.
        if let [file] = &mut files[..] {
            file.path = change.path.clone();
            if let Some(tear) = &tear {
                file.tear(Some(&tear.places))
            }
            file.prepare(LINES)
        }
        Ok(Self {
            mark: split::mark(change, &files, &text),
            files,
            tear,
            ..Self::default()
        })
    }
    /// Everything that is not committed and that somebody would read.
    pub fn all(status: &Status) -> Result<Self, String> {
        let (patch, cut) = status::uncommitted(status)?;
        Ok(Self::together(&patch, cut, &status.changes))
    }
    pub(super) fn together(patch: &str, cut: bool, changes: &[Change]) -> Self {
        let mut files = diff::read(patch).0;
        order::arrange(&mut files, changes);
        let torn = changes.iter().filter(|c| c.kind == status::Kind::Conflict);
        let torn: HashSet<_> = torn.map(|c| c.path.as_str()).collect();
        for file in &mut files {
            if torn.contains(file.path.as_str()) {
                file.tear(None)
            }
            file.prepare(LINES / 4)
        }
        Self {
            files,
            cut,
            ..Self::default()
        }
    }
    pub fn commit(dir: &Path, id: &str) -> Result<Self, String> {
        let shown = log::show(dir, id)?;
        let files = diff::read(&shown.patch).0;
        for file in &files {
            file.prepare(LINES / 4)
        }
        Ok(Self {
            files,
            words: shown.body,
            cut: shown.cut,
            ..Self::default()
        })
    }
}

/// A small sign that acts on one block of a file.
pub(crate) fn mini<'a>(sign: &str, hint: &'static str, msg: impl Into<Msg>, c: Ink) -> El<'a> {
    let msg = msg.into();
    let face = button(container(glyph(sign, c.muted, 14.)).center(diff::BAR))
        .padding(0)
        .style(|t, s| control(t, s, false))
        .on_press(msg.clone());
    tip(focusable(face.into(), msg), hint, tooltip::Position::Top)
}
/// The same for what goes into a message. Its sign alone would look like a
/// remark on the lines.
pub(crate) fn quoting<'a>(msg: impl Into<Msg>, c: Ink) -> El<'a> {
    let msg = msg.into();
    let words = small("Mesaja ekle", c.muted);
    let words = row![glyph("quote", c.muted, 14.), words].spacing(6);
    let face = button(container(words.align_y(Center)).center_y(Fill))
        .height(diff::BAR)
        .padding([0, 7])
        .style(|t, s| control(t, s, false))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
/// And for a file whose only block has no bar for such a button.
pub(crate) fn quotes<'a>(file: &File, msg: Msg, c: Ink) -> Option<El<'a>> {
    let own = file.bare() && file.changes(0);
    own.then(|| tool("quote", "Farkı mesaja ekle", msg, c))
}
/// Files below each other, each only as far as its first lines.
pub(super) fn brief<'a, 'b>(room: f32, wrap: bool) -> diff::Look<'a, 'b> {
    diff::Look {
        wrap,
        shown: LINES / 4,
        ..diff::Look::new(room - 28.)
    }
}
/// Words in the middle of an empty side.
pub fn hollow<'a>(sign: &str, title: impl Into<String>, more: impl Into<String>, c: Ink) -> El<'a> {
    let more: String = more.into();
    let more = (!more.is_empty()).then(|| {
        text(more)
            .size(13)
            .line_height(1.5)
            .color(c.muted)
            .center()
            .width(Fill)
    });
    let title = text(title.into())
        .size(14)
        .line_height(1.45)
        .color(c.fg)
        .center()
        .width(Fill);
    let words = column![glyph(sign, c.muted, 22.), title, more];
    container(words.spacing(7).align_x(Center).max_width(400))
        .center(Fill)
        .padding(20)
        .into()
}
/// The title in the bar over the side.
pub(crate) fn title<'a>(words: impl Into<String>, c: Ink) -> El<'a> {
    fit(words)
        .size(13.5)
        .font(weight(Weight::Semibold))
        .color(c.fg)
        .width(Fill)
        .into()
}

impl App {
    /// `room` is the width of the side.
    pub(super) fn git_side<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        let body = match &repo.side {
            Side::Output => match &repo.last {
                Some(last) => output(last, c),
                None => space().into(),
            },
            Side::Check => check::page(repo, c),
            // An answer of another chat of this folder is not shown here.
            Side::Report(id) if *id == self.current().id => return self.report(room, c),
            Side::Nothing | Side::Report(_) => {
                return match repo.changes() {
                    [] if repo.pane == Pane::Changes => space().into(),
                    _ => hollow(
                        "diff",
                        "Bir dosya seç.",
                        "Neyin değiştiği burada görünür.",
                        c,
                    ),
                };
            }
            Side::All | Side::File(_) | Side::Commit(_) | Side::Part(_) => match &repo.sheet {
                None => hollow("clock", "Okunuyor…", "", c),
                Some(Err(e)) => hollow("info", e, "", c),
                Some(Ok(sheet)) => {
                    let blank = sheet.files.is_empty() && !sheet.cut && repo.side == Side::All;
                    if let Some(own) = blank.then(|| self.own_instead(repo, c)).flatten() {
                        return column![self.side_head(repo, room, c), line(c), own].into();
                    }
                    let cards = !matches!(repo.side, Side::File(_) | Side::Part(_));
                    let own = if cards { brief(room, false).room } else { room };
                    let split = self.splits(&sheet.files, own);
                    let look = (room, self.current().wrap, split);
                    patch(repo, sheet, look, self.board(c), c)
                }
            },
        };
        let over = [
            self.trail(repo, c),
            self.decision(repo, c),
            self.found_there(repo, c),
        ];
        let mut side = column![self.side_head(repo, room, c), line(c)];
        for words in over.into_iter().flatten() {
            side = side.push(words).push(line(c))
        }
        side.push(body).into()
    }
    /// The switch for long lines, where there is one. Cards leave less room
    /// than a page does.
    pub(crate) fn wraps(
        &self,
        files: &[File],
        (room, cards): (f32, bool),
        c: Ink,
    ) -> Option<El<'_>> {
        let on = self.current().wrap;
        let room = if cards { brief(room, on).room } else { room };
        // Two columns always break them.
        let long = !self.splits(files, room) && files.iter().any(|file| file.too_long(room));
        let long = long.then(|| toggle("wrap", "Uzun satırları böl", Msg::Wrap, on, c));
        let split = self.split_choice(files, room, c);
        let any = long.is_some() || split.is_some();
        any.then(|| row![long, split].spacing(8).align_y(Center).into())
    }
    fn side_head<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        let wide = self.git_wide();
        let mut bar = row![].spacing(8).align_y(Center).height(HEAD);
        if !wide {
            bar = bar.push(tool("back", "Listeye dön (Esc)", Call::Close.into(), c))
        }
        // The last button brings its own room at the end.
        let mut end = 6.;
        match &repo.side {
            Side::File(path) => {
                let change = repo.change(path);
                let name = diff::name(&clean(path), c);
                bar = bar.push(container(name).width(Fill).clip(true));
                if let Some(change) = change {
                    let (words, tone) = match change.from.as_str() {
                        "" => super::list::kind(change.kind, c),
                        from => (format!("Eski adı {}", clean(from)), c.muted),
                    };
                    bar = bar.push(container(fit(words).size(12.).color(tone)).max_width(220));
                    if repo.settled(change) {
                        let (added, removed) = (change.added, change.removed);
                        bar = bar.push(diff::counts(added.unwrap_or(0), removed.unwrap_or(0), c))
                    }
                }
                if let Some(Ok(sheet)) = &repo.sheet {
                    bar = bar.push(self.wraps(&sheet.files, (room, false), c));
                    let only = sheet.files.first().filter(|file| file.bare());
                    let undo = change.is_some_and(|c| repo.undoes(c)) && only.is_some();
                    let undo = undo.then(|| tool("undo", "Farkı geri al", Call::Undo(0).into(), c));
                    let quote = only.and_then(|file| quotes(file, Call::Quote(0).into(), c));
                    bar = bar.push(undo).push(quote)
                }
                let able = !repo.far || self.far_able();
                if change.is_some() && able && !repo.halted() {
                    let throw = Call::Throw(Some(path.clone())).into();
                    bar = bar.push(tool("trash", super::throw::TITLE, throw, c))
                }
                let gone = change.is_none_or(|c| c.kind == status::Kind::Deleted);
                let file = match &repo.status {
                    _ if gone => None,
                    // The editor finds it from the folder of the project.
                    _ if repo.far => repo.inside(path).map(Into::into),
                    status => status.as_ref().map(|s| s.root.join(path)),
                };
                if let Some(file) = file {
                    let first = match &repo.sheet {
                        Some(Ok(sheet)) => sheet.files.first().and_then(File::first),
                        _ => None,
                    };
                    let file = file.display().to_string();
                    bar = bar.push(crate::open::file_button(&file, first, c))
                } else {
                    end = 14.
                }
            }
            Side::All => {
                bar = bar.push(title("Tüm farklar", c));
                if let Some(Ok(sheet)) = &repo.sheet {
                    let sum = |of: fn(&File) -> u32| sheet.files.iter().map(of).sum();
                    bar = bar
                        .push(diff::counts(sum(|f| f.added), sum(|f| f.removed), c))
                        .push(self.wraps(&sheet.files, (room, true), c))
                }
                end = 14.
            }
            Side::Part(path) => {
                let (head, button) = whole::part_head(self, repo, path, (bar, room), c);
                bar = head;
                if !button {
                    end = 14.
                }
            }
            Side::Commit(id) => {
                // Its words stand below, whole.
                let last = repo.status.as_ref().is_some_and(|s| s.oid == *id);
                bar = bar.push(title(if last { "Son commit" } else { "Commit" }, c));
                if let Some(Ok(sheet)) = &repo.sheet {
                    let sum = |of: fn(&File) -> u32| sheet.files.iter().map(of).sum();
                    bar = bar
                        .push(diff::counts(sum(|f| f.added), sum(|f| f.removed), c))
                        .push(self.wraps(&sheet.files, (room, true), c))
                }
                let short = id.get(..8).unwrap_or(id).to_owned();
                let copy = crate::sidebar::act::Act::Copy("Commit kimliği", id.clone());
                let face = button(
                    text(short)
                        .size(12)
                        .font(crate::theme::mono())
                        .color(c.muted),
                )
                .padding([5, 7])
                .style(|t, s| control(t, s, false))
                .on_press(copy.into());
                bar = bar.push(tip(
                    face,
                    "Commit kimliğini kopyala",
                    tooltip::Position::Bottom,
                ))
            }
            Side::Output | Side::Check => {
                let (sign, words) = match repo.side {
                    Side::Output => ("shell", "Git çıktısı"),
                    _ if repo.checked == Pane::Whole => ("shield", "Yerel denetim: tüm dal"),
                    _ => ("shield", "Yerel denetim"),
                };
                // A narrow page has the way back at its start.
                let close = wide.then(|| tool("close", "Kapat", Call::Close.into(), c));
                bar = bar
                    .push(icon(sign, c.muted))
                    .push(title(words, c))
                    .push(close)
            }
            Side::Report(_) | Side::Nothing => {}
        }
        let notes = self.notes_way(c);
        if notes.is_some() {
            end = 14.
        }
        let start = if wide { 14. } else { 6. };
        container(bar.push(notes))
            .padding(Padding::ZERO.left(start).right(end))
            .into()
    }
}
fn patch<'a>(
    repo: &'a Repo,
    sheet: &'a Sheet,
    (room, wrap, split): (f32, bool, bool),
    board: Board<'a>,
    c: Ink,
) -> El<'a> {
    let Some(file) = sheet.files.first() else {
        let (title, more) = match sheet.words.as_str() {
            "" => missing(repo, sheet),
            status::SAME => (repo.stands().unwrap_or_else(|| status::SAME.into()), ""),
            words => (words.into(), ""),
        };
        return hollow("info", title, more, c);
    };
    // The assistant looks from the folder of the chat.
    let notes = |file: &File, page: &diff::Page| {
        let wide = matches!(repo.side, Side::File(_) | Side::Part(_));
        let room = if wide { room } else { brief(room, wrap).room };
        Some(board.between(&repo.called(&file.path), page, room))
    };
    let notes = Some(&notes as diff::Notes<'a, '_>);
    let brief = diff::Look {
        notes,
        ..brief(room, wrap)
    };
    let undo = match &repo.side {
        Side::File(path) => repo.change(path).is_some_and(|c| repo.undoes(c)),
        Side::Part(_) => false,
        Side::All => return together(repo, sheet, brief.split(split), c),
        _ => return past(repo, sheet, brief.split(split), c),
    };
    let tools = |block: usize| -> El<'a> {
        let undo = undo.then(|| mini("undo", "Bu bloğu geri al", Call::Undo(block), c));
        row![
            repo.block_box(block, c),
            quoting(Call::Quote(block), c),
            undo
        ]
        .into()
    };
    let versions = |part: diff::Part, name: &str| repo.version(part, name);
    let wider = |block: usize| Call::Wider(block).into();
    let look = diff::Look {
        wrap,
        shown: repo.shown,
        mark: repo.target,
        tools: Some(&tools),
        versions: Some(&versions),
        wider: repo.widens().then_some(&wider),
        notes,
        ..diff::Look::new(room)
    };
    pages(file, look.split(split), Some(Call::More.into()), c)
}
/// One file, and maybe a way to its other lines when it is long.
pub(crate) fn pages<'a>(
    file: &File,
    look: diff::Look<'a, '_>,
    more: Option<Msg>,
    c: Ink,
) -> El<'a> {
    let left = file.lines().saturating_sub(look.shown);
    let more = (left > 0).then(|| -> El<'a> {
        let Some(more) = more else {
            let words = format!("{left} satır daha var. Tamamı için dosyayı düzenleyicide aç.");
            return container(small(words, c.muted)).padding([8, 14]).into();
        };
        let face = button(text(format!("Kalan {left} satırı göster")).size(13))
            .padding([7, 12])
            .style(|t, s| control(t, s, false))
            .on_press(more);
        container(face).padding([6, 8]).into()
    });
    let lines = column![diff::body(file, look, c), more].padding(Padding::ZERO.bottom(12));
    let page = if look.wrap {
        scroll(lines)
    } else {
        scroll_both(lines)
    };
    page.id(LIST).width(Fill).height(Fill).into()
}
/// Why there are no lines, and what helps.
fn missing(repo: &Repo, sheet: &Sheet) -> (String, &'static str) {
    let (title, more) = match &repo.side {
        Side::All if sheet.cut => ("Farklar çok uzun.", "Dosyaları soldan tek tek aç."),
        Side::All => (
            "Okunacak bir fark yok.",
            "PDF ve ikili dosyaların içeriği burada gösterilmez.",
        ),
        Side::File(path) if repo.change(path).is_some_and(Change::is_new) => (
            "Yeni dosya, içeriği gelmedi.",
            "Görmek için o bilgisayardaki Huddlemux’u güncelle.",
        ),
        Side::File(_) => ("Bu dosyanın farkı gelmedi.", ""),
        _ if sheet.cut => ("Bu commit çok büyük, farkı burada gösterilemiyor.", ""),
        _ => ("Bu commit hiçbir dosyayı değiştirmiyor.", ""),
    };
    (title.into(), more)
}
/// All files that somebody would read, below each other. A name leads to its
/// file alone, where a block can be taken back.
fn together<'a>(repo: &Repo, sheet: &'a Sheet, look: diff::Look<'a, '_>, c: Ink) -> El<'a> {
    let known: HashSet<_> = repo.changes().iter().map(|c| c.path.as_str()).collect();
    let leads = |path: &str| {
        let there = known.contains(path);
        there.then(|| Msg::from(Call::Open(path.to_owned())))
    };
    let look = diff::Look {
        leads: Some(&leads),
        ..look
    };
    // As many files as fit into the lines that are drawn. A card is no more
    // than its first lines, and its frame costs something as well.
    let mut room = repo.shown;
    let fits = |file: &&File| {
        let cost = file.lines().min(look.shown) + 10;
        let fits = room > 0;
        room = room.saturating_sub(cost);
        fits
    };
    let drawn = sheet.files.iter().take_while(fits).count();
    let left = sheet.files.len() - drawn;
    let files = diff::cards_in(&sheet.files[..drawn], look, false, c);
    let more = (left > 0).then(|| {
        let face = button(text(format!("Kalan {left} dosyayı göster")).size(13))
            .padding([7, 12])
            .style(|t, s| control(t, s, false))
            .on_press(Call::More.into());
        El::from(face)
    });
    let read: HashSet<_> = sheet.files.iter().map(|f| f.path.as_str()).collect();
    let lost = repo.changes().iter().filter(|c| order::reads(c));
    let lost = lost.filter(|c| !read.contains(c.path.as_str())).count();
    let lost = match lost {
        _ if left > 0 => None,
        0 if sheet.cut => Some("Farkların tamamı sığmadı. Kalan dosyaları soldan aç.".into()),
        0 => None,
        n => Some(format!(
            "{n} dosyanın farkı burada yok. Görmek için soldan aç."
        )),
    };
    let page = column![files, more, lost.map(|words| small(words, c.muted))]
        .spacing(12)
        .padding([12, 14])
        .width(Fill);
    scroll(page).id(LIST).width(Fill).height(Fill).into()
}
/// The words and the files of a commit.
fn past<'a>(repo: &'a Repo, sheet: &'a Sheet, look: diff::Look<'a, '_>, c: Ink) -> El<'a> {
    let entry = match &repo.side {
        Side::Commit(id) => repo.entry(id),
        _ => None,
    };
    let about = entry.map(|e| {
        let made = format!("{}, {}", e.author, time::told(e.at, time::now()));
        row![
            small(made, c.muted),
            e.unsent.then(|| badge("Gönderilmedi", c.gold)),
            e.merge.then(|| badge("Birleştirme", c.muted))
        ]
        .spacing(10)
        .align_y(Center)
    });
    // Nothing cuts it here, however long it is.
    let subject = entry.map(|e| {
        crate::lang::own(&e.subject)
            .size(15)
            .line_height(1.4)
            .font(weight(Weight::Semibold))
            .color(c.fg)
            .wrapping(text::Wrapping::WordOrGlyph)
            .width(Fill)
    });
    let about = column![subject, about].spacing(5);
    let words = (!sheet.words.is_empty()).then(|| {
        text(&sheet.words)
            .size(13.5)
            .line_height(1.5)
            .color(c.fg)
            .wrapping(text::Wrapping::WordOrGlyph)
    });
    let cut = sheet.cut.then(|| {
        small(
            "Fark 2 MiB sınırını aşıyor. Kalan dosyalar burada gösterilmiyor.",
            c.muted,
        )
    });
    let files = diff::cards_in(&sheet.files, look, false, c);
    let page = column![about, words, files, cut]
        .spacing(12)
        .padding([12, 14])
        .width(Fill);
    scroll(page).id(LIST).width(Fill).height(Fill).into()
}
fn output<'a>(last: &Last, c: Ink) -> El<'a> {
    let print = iced_selection::text(last.output.trim_end().to_owned())
        .size(12.5)
        .line_height(1.5)
        .font(crate::theme::mono())
        .style(crate::kit::ink(c.fg))
        .wrapping(text::Wrapping::WordOrGlyph);
    let page = scroll(container(print).padding([12, 16]).width(Fill))
        .width(Fill)
        .height(Fill)
        .anchor_bottom();
    container(page)
        .height(Fill)
        .style(move |_| surface(c.sunken, Color::TRANSPARENT, 0.))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_goes_into_a_message_with_its_place() {
        let patch = "diff --git a/a.md b/a.md\n--- a/a.md\n+++ b/a.md\n@@ -1,3 +1,3 @@\n bir\n-iki\n+```\n üç\n@@ -9 +9,2 @@ son\n dokuz\n+on\n";
        let file = diff::read(patch).0.remove(0);
        // A fence in the block does not end the block.
        assert_eq!(
            quote(&file, "yan/a.md", 0).unwrap(),
            "`yan/a.md:2`\n````diff\n bir\n-iki\n+```\n üç\n````\n"
        );
        assert_eq!(
            quote(&file, "a.md", 1).unwrap(),
            "`a.md:10`\n```diff\n dokuz\n+on\n```\n"
        );
        assert_eq!(quote(&file, "a.md", 2), None);
    }
}
