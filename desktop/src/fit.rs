//! One line of text that ends with "…" when it does not fit. iced 0.14 can
//! only clip a line, and counting characters cuts too early or too late in a
//! proportional font.
use crate::app::Msg;
use iced::{
    Color, Element, Font, Length, Pixels, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        self, Layout, Widget, layout, mouse, renderer,
        text::{self, Paragraph as _, Renderer as _, paragraph::Plain},
        widget::{Operation, Tree, tree},
    },
    alignment,
};
use std::{borrow::Cow, cell::RefCell, ops::Range};

type Paragraph = <Renderer as text::Renderer>::Paragraph;

pub struct Fit {
    content: String,
    size: f32,
    width: Length,
    font: Option<Font>,
    color: Option<Color>,
    lit: Option<(Range<usize>, Color)>,
    /// The letters are drawn this much lower.
    drop: f32,
}
pub fn fit(content: impl Into<String>) -> Fit {
    let content = content.into();
    let told = match crate::lang::say(&content) {
        Cow::Owned(told) => Some(told),
        Cow::Borrowed(_) => None,
    };
    line(told.unwrap_or(content))
}
/// The same for what is not ours: a chat, a file, a branch. See [`crate::lang::name`].
pub fn own(content: impl Into<String>) -> Fit {
    line(crate::lang::name(&content.into()).into_owned())
}
/// A literal value, even if it happens to match a translated label.
pub fn raw(content: impl Into<String>) -> Fit {
    line(content.into())
}
fn line(content: String) -> Fit {
    Fit {
        content,
        size: 14.,
        width: Length::Shrink,
        font: None,
        color: None,
        lit: None,
        drop: 0.,
    }
}
impl Fit {
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    pub fn font(mut self, font: Font) -> Self {
        self.font = Some(font);
        self
    }
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
    /// Centred in a row beside text of this size in the face of the window, its letters stand
    /// on the same line as those. Call it after the size and the font.
    pub fn beside(mut self, size: f32) -> Self {
        let own = middle(self.size, self.font.unwrap_or_else(crate::theme::face));
        // Whole pixels at the usual scale keep the letters sharp.
        self.drop = (middle(size, crate::theme::face()) - own).clamp(-4., 4.);
        self
    }
    /// Gives a part of the line a colour of its own.
    pub fn lit(mut self, part: Range<usize>, color: Color) -> Self {
        // The words may be others now than the ones that were searched.
        self.lit = self.content.get(part.clone()).map(|_| (part, color));
        self
    }
}

/// How far below the middle of its line the letters of a face stand. Each face divides the
/// line in its own way: with Consolas they stand more than 2 px higher than with Segoe UI.
fn middle(size: f32, font: Font) -> f32 {
    thread_local! {
        static KNOWN: RefCell<Vec<(f32, Font, f32)>> = const { RefCell::new(Vec::new()) };
    }
    let find = |known: &RefCell<Vec<(f32, Font, f32)>>| {
        let known = known.borrow();
        let same = known.iter().find(|(s, f, _)| (*s, *f) == (size, font));
        same.map(|(.., drop)| *drop)
    };
    if let Some(drop) = KNOWN.with(find) {
        return drop;
    }
    let line = Paragraph::with_text(text::Text {
        content: "x",
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: Default::default(),
        font,
        align_x: Default::default(),
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    });
    let base = line.buffer().layout_runs().next().map(|run| run.line_y);
    let drop = base.map_or(0., |base| base - line.min_height() / 2.);
    KNOWN.with_borrow_mut(|known| known.push((size, font, drop)));
    drop
}

/// The width of one line, outside of a widget.
pub fn measure(words: &str, size: f32, font: Font) -> f32 {
    measure_raw(&crate::lang::say(words), size, font)
}
/// Measure the literal label displayed by `raw`, including user folder names.
pub(crate) fn measure_raw(words: &str, size: f32, font: Font) -> f32 {
    Paragraph::with_text(text::Text {
        content: words,
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: Default::default(),
        font,
        align_x: Default::default(),
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    })
    .min_width()
}

/// What the drawn line was made from. Shaping a title again for every frame
/// of a scroll would cost more than the rest of the row.
#[derive(Default)]
struct State {
    content: String,
    room: f32,
    line: Plain<Paragraph>,
    lit: Option<(Range<usize>, Color)>,
    /// The same line with the part that has its own colour.
    colored: Option<Paragraph>,
}

/// The longest start of `content` that fits with "…" after it, for a measure
/// that grows with the text. Never cuts inside a character.
fn shorten(content: &str, fits: impl Fn(&str) -> bool) -> String {
    let ends: Vec<usize> = content.char_indices().map(|(i, _)| i).collect();
    let cut = |n: usize| {
        let end = ends.get(n).copied().unwrap_or(content.len());
        format!("{}…", content[..end].trim_end())
    };
    let (mut low, mut high) = (0, ends.len());
    while low < high {
        let middle = (low + high).div_ceil(2);
        if fits(&cut(middle)) {
            low = middle
        } else {
            high = middle - 1
        }
    }
    cut(low)
}

