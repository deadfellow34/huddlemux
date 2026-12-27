//! A patch as people read it: one card per file, both line numbers, tinted
//! rows in the colours of their language. All lines of a file are one widget,
//! so a long patch stays cheap and a selection can go over many lines.
use crate::lang::text;
use crate::{
    composer::placed,
    fit::fit,
    layer::focusable,
    theme::{Ink, control, surface, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, row, space},
};

pub const TEXT: f32 = 12.5;
const LINE: f32 = 20.;
/// Height of the bar over a block that has controls.
pub const BAR: f32 = 26.;
const HEAD: f32 = 34.;
#[cfg(test)]
mod bench;
mod between;
mod chosen;
mod code;
mod halves;
mod language;
mod letters;
mod lines;
mod page;
mod patch;
mod rows;
mod select;
mod shape;
mod state;
#[cfg(test)]
mod tests;
pub(crate) mod tints;
mod torn;
mod wider;
mod words;
pub use between::{Between, Notes};
pub use chosen::{Chosen, chosen};
#[cfg(feature = "visual-test")]
pub use code::choose;
pub use code::{MARK, Offer};
pub use halves::ROOM as SPLITS;
pub use page::Page;
pub use patch::{Change, File, Kind, Run, read};
pub use torn::{Part, Side};
pub use wider::step;

impl Change {
    pub fn tone(self, c: Ink) -> Color {
        match self {
            Self::Edited => c.gold,
            Self::Created => c.success,
            Self::Deleted => c.red,
            Self::Moved => c.muted,
        }
    }
}

