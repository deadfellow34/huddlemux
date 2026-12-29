//! An answer as a page: its headings, lists, tables and code in the type and
//! the colours of the app.
use crate::lang::text;
use crate::{
    app::{CODE_LINES, Doc, Msg, code_window},
    drawing::{self, card},
    find::words::{Mark, Sought, cut, within},
    navigation::{SMALL, small_copying, small_tool, tool},
    open::{Open, names_file},
    paint::{self, Role},
    paths,
    quote::{Drag, Key, part},
    steady,
    theme::{Ink, face, mono, surface, weight},
    view::{El, glyph, horiz, line, small},
};
use iced::{
    Alignment::{Center, End},
    Border, Color, Font,
    Length::{Fill, Shrink},
    Padding, Renderer, Theme,
    advanced::text::{Highlight, LineHeight, Span},
    font::Weight,
    widget::{
        column, container,
        markdown::{
            self, Bullet, Column, HeadingLevel, Item, Row, Settings, Style, Text, Uri, Viewer,
        },
        row, space,
    },
};
use iced_selection::text::Rich;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
};

/// Height of a line of running text, in its size.
const LEADING: f32 = 1.6;
/// Room around the text of a table cell.
const CELL: f32 = 12.;
/// Code with longer lines than this can be shown without wrapping them.
const LONG: usize = 84;
/// Code with more lines than this can be opened in the whole window.
const TALL: usize = 24;
/// Room around the rows above and under the code.
pub(crate) const CARD: Padding = Padding {
    top: 4.,
    right: 5.,
    bottom: 4.,
    left: 16.,
};

/// Whose message is drawn: one of the open chat, or one in the remote panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Chat(usize),
    Peer(usize),
    /// A part of the answer in the tasks panel.
    Task(usize),
    /// A message in the sheet of a sub-agent.
    Aide(usize),
    /// A message of the chat in the panel.
    Pair(usize),
    /// A file of the project.
    File,
}
/// How an answer is drawn. The code in it is numbered in reading order, also
/// inside lists and quotes, so an action finds its block again.
#[derive(Clone)]
pub struct Page<'a> {
    c: Ink,
    /// Size of the text, and the width there is for it.
    size: f32,
    leading: f32,
    width: f32,
    /// So much of it the lists and quotations around a block take.
    inset: f32,
    place: Place,
    doc: &'a Doc,
    pub wrap: bool,
    /// The block copied a moment ago.
    pub copied: Option<usize>,
    /// First line shown of a long block.
    offsets: &'a HashMap<usize, usize>,
    blocks: Rc<Cell<usize>>,
    tables: Rc<Cell<usize>>,
    /// Inside a table: the width at which a cell is wrapped.
    cell: Option<f32>,
    sought: Option<Sought<'a>>,
    /// The words can be marked across its texts.
    drag: Option<(Rc<Drag>, Key)>,
}
type Line<'a> = Rich<'a, Uri, Msg>;

