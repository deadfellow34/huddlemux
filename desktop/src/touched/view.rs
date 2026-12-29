//! The card under an answer with the files that its turn left different, and the
//! window with their lines.
use super::{Act, At, Lines, Touched, back::folder, counted};
use crate::lang::text;
use crate::{
    along::Board,
    app::{App, Doc, Msg},
    diff::{self, File},
    fit::fit,
    git::{
        BUSY,
        list::{self, ROW, rows},
        sheet::{self, HEAD, hollow, pages, quotes, quoting},
        view::{WIDE, edge},
        width::list_width,
    },
    header::{HEADER_H, flag},
    kit::{Look, fold, press, tip},
    layer::focusable,
    navigation::tool,
    theme::{Ink, control, surface, weight},
    view::{El, glyph, line, small},
};
use huddlemux_core::{
    git::{
        snapshot::{FileChange, Kind},
        status,
    },
    model::clean,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, row, space, tooltip},
};

/// Rows of the card at first, and at most. The window lists every file.
const FEW: usize = 5;
const MOST: usize = 200;
/// From this width on the card has room for words on every button.
const ROOMY: f32 = 560.;
/// The most that the state of a file takes beside its place.
const STATE: f32 = 200.;
const LIST: &str = "turn-files";
const BEHIND: &str = "Tek tek görmek ve geri almak için uzak bilgisayarda Huddlemux’u güncelle";