/// How the lines of a file are drawn.
#[derive(Clone, Copy)]
pub struct Look<'a, 'b> {
    /// At least this wide. A longer line widens all of them, so the caller
    /// puts them into something that scrolls sideways.
    pub room: f32,
    /// A long line goes on in the next row instead.
    pub wrap: bool,
    /// Old and new lines stand beside each other, in files that have both.
    pub split: bool,
    /// At most this many lines.
    pub shown: u32,
    /// A line of the new file that stands out.
    pub mark: Option<u32>,
    /// What can be done with a block, by its number in the file.
    pub tools: Option<&'b dyn Fn(usize) -> El<'a>>,
    /// Who knows more about the versions of a conflict than the marks, which
    /// have a name for each.
    pub versions: Option<Ask<'a, 'b>>,
    /// Opens the lines that are left out before a block.
    pub wider: Option<&'b dyn Fn(usize) -> crate::app::Msg>,
    /// Where the name of a file leads that stands among others.
    pub leads: Option<Lead<'b>>,
    /// What stands between the lines, and who hears about chosen ones.
    pub notes: Option<Notes<'a, 'b>>,
}
type Lead<'b> = &'b dyn Fn(&str) -> Option<crate::app::Msg>;
type Ask<'a, 'b> = &'b dyn Fn(Part, &str) -> Version<'a>;
/// One version in a conflict.
pub struct Version<'a> {
    pub title: &'static str,
    /// The branch or the commit that it comes from.
    pub name: String,
    /// What can be done with it.
    pub tools: Option<El<'a>>,
}
impl Look<'_, '_> {
    pub fn new(room: f32) -> Self {
        Self {
            room,
            wrap: false,
            split: false,
            shown: u32::MAX,
            mark: None,
            tools: None,
            versions: None,
            wider: None,
            leads: None,
            notes: None,
        }
    }
    /// Two columns have no room for long lines, and cannot be scrolled sideways together.
    pub fn split(self, on: bool) -> Self {
        Self {
            split: on,
            wrap: on || self.wrap,
            ..self
        }
    }
}
impl Run {
    /// How many of its lines stand before this line of the new file.
    fn before(&self, line: u32) -> Option<u32> {
        let own = line.checked_sub(self.new)?;
        (self.kind != Kind::Removed && own < self.lines).then_some(own)
    }
}
impl File {
    /// How many lines stand before a line of the new file, for whoever has to
    /// show enough of them. The line itself is the one with the name [`MARK`].
    pub fn find(&self, line: u32) -> Option<u32> {
        let mut before = 0;
        for hunk in &self.hunks {
            for run in &hunk.runs {
                if let Some(own) = run.before(line).filter(|_| hunk.numbered) {
                    return Some(before + own);
                }
                before += run.lines
            }
        }
        None
    }
    /// Its only block begins at the top, so there is nothing to say over it and
    /// no bar. Whoever can do something with the block offers it elsewhere.
    pub fn bare(&self) -> bool {
        let alone = |hunk: &patch::Hunk| hunk.place.is_empty() && hunk.part.is_none();
        matches!(&self.hunks[..], [hunk] if alone(hunk)) && self.hidden(0).is_none_or(|n| n == 0)
    }
    /// Whether a line is longer than the room for it.
    pub fn too_long(&self, room: f32) -> bool {
        code::too_long(&self.page(), room)
    }
    /// Gets the first lines ready, for a thread that nobody waits for. The
    /// path has to be the last one: it tells the language.
    pub fn prepare(&self, lines: u32) {
        self.page().prepare(lines as usize)
    }
}
/// The line at the left of everything that belongs to a conflict.
fn edge<'a>(c: Ink) -> El<'a> {
    container(space().width(code::EDGE).height(Fill))
        .style(move |_| surface(c.gold, Color::TRANSPARENT, 0.))
        .into()
}
/// The bar in the place of a mark: whose version follows, and what can be done
/// with it.
fn version<'a>(part: Part, name: &str, look: &Look<'a, '_>, c: Ink) -> El<'a> {
    let plain = || Version {
        title: match part.side {
            Side::Here => "Buradaki hali",
            Side::Before => "Ortak eski hali",
            Side::There | Side::After => "Gelen hali",
        },
        name: name.to_owned(),
        tools: None,
    };
    let version = look.versions.map_or_else(plain, |ask| ask(part, name));
    let title = text(version.title)
        .size(13)
        .font(weight(Weight::Semibold))
        .color(c.fg)
        .wrapping(text::Wrapping::None);
    let words = row![
        title,
        fit(version.name).size(12.).color(c.muted).width(Fill),
        version.tools
    ];
    // As wide as the window and not as the longest line, so nobody has to
    // scroll to the buttons.
    let words = container(words.spacing(9).align_y(Center))
        .center_y(Fill)
        .width(look.room - code::EDGE)
        .padding(Padding::ZERO.left(11).right(10));
    container(row![edge(c), words])
        .width(Fill)
        .height(Fill)
        .style(move |_| surface(c.gold.scale_alpha(0.13), Color::TRANSPARENT, 0.))
        .into()
}
/// What stands over a block: what can be done with it, how many lines are left
/// out before it, and the function that it is in.
fn bar<'a>(file: &File, block: usize, look: &Look<'a, '_>, c: Ink) -> Option<El<'a>> {
    let place = &file.hunks[block].place;
    let part = file.part(block);
    match part.filter(|part| part.begins) {
        Some(part) if part.side == Side::After => {
            let end = container(space().width(Fill).height(1))
                .style(move |_| surface(c.gold.scale_alpha(0.5), Color::TRANSPARENT, 0.));
            return Some(container(end).height(Fill).into());
        }
        Some(part) => return Some(version(part, place, look, c)),
        None => {}
    }
    // Nothing can be done with the lines around a conflict.
    let tools = look.tools.filter(|_| part.is_none());
    let tools = tools
        .filter(|_| file.changes(block))
        .map(|tools| tools(block));
    let hidden = file.hidden(block);
    let known = hidden.is_some_and(|lines| lines > 0) || !place.is_empty();
    if block == 0 && !known && (tools.is_none() || file.bare()) {
        return None;
    }
    let wider = look.wider.filter(|_| part.is_none());
    let words = match (hidden, wider) {
        (Some(0), _) => None,
        (Some(lines), Some(wider)) => Some(wider::button_for(lines, wider(block), c)),
        (Some(lines), None) => Some(small(format!("{lines} değişmeyen satır"), c.muted)),
        // Something is left out, and nobody knows how much.
        (None, _) => (block > 0).then(|| small("…", c.muted)),
    };
    let presses = tools.is_some() || wider.is_some() && hidden.is_some_and(|lines| lines > 0);
    let start = if presses { 4 } else { 14 };
    let place = crate::fit::own(place)
        .size(TEXT)
        .font(crate::theme::mono())
        .color(c.muted)
        .width(Fill);
    // Down to the line that the words beside it stand on.
    let place = container(place).padding(Padding::ZERO.top(1));
    let bar = row![tools, words, place].spacing(10).align_y(Center);
    let bar = container(bar)
        .center_y(Fill)
        .width(Fill)
        .padding(Padding::ZERO.left(start).right(14))
        .style(move |_| surface(tints::bar(c), Color::TRANSPARENT, 0.));
    Some(bar.into())
}
/// The blocks of a file.
pub fn body<'a>(file: &File, look: Look<'a, '_>, c: Ink) -> El<'a> {
    if file.hunks.is_empty() {
        let note = if file.note.is_empty() {
            "Gösterilecek satır yok."
        } else {
            &file.note
        };
        return container(small(note, c.muted)).padding([10, 14]).into();
    }
    let page = file.page();
    let between = look.notes.and_then(|notes| notes(file, &page));
    // A card needs the whole width, so its file stands in one column as long as it is there.
    let bare = |b: &Between<'_>| b.cards.is_empty() && b.loose.is_empty();
    if look.split && file.pairs() && between.as_ref().is_none_or(bare) {
        let note = (!file.note.is_empty()).then(|| {
            let note = small(&file.note, c.muted);
            container(note).padding([6, 14])
        });
        return column![
            note,
            halves::body(file, look, between.and_then(|b| b.take), c)
        ]
        .into();
    }
    let shown = look.shown as usize;
    let blocks = page.blocks.iter().take_while(|b| b.lines.start < shown);
    let bars = (0..blocks.count()).map(|i| bar(file, i, &look, c));
    let bars: Vec<_> = bars.collect();
    let wish = state::Wish {
        lines: shown,
        room: look.room,
        wrap: look.wrap,
        bar: if look.tools.is_some() { BAR } else { LINE },
        bare: bars.first().is_some_and(Option::is_none),
    };
    let lines = code::Code {
        page,
        cards: Vec::new(),
        bars: bars.into_iter().flatten().collect(),
        take: None,
        wish,
        mark: look.mark,
        c,
    };
    let lines = match between {
        Some(mut between) => {
            let loose = std::mem::take(&mut between.loose);
            // The place is kept for them, so the lines keep what is selected.
            let above = placed((!loose.is_empty()).then(|| Column::with_children(loose).into()));
            column![above, El::from(lines.with(between))].into()
        }
        None => El::from(lines),
    };
    if file.note.is_empty() {
        return lines;
    }
    let note = container(small(&file.note, c.muted)).padding([6, 14]);
    column![note, lines].into()
}
/// "+71 −12" in the colours of a patch.
pub fn counts<'a>(added: u32, removed: u32, c: Ink) -> El<'a> {
    row![
        (added > 0).then(|| small(format!("+{added}"), c.success)),
        (removed > 0).then(|| small(format!("−{removed}"), c.red))
    ]
    .spacing(6)
    .into()
}
/// Directory in the quiet colour, name in the loud one.
pub fn name<'a>(path: &str, c: Ink) -> El<'a> {
    let (dir, file) = path.rsplit_once('/').map_or(("", path), |(d, f)| (d, f));
    row![
        crate::lang::own(file.to_owned())
            .size(13)
            .font(weight(Weight::Medium))
            .color(c.fg)
            .wrapping(text::Wrapping::None),
        crate::fit::own(dir).size(12.).color(c.muted).width(Fill)
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}
/// Every file of a patch below its name, each with at most `shown` lines.
/// `open` offers to open them in an editor. Long lines go on in the next row:
/// nothing that somebody decides about hides beside the card.
pub fn cards<'a>(files: &[File], room: f32, shown: u32, open: bool, c: Ink) -> El<'a> {
    let look = Look {
        shown,
        wrap: true,
        ..Look::new(room)
    };
    cards_in(files, look, open, c)
}
/// The same, for whoever lets people choose what happens with long lines.
pub fn cards_in<'a>(files: &[File], look: Look<'a, '_>, open: bool, c: Ink) -> El<'a> {
    card_list(files, look, open, c, None)
}
pub fn step_card<'a>(
    file: &File,
    look: Look<'a, '_>,
    open: bool,
    c: Ink,
    more: Option<crate::app::Msg>,
) -> El<'a> {
    card_list(std::slice::from_ref(file), look, open, c, more)
}
fn card_list<'a>(
    files: &[File],
    look: Look<'a, '_>,
    open: bool,
    c: Ink,
    more: Option<crate::app::Msg>,
) -> El<'a> {
    let mut list = Column::new().spacing(10);
    for file in files {
        let state = (file.change != Change::Edited).then(|| {
            let title = if file.from.is_empty() {
                file.change.title().to_owned()
            } else {
                format!("Eski adı {}", file.from)
            };
            small(title, file.change.tone(c))
        });
        let head = row![
            glyph("file", c.muted, 15.),
            container(name(&file.path, c)).width(Fill),
            state,
            (file.added + file.removed > 0).then(|| counts(file.added, file.removed, c)),
            (open && file.change != Change::Deleted).then(|| crate::open::file_button(
                &file.path,
                file.first(),
                c
            ))
        ]
        .spacing(8)
        .align_y(Center)
        .height(HEAD)
        .padding(Padding::ZERO.left(12).right(if open { 3. } else { 12. }));
        let head: El = match look.leads.and_then(|leads| leads(&file.path)) {
            Some(msg) => {
                let face = button(head)
                    .padding(0)
                    .style(|t, s| control(t, s, false))
                    .on_press(msg.clone());
                focusable(face.into(), msg)
            }
            None => head.into(),
        };
        let lines = Look {
            room: look.room - 2.,
            ..look
        };
        let lines = body(file, lines, c);
        let lines = if look.wrap {
            lines
        } else {
            crate::view::horiz(lines)
        };
        let hidden = file.lines().saturating_sub(look.shown);
        let hidden = (hidden > 0).then(|| {
            let label = format!("{hidden} satır daha");
            let words = if let Some(msg) = &more {
                crate::kit::press_small(label, crate::kit::Look::Outline, Some(msg.clone()))
            } else {
                small(label, c.muted)
            };
            container(words).padding(Padding::new(14.).top(6).bottom(4))
        });
        // The tint of the last line would cover the round corners.
        let lines = column![lines, hidden].padding(Padding::ZERO.bottom(6));
        let card = column![head, crate::view::line(c), lines];
        list = list.push(
            container(card)
                .width(Fill)
                .clip(true)
                .style(move |_| surface(c.sunken, c.edge, 10.)),
        )
    }
    list.into()
}