impl<'a> Page<'a> {
    pub fn new(c: Ink, size: f32, width: f32, place: Place, doc: &'a Doc) -> Self {
        Self {
            c,
            size,
            leading: LEADING,
            width,
            inset: 0.,
            place,
            doc,
            wrap: true,
            copied: None,
            offsets: &doc.code_offset,
            blocks: Rc::default(),
            tables: Rc::default(),
            cell: None,
            sought: None,
            drag: None,
        }
    }
    /// Sets the prose line height multiplier.
    pub fn leading(mut self, leading: f32) -> Self {
        self.leading = leading;
        self
    }
    /// The number of the first code block.
    pub fn begin(self, block: usize) -> Self {
        self.blocks.set(block);
        self.tables.set(block);
        self
    }
    /// Marks the words the reader looks for.
    pub fn seek(mut self, sought: Option<Sought<'a>>) -> Self {
        self.sought = sought;
        self
    }
    /// Marks go on from one text of the chat into the next. `key` names this part of it.
    pub fn marked(mut self, drag: &Rc<Drag>, key: Key) -> Self {
        self.drag = Some((drag.clone(), key));
        self
    }
    fn part(&self, text: El<'a>) -> El<'a> {
        match &self.drag {
            Some((drag, key)) => part(text, *key, self.cell.is_some(), drag),
            None => text,
        }
    }
    fn marks(&self, text: &str) -> Vec<Mark> {
        self.sought
            .as_ref()
            .map_or_else(Vec::new, |sought| sought.marks(text))
    }
    fn settings(&self) -> Settings {
        Settings::with_text_size(self.size, style(self.c))
    }
    pub fn view(&self, items: &'a [Item]) -> El<'a> {
        self.flow(self.settings(), items, 1.)
    }
    /// Blocks under each other. `air` shrinks the room between them in lists.
    fn flow(&self, settings: Settings, items: &'a [Item], air: f32) -> El<'a> {
        let mut page = iced::widget::Column::new().width(Fill);
        for (i, item) in items.iter().enumerate() {
            let above = match i.checked_sub(1).map(|i| &items[i]) {
                Some(before) => room(before, item) * air,
                None => 0.,
            };
            let block = markdown::item(self, settings, item, i);
            page = page.push(container(block).padding(Padding::ZERO.top(above)))
        }
        page.into()
    }
    /// The text, and whether the reader was led to words in it. `leading` is the height of a
    /// line in parts of `size`.
    fn line(&self, spans: &Text, style: Style, size: f32, leading: f32) -> (Line<'a>, bool) {
        let spans = pathed(spans.spans(style), style.link_color);
        let marks = match self.sought {
            Some(_) => self.marks(&written(&spans)),
            None => Vec::new(),
        };
        let bare = marks.is_empty() && spans.iter().all(|s| s.link.is_none() && !coded(s));
        let line = if bare {
            iced_selection::rich_text(spans)
        } else {
            iced_selection::rich_text(finished(&spans, style.font, size, leading, &marks, self.c))
        };
        let line = line
            .size(size)
            .line_height(leading)
            .wrapping(text::Wrapping::WordOrGlyph)
            .on_link_click(follow);
        (line, marks.iter().any(|m| m.here))
    }
    /// A mark or a number in the lane left of a list item, on its first line.
    fn marker(&self, lane: f32, sign: El<'a>) -> El<'a> {
        container(sign)
            .width(lane)
            .align_x(End)
            .center_y(self.size * self.leading)
            .into()
    }
    fn list(&self, settings: Settings, start: Option<u64>, bullets: &'a [Bullet]) -> El<'a> {
        let c = self.c;
        let last = start.map_or(0, |n| n + bullets.len() as u64);
        let lane = match start {
            Some(_) => self.size * (0.62 * last.to_string().len() as f32 + 0.75),
            None => self.size,
        };
        let inner = Self {
            inset: self.inset + lane + 9.,
            ..self.clone()
        };
        let mut list = iced::widget::Column::new().width(Fill).spacing(5);
        for (i, bullet) in bullets.iter().enumerate() {
            let sign: El = match (bullet, start) {
                (Bullet::Task { done: true, .. }, _) => glyph("check", c.success, self.size - 1.),
                (Bullet::Task { .. }, _) => glyph("square", c.muted, self.size - 1.),
                (_, Some(n)) => text(format!("{}.", n + i as u64))
                    .size(self.size)
                    .line_height(self.leading)
                    .color(c.muted)
                    .into(),
                _ => glyph("dot", c.muted, self.size - 2.),
            };
            let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
            list = list
                .push(row![self.marker(lane, sign), inner.flow(settings, items, 0.5)].spacing(9))
        }
        list.into()
    }
    fn code(&self, language: Option<&'a str>, code: &'a str) -> El<'a> {
        let (c, j) = (self.c, self.blocks.get());
        self.blocks.set(j + 1);
        // The remote panel shows a block whole; a chat turns its pages.
        let chat = match self.place {
            Place::Chat(i) => Some(i),
            Place::Peer(_) | Place::Task(_) | Place::Aide(_) | Place::Pair(_) | Place::File => None,
        };
        let first = self.offsets.get(&j).copied().unwrap_or_default();
        let (shown, more) = match chat {
            Some(_) => code_window(code, first),
            None => (code, false),
        };
        let paged = first > 0 || more;
        let wide = shown
            .lines()
            .any(|l| l.len() > LONG && l.chars().count() > LONG);
        let tall = paged || crate::app::line_count(shown) > TALL;
        let copy = match self.place {
            Place::Chat(_) => crate::find::Ask::CopyBlock(self.doc.key, j).into(),
            Place::Peer(i) => Msg::Peer(crate::remote::Ui::CopyCode(i, j)),
            Place::Task(i) => crate::tasks::Act::Code(i, j).into(),
            Place::Aide(i) => crate::aide::Act::Code(i, j).into(),
            Place::Pair(i) => crate::pair::Act::Code(i, j).into(),
            Place::File => crate::reader::Act::Code(j).into(),
        };
        let place = card::Place {
            c,
            size: self.size,
            width: self.width - self.inset,
            title: paint::title(language),
            copy: copy.clone(),
            copied: self.copied == Some(j),
        };
        let drawing = card::Block::new(language, code, self.doc, j);
        let found = self.marks(code);
        // What the reader looks for in it can only be marked in the code.
        let plain = drawing.as_ref().filter(|_| found.is_empty());
        if let Some(drawn) = plain.and_then(|d| d.drawn(&place)) {
            return drawn;
        }
        let head = row![
            small(paint::title(language), c.muted),
            space().width(Fill),
            drawing.as_ref().and_then(|d| d.choice(c)),
            chat.filter(|_| wide).map(|_| small_tool(
                "wrap",
                "Uzun satırları böl",
                Msg::Wrap,
                self.wrap,
                c
            )),
            chat.filter(|_| tall).map(|_| small_tool(
                "expand",
                "Büyük aç",
                Msg::FullCode(Some((self.doc.key, j))),
                false,
                c
            )),
            small_copying("Kodu kopyala", copy, self.copied == Some(j), c)
        ]
        .spacing(2)
        .align_y(Center);
        // The whole block is counted, also what its page does not show.
        let from = shown.as_ptr() as usize - code.as_ptr() as usize;
        let marks = within(&found, from..from + shown.len());
        let body = painted(shown, language, &marks, c, self.doc.syntax(j))
            .size((self.size * 0.84).round())
            .line_height(1.5);
        let body: El = if self.wrap {
            self.part(body.wrapping(text::Wrapping::WordOrGlyph).into())
        } else {
            horiz(self.part(body.wrapping(text::Wrapping::None).into()))
        };
        let body = led(body, marks.iter().any(|m| m.here));
        let foot = chat
            .filter(|_| paged)
            .map(|i| container(self.pages(i, j, first, code)).padding(CARD));
        let under = if paged { 0. } else { 12. };
        container(column![
            container(head).padding(CARD),
            container(body).padding(Padding::from([0, 16]).bottom(under)),
            foot,
            drawing.and_then(|d| d.why(&place))
        ])
        .width(Fill)
        .style(move |_| surface(c.sunken, Color::TRANSPARENT, 10.))
        .into()
    }
    /// The row under a long block: which lines these are, and the way on.
    fn pages(&self, i: usize, j: usize, first: usize, code: &str) -> El<'a> {
        let c = self.c;
        let total = crate::app::line_count(code);
        let last = (first + CODE_LINES).min(total);
        let turn = |name, hint, to: Option<usize>| match to {
            Some(line) => small_tool(name, hint, Msg::CodePage(i, j, line), false, c),
            None => container(glyph(name, c.edge, 15.)).center(SMALL).into(),
        };
        let back = (first > 0).then(|| first.saturating_sub(CODE_LINES));
        let on = (last < total).then_some(last);
        row![
            small(
                format!("{total} satırın {}–{last} arası", first + 1),
                c.muted
            ),
            space().width(Fill),
            turn("back", "Önceki satırlar", back),
            turn("next", "Sonraki satırlar", on)
        ]
        .align_y(Center)
        .into()
    }
}
/// Room between two blocks. A heading belongs to what follows it.
fn room(before: &Item, item: &Item) -> f32 {
    match (before, item) {
        (_, Item::Heading(..)) => 22.,
        (Item::Heading(..), _) => 7.,
        (Item::Rule, _) | (_, Item::Rule) => 18.,
        (Item::CodeBlock { .. } | Item::Table { .. }, _) => 14.,
        (_, Item::CodeBlock { .. } | Item::Table { .. }) => 11.,
        _ => 12.,
    }
}
fn style(c: Ink) -> Style {
    Style {
        font: face(),
        inline_code_highlight: Highlight {
            background: Color::TRANSPARENT.into(),
            border: Border::default(),
        },
        inline_code_padding: [0, 2].into(),
        inline_code_color: c.term(),
        inline_code_font: mono(),
        code_block_font: mono(),
        link_color: c.link(),
    }
}
/// The ground of a name in a sentence that opens a file. Other code has none.
fn pressable(c: Ink) -> Highlight {
    Highlight {
        background: c.link().scale_alpha(0.15).into(),
        border: Border::default().rounded(5),
    }
}
/// The text that holds the words the reader was led to has a name.
fn led(text: El<'_>, here: bool) -> El<'_> {
    if here { steady::marked(text) } else { text }
}
/// Behind words the reader looks for.
pub fn found(here: bool, c: Ink) -> (Highlight, Option<Color>) {
    let (back, ink) = c.found(here);
    let highlight = Highlight {
        background: back.into(),
        border: Border::default().rounded(3),
    };
    (highlight, ink)
}
// The visible block changes much less frequently than the widget tree.
// Store only token boundaries, so colors and search highlights stay live.
// This slot is released together with its piece's Markdown.
#[derive(Default)]
pub(crate) struct Syntax(RefCell<Option<Box<Tokenized>>>);
struct Tokenized {
    source: String,
    language: String,
    runs: Arc<Vec<(Range<usize>, Role)>>,
}

impl Syntax {
    fn roles(
        cache: Option<&Self>,
        source: &str,
        language: Option<&str>,
        bare: Role,
    ) -> Arc<Vec<(Range<usize>, Role)>> {
        let name = language.unwrap_or_default();
        if let Some(slot) = cache
            && let Some(old) = slot.0.borrow().as_ref()
            && old.language == name
            && old.source == source
        {
            return old.runs.clone();
        }
        let runs = Arc::new(
            paint::scan(source, language).unwrap_or_else(|| vec![(0..source.len(), bare)]),
        );
        if let Some(slot) = cache
            && runs.len() > 1
            && source.len() + name.len() + runs.capacity() * size_of::<(Range<usize>, Role)>()
                <= 48 * 1024
        {
            slot.0.replace(Some(Box::new(Tokenized {
                source: source.to_owned(),
                language: name.to_owned(),
                runs: runs.clone(),
            })));
        }
        runs
    }
}

/// Selectable code in the colours of its language.
pub fn painted<'a>(
    source: &'a str,
    language: Option<&str>,
    marks: &[Mark],
    c: Ink,
    cache: Option<&Syntax>,
) -> Rich<'a, (), Msg> {
    // A last line break would be drawn as one more line.
    let source = source.strip_suffix('\n').unwrap_or(source);
    // A block that names no language is most often a command or a path, and is
    // drawn like one in a sentence.
    let bare = match language {
        Some(name) if !name.trim().is_empty() => Role::Plain,
        _ => Role::Name,
    };
    let roles = Syntax::roles(cache, source, language, bare);
    let draw = |range: Range<usize>, role, here: Option<bool>| {
        let mut span = iced::widget::span::<(), _>(&source[range]);
        span.color = c.code(role);
        if let Some(here) = here {
            let (highlight, ink) = found(here, c);
            span.highlight = Some(highlight);
            span.color = ink.or(span.color)
        }
        span
    };
    let mut spans = Vec::with_capacity(roles.len());
    for (range, role) in roles.iter() {
        if marks.is_empty() && !range.is_empty() {
            spans.push(draw(range.clone(), *role, None));
            continue;
        }
        for (range, here) in cut(range.clone(), marks) {
            spans.push(draw(range, *role, here));
        }
    }
    iced_selection::rich_text(spans).font(mono())
}

/// A text of an answer.
#[derive(Debug, PartialEq)]
pub enum Spot<'a> {
    Words(String),
    /// A block of code and its number among them.
    Code(usize, &'a str),
}
impl Spot<'_> {
    pub fn text(&self) -> &str {
        match self {
            Self::Words(words) => words,
            Self::Code(_, code) => code,
        }
    }
}
/// The texts of an answer in the order in which they are drawn.
pub fn read(items: &[Item], c: Ink) -> Vec<Spot<'_>> {
    let reader = Reader {
        settings: Settings::with_text_size(14, style(c)),
        spots: Default::default(),
        blocks: Default::default(),
    };
    reader.read(items);
    reader.spots.into_inner()
}
/// Takes the texts instead of drawing them. iced keeps the cells of a table to
/// itself and shows them only to a viewer.
struct Reader<'a> {
    settings: Settings,
    spots: RefCell<Vec<Spot<'a>>>,
    blocks: Cell<usize>,
}
impl<'a> Reader<'a> {
    fn read(&self, items: &'a [Item]) {
        for item in items {
            match item {
                Item::Heading(_, text) | Item::Paragraph(text) | Item::Image { alt: text, .. } => {
                    self.words(text);
                }
                Item::CodeBlock { code, .. } => {
                    self.code(code);
                }
                Item::List { bullets, .. } => {
                    for bullet in bullets {
                        let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                        self.read(items)
                    }
                }
                Item::Quote(items) => self.read(items),
                Item::Rule => {}
                Item::Table { columns, rows } => {
                    let _: El = markdown::table(self, self.settings, columns, rows);
                }
            }
        }
    }
    fn words(&self, text: &Text) -> El<'a> {
        let words = written(&text.spans(self.settings.style));
        self.spots.borrow_mut().push(Spot::Words(words));
        space().into()
    }
    fn code(&self, code: &'a str) -> El<'a> {
        let number = self.blocks.replace(self.blocks.get() + 1);
        self.spots.borrow_mut().push(Spot::Code(number, code));
        space().into()
    }
}
impl<'a> Viewer<'a, Msg, Theme, Renderer> for Reader<'a> {
    fn on_link_click(url: Uri) -> Msg {
        follow(url)
    }
    fn image(&self, _: Settings, _: &'a Uri, _: &'a str, alt: &Text) -> El<'a> {
        self.words(alt)
    }
    fn heading(&self, _: Settings, _: &'a HeadingLevel, text: &'a Text, _: usize) -> El<'a> {
        self.words(text)
    }
    fn paragraph(&self, _: Settings, text: &Text) -> El<'a> {
        self.words(text)
    }
    fn code_block(&self, _: Settings, _: Option<&'a str>, code: &'a str, _: &'a [Text]) -> El<'a> {
        self.code(code)
    }
}
type Words = Span<'static, Uri>;