/// The Git page has the words and signs for a kind of change.
fn like(kind: Kind) -> status::Kind {
    match kind {
        Kind::Created => status::Kind::Added,
        Kind::Modified => status::Kind::Modified,
        Kind::Deleted => status::Kind::Deleted,
        Kind::Renamed => status::Kind::Renamed,
    }
}
/// How many files and lines of a turn are still different, in words.
fn summary(t: &Touched, c: Ink) -> (String, Color, (u32, u32), Option<String>) {
    let still = t.still().count();
    let back = t.files.len() - still;
    let gone = format!("{back} dosya geri alındı");
    if still == 0 {
        return (gone, c.muted, (0, 0), None);
    }
    let gone = (back > 0).then_some(gone);
    let numbers = counted(t.still());
    (format!("{still} dosya değişti"), c.fg, numbers, gone)
}
/// What there is to say about a file beside its numbers.
fn state(t: &Touched, f: &FileChange, c: Ink) -> Option<(String, Color)> {
    if t.back.contains(&f.path) {
        return Some(("Geri alındı".into(), c.muted));
    }
    let bare = f.added.is_none() && f.removed.is_none();
    match (f.kind, &f.from) {
        (Kind::Renamed, Some(from)) => {
            // The folder is only told when it is another one.
            let from = match folder(from) == folder(&f.path) {
                true => from.rsplit('/').next().unwrap_or(from),
                false => from,
            };
            Some((format!("Eski adı {}", clean(from)), c.muted))
        }
        // Without numbers the row would say nothing.
        (Kind::Modified, _) if bare && picture(&f.path) => Some(("Görsel değişti".into(), c.muted)),
        (Kind::Modified, _) if bare => Some(("Değişti".into(), c.muted)),
        (Kind::Modified, _) => None,
        (kind, _) => Some(list::kind(like(kind), c)),
    }
}
fn picture(path: &str) -> bool {
    let end = path
        .rsplit_once('.')
        .map_or("", |(_, end)| end)
        .to_lowercase();
    matches!(
        end.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "ico" | "tif" | "tiff"
    )
}
/// The rows of the closed card, in the order of all files. What was deleted is always
/// among them, since that is what one wants to see first.
fn few(t: &Touched, room: usize) -> Vec<usize> {
    let gone = |i: &usize| {
        let f = &t.files[*i];
        f.kind == Kind::Deleted && !t.back.contains(&f.path)
    };
    let all = 0..t.files.len();
    let mut rows: Vec<_> = all.clone().filter(gone).take(room).collect();
    let rest = all.filter(|i| !gone(i)).take(room - rows.len());
    rows.extend(rest);
    rows.sort_unstable();
    rows
}
fn numbers<'a>(f: &FileChange, c: Ink) -> Option<El<'a>> {
    let (added, removed) = counted(std::iter::once(f));
    (added + removed > 0).then(|| diff::counts(added, removed, c))
}
/// A file of a turn. Its lines open as long as they are kept.
/// Where that is, `open` says.
fn file_row<'a>(open: Act, t: &Touched, f: &FileChange, (on, side): (bool, f32), c: Ink) -> El<'a> {
    let (dir, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
    let gone = t.back.contains(&f.path);
    // A change that is gone stands back, with its sign and without its numbers.
    let mut tone = c;
    if gone {
        (tone.fg, tone.success, tone.red) = (c.muted, c.muted, c.muted)
    }
    // The head says it when it is true for every file.
    let state = state(t, f, c).filter(|_| !t.all_back());
    let state =
        state.map(|(words, tone)| container(fit(words).size(12.).color(tone)).max_width(STATE));
    let words = row![
        list::sign(like(f.kind), tone),
        crate::fit::own(clean(name))
            .size(13.)
            .font(weight(Weight::Medium))
            .color(tone.fg),
        crate::fit::own(clean(dir))
            .size(12.)
            .color(c.muted)
            .width(Fill),
        state,
        numbers(f, c).filter(|_| !gone)
    ];
    let msg = t.kept.as_ref();
    let msg = msg.map(|_| Msg::from(open));
    let face = button(words.spacing(8).align_y(Center).height(Fill))
        .width(Fill)
        .height(ROW)
        .padding([0., side])
        .style(move |t, s| control(t, s, on))
        .on_press_maybe(msg.clone());
    match msg {
        Some(msg) => focusable(face.into(), msg),
        None => face.into(),
    }
}

impl App {
    /// The files that a turn left different. `last`: nothing was said after it.
    pub(crate) fn turn_files<'a>(&'a self, d: &'a Doc, last: bool, c: Ink) -> Option<El<'a>> {
        let t = self.current();
        let known = d.attempt.as_deref();
        let known = known.and_then(|a| Some((a.id, a.touched.as_deref()?)));
        if let Some((turn, touched)) = known.filter(|(_, t)| !t.files.is_empty()) {
            let at = At { tab: t.id, turn };
            return Some(self.files_card(at, touched, last, c));
        }
        // Another computer tells only how many files there are.
        let proof = t.chat.last_diff.as_ref().map(|p| p.count());
        let count = proof.or_else(|| t.ssh.as_ref().map(|s| s.changed))?;
        if !last || t.busy || count == 0 {
            return None;
        }
        let beside = crate::panel::Act::Show(crate::panel::Tab::Changes).into();
        let show = press("Farkı aç", Look::Outline, Some(beside));
        let behind = proof.is_none() && self.no_far_turns();
        let note = behind.then(|| BEHIND.to_owned());
        let head = head(format!("{count} dosya değişti"), c.fg, (0, 0), note, c);
        let head = head
            .push(self.second(None, self.chat_width(), c))
            .push(show);
        Some(frame(column![bar(head)], c))
    }
    /// Another assistant looks at what this one did. `room`: the width of the card.
    fn second(&self, files: Option<&Touched>, room: f32, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let proven = t.chat.last_diff.is_some() || t.ssh.is_some() && self.asks_aside();
        if !proven || t.busy {
            return None;
        }
        let second = self.second_opinion(files);
        let msg = Msg::Work(second.line);
        if room < ROOMY {
            let hint = format!(
                "{}. {}",
                crate::lang::say(second.title),
                crate::lang::say(&second.hint)
            );
            return Some(tool("eye", hint, msg, c));
        }
        let face = press(second.title, Look::Outline, Some(msg));
        Some(tip(face, second.hint, tooltip::Position::Bottom))
    }
    /// The button that takes a turn back, or makes its change again.
    fn way_back(&self, at: At, t: &Touched, all: &'static str) -> Option<El<'_>> {
        t.kept
            .as_ref()
            .filter(|_| self.may_take_back(self.current()))?;
        let (name, act) = if t.all_back() {
            ("Yeniden uygula", Act::Redo(at, None))
        } else {
            (all, Act::Undo(at, None))
        };
        let writes = self.works_at(&t.dir);
        let msg = (!writes && !t.busy).then(|| act.into());
        let face = press(name, Look::Outline, msg);
        Some(if writes {
            tip(face, BUSY, tooltip::Position::Bottom)
        } else {
            face
        })
    }
    fn files_card<'a>(&'a self, at: At, t: &'a Touched, last: bool, c: Ink) -> El<'a> {
        let count = t.files.len();
        let (title, tone, numbers, gone) = summary(t, c);
        let mut head = head(title, tone, numbers, gone, c);
        let second = self.second(Some(t), self.chat_width(), c);
        head = head.push(second.filter(|_| last && !t.all_back()));
        head = head.push(self.way_back(at, t, "Geri al"));
        if let Some(first) = t.files.first().filter(|_| t.kept.is_some()) {
            let show = Act::Show(at, first.path.clone()).into();
            head = head.push(press("Farkı aç", Look::Outline, Some(show)))
        }
        // One hidden row would take as much room as the way to it.
        let room = if count == FEW + 1 { count } else { FEW };
        let shown = match t.whole {
            true => (0..count.min(MOST)).collect(),
            false => few(t, room.min(count)),
        };
        let mut list = Column::new();
        for f in shown.iter().map(|i| &t.files[*i]) {
            let open = Act::Beside(at, f.path.clone());
            list = list.push(file_row(open, t, f, (false, 14.), c))
        }
        let more = (count > room).then(|| {
            let title = match t.whole {
                true => "Daha az göster".to_owned(),
                false => format!("{} dosya daha", count - room),
            };
            let deleted = |f: &&FileChange| f.kind == Kind::Deleted;
            let gone = t.still().filter(deleted).count();
            let gone = gone
                - shown
                    .iter()
                    .map(|i| &t.files[*i])
                    .filter(|f| deleted(f) && !t.back.contains(&f.path))
                    .count();
            let gone = (gone > 0).then(|| small(format!("{gone} silindi"), c.red));
            let way = fold(title, t.whole, Act::Whole(at).into(), c);
            let way = row![way, gone].spacing(4).align_y(Center);
            container(way).padding(Padding::ZERO.left(14).top(2))
        });
        let cut = (t.whole && count > MOST).then(|| {
            let words = format!("Kalan {} dosya farkın yanında listelenir.", count - MOST);
            container(small(words, c.muted)).padding(Padding::ZERO.left(14).top(4))
        });
        let list = column![list, cut, more].padding(Padding::ZERO.top(5).bottom(6));
        frame(column![bar(head), line(c), list], c)
    }

    /// The lines of a turn, file by file, in the whole window.
    pub(crate) fn lines_view(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let (lines, a, touched) = t.opened()?;
        let at = At {
            tab: t.id,
            turn: a.id,
        };
        let wide = self.width >= WIDE;
        let count = touched.files.len();
        let (words, tone, (added, removed), gone) = summary(touched, c);
        let title = match touched.all_back() {
            true => words,
            false => format!("Bu turda {words}"),
        };
        let mut bar = row![
            tool("back", "Sohbete dön (Esc)", Act::Close.into(), c),
            text(title)
                .size(14.5)
                .font(weight(Weight::Semibold))
                .color(tone)
                .wrapping(text::Wrapping::None),
            (added + removed > 0).then(|| diff::counts(added, removed, c)),
            fit(gone.filter(|_| wide).unwrap_or_default())
                .size(12.)
                .color(c.muted)
                .width(Fill)
        ];
        if !t.pending.is_empty() {
            let words = "İzin bekliyor".to_owned();
            let msg = Act::Close.into();
            bar = bar.push(flag("shield", words, c.gold, "Sohbete dön".into(), msg))
        }
        let bar = bar.push(self.way_back(at, touched, "Hepsini geri al"));
        let bar = bar.spacing(10).align_y(Center).height(HEADER_H);
        let bar = container(bar).padding([0, 12]);
        let list = list_width(self.width, self.prefs.git_list);
        let room = if wide {
            self.width - list - 1.
        } else {
            self.width
        };
        let own = lines.file.as_ref().and_then(|f| f.as_ref().ok());
        let split = own.is_some_and(|f| self.splits(std::slice::from_ref(f), room));
        let file = column![
            self.lines_head(at, lines, touched, (room, wide), c),
            line(c),
            lines_body(lines, (room, t.wrap, split), self.board(c), c)
        ];
        let page: El<'_> = if wide {
            let height = if lines.height > 0. {
                lines.height
            } else {
                self.height
            };
            let scrolled = |y, height| Act::Scrolled(y, height).into();
            let files = rows(count, lines.offset, height, LIST, scrolled, |i| {
                let f = &touched.files[i];
                let open = Act::Show(at, f.path.clone());
                file_row(open, touched, f, (f.path == lines.path, 10.), c)
            });
            let files = column![space().height(6), files];
            row![
                container(files).width(list),
                edge(c),
                container(file).width(Fill)
            ]
            .into()
        } else {
            file.into()
        };
        let page = column![bar, line(c), container(page).height(Fill)];
        Some(
            container(page)
                .width(Fill)
                .height(Fill)
                .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.))
                .into(),
        )
    }
    fn lines_head<'a>(
        &'a self,
        at: At,
        lines: &'a Lines,
        t: &'a Touched,
        (room, wide): (f32, bool),
        c: Ink,
    ) -> El<'a> {
        let place = t.files.iter().position(|f| f.path == lines.path);
        let mut bar = row![].spacing(8).align_y(Center).height(HEAD);
        if !wide && t.files.len() > 1 {
            let at = place.map_or(0, |i| i + 1);
            let step = |sign, hint, forward| tool(sign, hint, Act::Next(forward).into(), c);
            let steps = row![
                step("less", "Önceki dosya", false),
                step("down", "Sonraki dosya", true)
            ];
            bar = bar
                .push(steps)
                .push(small(format!("{at} / {}", t.files.len()), c.muted))
        }
        let name = diff::name(&clean(&lines.path), c);
        bar = bar.push(container(name).width(Fill).clip(true));
        let Some(f) = place.map(|i| &t.files[i]) else {
            return bar.into();
        };
        let words = state(t, f, c).map(|(words, tone)| {
            container(fit(words).size(12.).color(tone)).max_width(if wide { 260. } else { 130. })
        });
        bar = bar.push(words).push(numbers(f, c));
        if let Some(Ok(file)) = &lines.file {
            let quote = quotes(file, Act::Quote(0).into(), c);
            let file = std::slice::from_ref(file.as_ref());
            bar = bar.push(self.wraps(file, (room, false), c)).push(quote)
        }
        bar = bar.push(self.notes_way(c));
        let able = t.kept.is_some() && self.may_take_back(self.current());
        if able && !t.busy && !self.works_at(&t.dir) {
            let path = Some(f.path.clone());
            let way = if t.back.contains(&f.path) {
                tool(
                    "refresh",
                    "Bu dosyadaki değişikliği yeniden uygula",
                    Act::Redo(at, path).into(),
                    c,
                )
            } else {
                tool("undo", "Bu dosyayı geri al", Act::Undo(at, path).into(), c)
            };
            bar = bar.push(way)
        }
        if f.kind != Kind::Deleted {
            let first = lines.file.as_ref().and_then(|f| f.as_ref().ok()?.first());
            let file = match crate::reader::space_of(&t.dir) {
                Some(_) => self.whole_path(&f.path),
                None => t.dir.join(&f.path).display().to_string(),
            };
            bar = bar.push(crate::open::file_button(&file, first, c))
        }
        let start = if !wide && t.files.len() > 1 { 6. } else { 14. };
        container(bar)
            .padding(Padding::ZERO.left(start).right(6))
            .into()
    }
}
fn lines_body<'a>(
    lines: &'a Lines,
    (room, wrap, split): (f32, bool, bool),
    board: Board<'a>,
    c: Ink,
) -> El<'a> {
    let file: &File = match &lines.file {
        None => return hollow("clock", "Okunuyor…", "", c),
        Some(Err(why)) => return hollow("info", why, "", c),
        Some(Ok(file)) => file,
    };
    let quote = |block| quoting(Act::Quote(block), c);
    let notes = |_: &File, page: &diff::Page| Some(board.between(&lines.path, page, room));
    let look = diff::Look {
        wrap,
        shown: lines.shown,
        tools: Some(&quote),
        notes: Some(&notes),
        ..diff::Look::new(room)
    };
    pages(file, look.split(split), Some(Act::More.into()), c)
}
fn head<'a>(
    title: String,
    tone: Color,
    (added, removed): (u32, u32),
    note: Option<String>,
    c: Ink,
) -> iced::widget::Row<'a, Msg> {
    row![
        glyph("diff", c.muted, 16.),
        text(title)
            .size(13.5)
            .font(weight(Weight::Medium))
            .color(tone)
            .wrapping(text::Wrapping::None),
        (added + removed > 0).then(|| diff::counts(added, removed, c)),
        fit(note.unwrap_or_default())
            .size(12.)
            .color(c.muted)
            .width(Fill)
    ]
}
fn bar<'a>(head: iced::widget::Row<'a, Msg>) -> El<'a> {
    let head = head.spacing(8).align_y(Center).height(sheet::HEAD);
    container(head)
        .padding(Padding::ZERO.left(14).right(8))
        .into()
}
fn frame<'a>(body: Column<'a, Msg>, c: Ink) -> El<'a> {
    container(body)
        .width(Fill)
        .style(move |_| surface(c.sunken, c.edge, 12.))
        .into()
}