impl Fit {
    fn text<C>(&self, content: C, font: Font) -> text::Text<C, Font> {
        text::Text {
            content,
            bounds: Size::INFINITE,
            size: Pixels(self.size),
            line_height: text::LineHeight::default(),
            font,
            align_x: text::Alignment::Left,
            align_y: alignment::Vertical::Top,
            shaping: text::Shaping::default(),
            wrapping: text::Wrapping::None,
        }
    }
    fn shape(&self, state: &mut State, room: f32, r: &Renderer) {
        let font = self.font.unwrap_or_else(|| r.default_font());
        let raw = state.line.raw();
        if state.content == self.content
            && state.room == room
            && state.lit == self.lit
            && raw.size() == Pixels(self.size)
            && raw.font() == font
        {
            return;
        }
        state.content.clone_from(&self.content);
        state.room = room;
        state.lit.clone_from(&self.lit);
        let measure = |s: &str| Paragraph::with_text(self.text(s, font)).min_width() <= room;
        state.line.update(self.text(self.content.as_str(), font));
        let mut shown = self.content.as_str();
        let short;
        if state.line.min_width() > room {
            short = shorten(shown, measure);
            state.line.update(self.text(short.as_str(), font));
            shown = &short
        }
        state.colored = self.lit.as_ref().map(|(part, color)| {
            // What was cut off ends before the mark of a short line.
            let all = shown.len()
                - if shown == self.content {
                    0
                } else {
                    '…'.len_utf8()
                };
            let (from, to) = (part.start.min(all), part.end.min(all));
            let spans: [text::Span<'_, (), Font>; 3] = [
                text::Span::new(&shown[..from]),
                text::Span::new(&shown[from..to]).color(*color),
                text::Span::new(&shown[to..]),
            ];
            Paragraph::with_spans(self.text(&spans[..], font))
        })
    }
}
impl Widget<Msg, Theme, Renderer> for Fit {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        layout::sized(limits, self.width, Length::Shrink, |limits| {
            self.shape(state, limits.max().width, r);
            state.line.min_bounds()
        })
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        advanced::widget::text::draw(
            r,
            style,
            layout.bounds() + Vector::new(0., self.drop),
            state.colored.as_ref().unwrap_or(state.line.raw()),
            advanced::widget::text::Style { color: self.color },
            viewport,
        );
    }
    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _r: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.text(None, layout.bounds(), &self.content);
    }
}
impl From<Fit> for Element<'_, Msg> {
    fn from(line: Fit) -> Self {
        Self::new(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character is one unit wide.
    fn within(room: usize) -> impl Fn(&str) -> bool {
        move |s| s.chars().count() <= room
    }

    #[test]
    fn a_long_line_ends_with_an_ellipsis_and_uses_all_the_room() {
        assert_eq!(shorten("Kargo takip hatası", within(10)), "Kargo tak…");
        assert_eq!(shorten("İğdır şubesi", within(5)), "İğdı…");
        // No space is left in front of the mark.
        assert_eq!(shorten("Kargo takip", within(7)), "Kargo…");
    }

    #[test]
    fn code_stands_on_the_same_line_as_the_words_beside_it() {
        let (words, code) = (crate::theme::face(), crate::theme::mono());
        let line = fit("a").size(12.5).font(code).beside(13.);
        assert!((middle(12.5, code) + line.drop - middle(13., words)).abs() < 0.01);
        assert_eq!(fit("a").size(13.).beside(13.).drop, 0.);
        // The faces of Windows, by the numbers in their files: how much of a line stands over
        // and under the letters. This is the gap that was seen there.
        let middle = |over: f32, under: f32, size: f32| (over - under) / 2. * size;
        let segoe = middle(2210. / 2048., 514. / 2048., 13.);
        let consolas = middle(1521. / 2048., 527. / 2048., 12.5);
        assert!((2.0..2.6).contains(&(segoe - consolas)));
    }

    #[test]
    fn no_room_still_leaves_the_mark() {
        assert_eq!(shorten("Kargo", within(1)), "…");
        assert_eq!(shorten("Kargo", within(0)), "…");
        assert_eq!(shorten("", within(3)), "…");
    }

    #[test]
    fn a_character_of_several_bytes_is_never_split() {
        let title = "🚚 şşş 🚚🚚🚚";
        for room in 0..12 {
            let short = shorten(title, within(room));
            assert!(short.ends_with('…'));
            assert!(title.starts_with(short.trim_end_matches('…')), "{short}");
        }
    }
}