fn coded(span: &Words) -> bool {
    span.font == Some(mono())
}
fn written(spans: &[Words]) -> String {
    spans.iter().map(|span| &*span.text).collect()
}
/// Keeps two typefaces apart that meet inside a word, as in "(README.md)".
/// Without it the text engine draws an English word in one face, whichever
/// comes first. It is invisible, and copying leaves it out (layer.rs).
pub const JOINER: char = '\u{2060}';

/// Whole paths in the text lead to their files. Markdown can have cut one into
/// several parts.
fn pathed(spans: Arc<[Words]>, ink: Color) -> Arc<[Words]> {
    let own = |span: &Words| span.link.is_none() && !coded(span);
    // Text::spans caches this Arc. Ordinary paragraphs can share it with
    // the widget instead of copying each styled string on every update.
    if !spans
        .iter()
        .any(|s| own(s) && memchr::memchr2(b'/', b'\\', s.text.as_bytes()).is_some())
    {
        return spans;
    }
    let whole = written(&spans);
    let marks: Vec<_> = paths::within(&whole)
        .into_iter()
        .map(|at| Mark { at, here: true })
        .collect();
    if marks.is_empty() {
        return spans;
    }
    let mut done = Vec::with_capacity(spans.len() + 2 * marks.len());
    let mut at = 0;
    for span in spans.iter() {
        let stretch = at..at + span.text.len();
        at = stretch.end;
        if !own(span) {
            done.push(span.clone());
            continue;
        }
        for (range, path) in cut(stretch, &marks) {
            let mut part = span.clone();
            part.text = whole[range.clone()].to_owned().into();
            if path.is_some() {
                let index = marks.partition_point(|m| m.at.end <= range.start);
                part.link = Some(whole[marks[index].at.clone()].to_owned());
                part.color = Some(ink)
            }
            done.push(part)
        }
    }
    done.into()
}

/// A file opens in the editor or in its program, anything else is copied.
fn follow(url: Uri) -> Msg {
    Open::Link(url).into()
}

/// A formula in a sentence, in the letters that there are for it. Where the reader looks for
/// a part of it, and where letters are not enough, it stays as it was written.
fn formula(span: &Words, font: Font, at: usize, marks: &[Mark]) -> Option<Vec<Words>> {
    let tex = drawing::marks::bare(&span.text).filter(|_| coded(span))?;
    let own = at..at + span.text.len();
    let sought = |m: &Mark| m.at.start < own.end && own.start < m.at.end;
    if marks.iter().any(sought) {
        return None;
    }
    let bits = drawing::inline::set(tex)?.into_iter().map(|bit| {
        let mut own = if bit.bold {
            weight(Weight::Semibold)
        } else {
            font
        };
        if bit.slanted {
            own.style = iced::font::Style::Italic
        }
        Span {
            text: bit.text.into(),
            font: Some(own),
            link: span.link.clone(),
            underline: span.link.is_some(),
            color: span.color.filter(|_| span.link.is_some()),
            ..Span::default()
        }
    });
    Some(bits.collect())
}
/// Code letters look larger than the text around them, so they get their own
/// size. Links are underlined, so that not only a colour tells them. The
/// name of a file opens too, and has the colour of a link on a ground of that
/// colour: a line under it would swallow every "_".
fn finished(
    spans: &[Words],
    font: Font,
    size: f32,
    leading: f32,
    marks: &[Mark],
    c: Ink,
) -> Vec<Words> {
    // Smaller letters would make their line lower than the others. The number of a list item
    // and the boxes of a selection count on lines of one height.
    let height = LineHeight::Absolute((size * leading).into());
    let code = (size * 0.88).round();
    let mut done: Vec<Words> = Vec::with_capacity(spans.len());
    let mut at = 0;
    for span in spans {
        if let Some(bits) = formula(span, font, at, marks) {
            at += span.text.len();
            done.extend(bits);
            continue;
        }
        let mut span = span.clone();
        span.underline |= span.link.is_some();
        if coded(&span) {
            span.size = Some(code.into());
            span.line_height = Some(height);
            if span.link.is_none() && (names_file(&span.text) || paths::is_one(&span.text)) {
                span.link = Some(span.text.to_string());
                span.color = Some(c.link());
                span.highlight = Some(pressable(c))
            }
        }
        let joined = done.last().is_some_and(|before| {
            coded(before) != coded(&span)
                && !before.text.ends_with(char::is_whitespace)
                && !span.text.starts_with(char::is_whitespace)
        });
        let own = at..at + span.text.len();
        at = own.end;
        if marks.is_empty() {
            if !span.text.is_empty() {
                if joined {
                    span.text.to_mut().insert(0, JOINER);
                }
                done.push(span);
            }
            continue;
        }
        for (n, (range, here)) in cut(own.clone(), marks).enumerate() {
            let mut part = span.clone();
            let words = &span.text[range.start - own.start..range.end - own.start];
            part.text = if joined && n == 0 {
                format!("{JOINER}{words}").into()
            } else {
                words.to_owned().into()
            };
            // Only the ends of a box have room beside the letters.
            if range.start > own.start {
                part.padding.left = 0.
            }
            if range.end < own.end {
                part.padding.right = 0.
            }
            if let Some(here) = here {
                let (highlight, ink) = found(here, c);
                part.highlight = Some(highlight);
                part.color = ink.or(part.color)
            }
            done.push(part)
        }
    }
    done
}

impl<'a> Viewer<'a, Msg, Theme, Renderer> for Page<'a> {
    fn on_link_click(url: Uri) -> Msg {
        follow(url)
    }
    fn image(&self, settings: Settings, url: &'a Uri, _: &'a str, alt: &Text) -> El<'a> {
        let c = self.c;
        let msg = Msg::CopyLink(url.clone());
        // Explicit click only. The project reader checks every symlink and
        // rejects absolute paths and shares. Web images use the browser.
        let preview = if crate::platform::web_address(url) {
            Some(tool(
                "image",
                "Görseli tarayıcıda aç",
                Msg::OpenLink(url.clone()),
                c,
            ))
        } else if matches!(self.place, Place::Chat(_))
            && !url.contains([':', '\\'])
            && !url.starts_with('/')
            && std::path::Path::new(url)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "png" | "jpeg" | "jpg" | "gif" | "webp"
                    )
                })
        {
            Some(tool(
                "image",
                "Projedeki görseli önizle",
                crate::reader::Act::Open(url.clone()).into(),
                c,
            ))
        } else {
            None
        };
        let (words, here) = self.line(alt, settings.style, self.size - 2., self.leading);
        let words = led(words.into(), here);
        container(
            row![
                preview.unwrap_or_else(|| glyph("image", c.muted, 16.)),
                words,
                tool("link", "Resmin adresini kopyala", msg, c)
            ]
            .spacing(9)
            .align_y(Center),
        )
        .padding(Padding::ZERO.left(12).right(4))
        .style(move |_| surface(c.sunken, Color::TRANSPARENT, 10.))
        .into()
    }
    fn heading(
        &self,
        settings: Settings,
        level: &'a HeadingLevel,
        text: &'a Text,
        _: usize,
    ) -> El<'a> {
        // Each span carries a font, so the weight has to be in the style.
        let style = Style {
            font: weight(Weight::Semibold),
            ..settings.style
        };
        let larger = match level {
            HeadingLevel::H1 => 6.,
            HeadingLevel::H2 => 3.,
            HeadingLevel::H3 => 1.,
            _ => 0.,
        };
        let (line, here) = self.line(text, style, self.size + larger, 1.35);
        led(self.part(line.into()), here)
    }
    fn paragraph(&self, settings: Settings, text: &Text) -> El<'a> {
        let leading = if self.cell.is_some() {
            1.45
        } else {
            self.leading
        };
        let (line, here) = self.line(text, settings.style, self.size, leading);
        let line = self.part(line.into());
        let line = match self.cell {
            Some(width) => container(line).max_width(width).into(),
            None => line,
        };
        led(line, here)
    }
    fn code_block(
        &self,
        _: Settings,
        language: Option<&'a str>,
        code: &'a str,
        _: &'a [Text],
    ) -> El<'a> {
        self.code(language, code)
    }
    fn unordered_list(&self, settings: Settings, bullets: &'a [Bullet]) -> El<'a> {
        self.list(settings, None, bullets)
    }
    fn ordered_list(&self, settings: Settings, start: u64, bullets: &'a [Bullet]) -> El<'a> {
        self.list(settings, Some(start), bullets)
    }
    fn quote(&self, settings: Settings, contents: &'a [Item]) -> El<'a> {
        let c = self.c;
        // Only a bar of fixed width is laid out after the text it runs along.
        let bar = container(space())
            .width(2)
            .height(Fill)
            .style(move |_| surface(c.strong, Color::TRANSPARENT, 1.));
        let inner = Self {
            inset: self.inset + 16.,
            ..self.clone()
        };
        row![bar, inner.flow(settings, contents, 0.7)]
            .spacing(14)
            .height(Shrink)
            .into()
    }
    fn rule(&self, _: Settings) -> El<'a> {
        line(self.c)
    }
    fn table(&self, settings: Settings, columns: &'a [Column], rows: &'a [Row]) -> El<'a> {
        // Most tables have one column of long text. It gets more than an even
        // share, so that the table fits the page and nothing has to be scrolled.
        let count = columns.len().max(1) as f32;
        let share = match columns.len() {
            0 | 1 => 1.,
            2 => 0.62,
            3 => 0.5,
            _ => 0.4,
        };
        let cells = Page {
            cell: Some(((self.width - count * 2. * CELL) * share).max(120.)),
            size: self.size - 1.,
            ..self.clone()
        };
        let settings = Settings {
            spacing: CELL.into(),
            ..settings
        };
        let c = self.c;
        let number = self.tables.replace(self.tables.get() + 1);
        let table = container(markdown::table(&cells, settings, columns, rows))
            .style(move |_| surface(Color::TRANSPARENT, c.edge, 10.));
        let act = |save| crate::sheets::Act::Take(self.place, number, save).into();
        let out = matches!(self.place, Place::Chat(_) | Place::Pair(_)).then(|| {
            row![
                space().width(Fill),
                small_tool("table", "Excel’e aktar", act(true), false, c),
                small_tool("copy", "Tabloyu kopyala", act(false), false, c)
            ]
        });
        column![out, table].spacing(2).into()
    }
}

/// The code block with this number in reading order, and its language.
pub fn block(items: &[Item], number: usize) -> Option<(Option<&str>, &str)> {
    fn find<'a>(items: &'a [Item], left: &mut usize) -> Option<(Option<&'a str>, &'a str)> {
        items.iter().find_map(|item| match item {
            Item::CodeBlock { language, code, .. } => {
                if *left == 0 {
                    return Some((language.as_deref(), code.as_str()));
                }
                *left -= 1;
                None
            }
            Item::List { bullets, .. } => bullets.iter().find_map(|bullet| {
                let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                find(items, left)
            }),
            Item::Quote(items) => find(items, left),
            _ => None,
        })
    }
    find(items, &mut { number })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{
        Size,
        advanced::{layout::Limits, widget::Tree},
    };

    #[test]
    fn syntax_reuses_only_identical_code_and_language_and_bounds_memory() {
        let cache = Syntax::default();
        let first = Syntax::roles(Some(&cache), "let x = 1;", Some("rust"), Role::Plain);
        let same = Syntax::roles(Some(&cache), "let x = 1;", Some("rust"), Role::Plain);
        assert!(Arc::ptr_eq(&first, &same));
        let changed = Syntax::roles(Some(&cache), "let y = 2;", Some("rust"), Role::Plain);
        assert!(!Arc::ptr_eq(&first, &changed));
        let different = Syntax::roles(Some(&cache), "let y = 2;", Some("diff"), Role::Plain);
        assert!(!Arc::ptr_eq(&changed, &different));
        let empty = Syntax::default();
        let big = "+a\n-b\n".repeat(10_000);
        Syntax::roles(Some(&empty), &big, Some("diff"), Role::Plain);
        assert!(empty.0.borrow().is_none());
    }

    #[test]
    fn unlinked_paragraphs_share_the_styled_text() {
        let style = style(Ink::new(true));
        let page = markdown::Content::parse("Çalışıyor **şimdi** 🌍 ve 1/2.");
        let Item::Paragraph(words) = &page.items()[0] else {
            panic!()
        };
        let cached = words.spans(style);
        let shown = pathed(cached.clone(), style.link_color);
        assert!(Arc::ptr_eq(&cached, &shown));
        assert_eq!(written(&shown), "Çalışıyor şimdi 🌍 ve 1/2.");
    }

    #[test]
    fn a_path_across_styles_keeps_its_full_target_and_accents() {
        let style = style(Ink::new(true));
        let page = markdown::Content::parse("🦀 /tmp/**örnek**.rs ve /tmp/üç.md");
        let Item::Paragraph(words) = &page.items()[0] else {
            panic!()
        };
        let cached = words.spans(style);
        let shown = pathed(cached.clone(), style.link_color);
        assert_eq!(written(&shown), "🦀 /tmp/örnek.rs ve /tmp/üç.md");
        let links: Vec<_> = shown.iter().filter_map(|s| s.link.as_deref()).collect();
        assert_eq!(
            links,
            [
                "/tmp/örnek.rs",
                "/tmp/örnek.rs",
                "/tmp/örnek.rs",
                "/tmp/üç.md"
            ]
        );
        assert!(cached.iter().all(|s| s.link.is_none()));
    }

    #[test]
    fn code_is_found_by_its_place_in_reading_order() {
        let source = "```rust\na\n```\n\n- madde\n\n  ```sh\n  b\n  ```\n\n> ```\n> c\n> ```\n\n```py\nd\n```\n";
        let page = markdown::Content::parse(source);
        let found: Vec<_> = (0..5).map(|n| block(page.items(), n)).collect();
        assert_eq!(
            found,
            [
                Some((Some("rust"), "a\n")),
                Some((Some("sh"), "b\n")),
                Some((None, "c\n")),
                Some((Some("py"), "d\n")),
                None
            ]
        );
    }

    #[test]
    fn code_inside_a_word_keeps_its_own_typeface() {
        let page =
            markdown::Content::parse("Ayar (`HAVUZ`), dosya `a.py` ve [sayfa](https://ornek.dev).");
        let Some(Item::Paragraph(words)) = page.items().first() else {
            panic!("{:?}", page.items())
        };
        let doc = Doc::new(false, String::new());
        let page = Page::new(Ink::new(true), 16., 736., Place::Chat(0), &doc);
        let spans = finished(
            &words.spans(page.settings().style),
            face(),
            16.,
            LEADING,
            &[],
            page.c,
        );
        let texts: Vec<_> = spans
            .iter()
            .map(|s| (&*s.text, s.size.map(|v| v.0)))
            .collect();
        assert_eq!(
            texts,
            [
                ("Ayar (", None),
                ("\u{2060}HAVUZ", Some(14.)),
                ("\u{2060}), dosya ", None),
                ("a.py", Some(14.)),
                (" ve ", None),
                ("sayfa", None),
                (".", None)
            ]
        );
        // What opens is told from other words, and from other code.
        let ground = |s: &Words| s.highlight == Some(pressable(page.c));
        let told: Vec<_> = spans.iter().map(|s| (s.underline, ground(s))).collect();
        let (no, line, ground) = ((false, false), (true, false), (false, true));
        assert_eq!(told, [no, no, no, ground, no, line, no]);
    }

    #[test]
    fn formulas_in_a_sentence_are_set_and_what_is_none_stays() {
        let doc = Doc::new(false, String::new());
        let drawn = |source: &str, sought: Option<&str>| {
            let content = markdown::Content::parse(&crate::markup::whole(source));
            let Some(Item::Paragraph(words)) = content.items().first() else {
                panic!("{:?}", content.items())
            };
            let page = Page::new(Ink::new(true), 16., 736., Place::Chat(0), &doc);
            let spans = words.spans(page.settings().style);
            let all = written(&spans);
            let mark = sought.and_then(|words| Some((all.find(words)?, words.len())));
            let mark = mark.map(|(at, len)| Mark {
                at: at..at + len,
                here: true,
            });
            let marks: Vec<Mark> = mark.into_iter().collect();
            let spans = finished(&spans, face(), 16., LEADING, &marks, page.c);
            written(&spans).replace(JOINER, "")
        };
        for (source, seen) in [
            ("Alan $\\pi r^2$ olur.", "Alan πr² olur."),
            ("\\(x_1 \\le 3\\) ise", "x₁ ≤ 3 ise"),
            ("$5 ve $10, `$HOME`", "$5 ve $10, $HOME"),
            // What the letters are not enough for is shown as it was written.
            ("Bak $\\overbrace{x}$ ve", "Bak $\\overbrace{x}$ ve"),
        ] {
            assert_eq!(drawn(source, None), seen);
        }
        assert_eq!(
            drawn("Alan $\\pi r^2$ olur", Some("pi")),
            "Alan $\\pi r^2$ olur"
        );
        assert_eq!(drawn("Alan $\\pi r^2$ olur", Some("olur")), "Alan πr² olur");
    }

    #[test]
    fn code_makes_no_line_lower() {
        let r = crate::testing::renderer();
        let doc = Doc::new(false, String::new());
        let height = |source: &str| {
            let words = markdown::Content::parse(source);
            let page = Page::new(Ink::new(true), 16., 736., Place::Chat(0), &doc);
            let mut line = page.view(words.items());
            let mut tree = Tree::new(&line);
            let limits = Limits::new(Size::ZERO, Size::new(320., 9000.));
            line.as_widget_mut().layout(&mut tree, &r, &limits).size()
        };
        // Every line of the long one holds a piece of code.
        let long = "Şunu `ac` bunu ".repeat(24);
        let bare = long.replace('`', "");
        let lines = |source: &str| height(source).height / (16. * LEADING);
        assert!(lines(&bare) > 6. && lines(&long) > 6.);
        for source in ["`depo.py` içinde", "Tek `ac` satır", &long] {
            let count = lines(source);
            assert!(
                (count - count.round()).abs() < 0.01,
                "{count} lines: {source}"
            );
        }
        for head in ["# ", "## ", "### "] {
            let [code, bare] = ["`ac` komutu", "ac komutu"].map(|t| height(&format!("{head}{t}")));
            assert_eq!(code.height, bare.height, "{head}");
        }
    }

    #[test]
    fn marked_words_can_cross_from_one_typeface_into_another() {
        let page = markdown::Content::parse("Dosya `a.py` ve **kalın** söz.");
        let Some(Item::Paragraph(words)) = page.items().first() else {
            panic!("{:?}", page.items())
        };
        let c = Ink::new(true);
        let whole = words.spans(style(c));
        let mark = |words: &str, here| {
            let start = written(&whole).find(words).unwrap();
            let at = start..start + words.len();
            Mark { at, here }
        };
        let marks = [mark("ya a.p", false), mark("lın söz", true)];
        let spans = finished(&whole, face(), 16., LEADING, &marks, c);
        let texts: Vec<_> = spans
            .iter()
            .map(|s| {
                let marked = s
                    .highlight
                    .filter(|_| s.color != Some(c.term()) || !coded(s));
                (
                    &*s.text,
                    s.link.as_deref(),
                    marked.is_some(),
                    s.color == Some(c.bg),
                )
            })
            .collect();
        assert_eq!(
            texts,
            [
                ("Dos", None, false, false),
                ("ya ", None, true, false),
                ("a.p", Some("a.py"), false, false),
                ("y", Some("a.py"), false, false),
                (" ve ", None, false, false),
                ("ka", None, false, false),
                ("lın", None, true, true),
                (" söz", None, true, true),
                (".", None, false, false)
            ]
        );
        // The box around the code is cut, but not its ends.
        let room: Vec<_> = spans[2..4]
            .iter()
            .map(|s| (s.padding.left, s.padding.right))
            .collect();
        assert_eq!(room, [(2., 0.), (0., 2.)]);
        let back = |here| Some(found(here, c).0);
        assert_eq!(spans[2].highlight, back(false));
        assert_ne!(spans[3].highlight, back(false));
        assert_eq!(spans[7].highlight, back(true));
    }

    #[test]
    fn the_view_numbers_code_the_same_way() {
        let doc = Doc::new(
            false,
            "1. bir\n\n   ```\n   a\n   ```\n2. iki\n\n```\nb\n```".into(),
        );
        let page = Page::new(Ink::new(true), 16., 736., Place::Chat(0), &doc);
        let _ = page.view(doc.pieces[0].items(&doc.raw));
        assert_eq!(page.blocks.get(), 2);
        assert!(block(doc.pieces[0].items(&doc.raw), 1).is_some_and(|(_, code)| code == "b\n"));
    }
}
