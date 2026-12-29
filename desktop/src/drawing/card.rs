//! A drawing in an answer, in the place of its code.
use super::{
    Act, Kind, Why,
    store::{self, Room, Seen},
};
use crate::{
    app::{Doc, Msg},
    extra,
    kit::segmented_small,
    layer::focusable,
    navigation::{small_copying, small_tool},
    story::first_block,
    theme::{Ink, surface},
    view::{El, horiz, small},
};
use iced::{
    Alignment::Center,
    Color, ContentFit, Fill, Padding,
    widget::{button, column, container, hover, image, row, space},
};

/// A drawing does not become smaller than this: then it is moved sideways.
const LEAST: f32 = 0.64;
/// The size of the letters of a page for which formulas are made.
const LETTERS: f32 = 16.;
/// The padding of a card on both sides.
const SIDES: f32 = 32.;

/// Which blocks of code are drawings.
fn kind(language: Option<&str>) -> Option<Kind> {
    let mut words = language?.split([',', ' ', '{', ':']);
    let word = words.next()?.to_ascii_lowercase();
    match word.as_str() {
        "mermaid" | "mmd" => Some(Kind::Diagram),
        super::marks::MATH if words.next() != Some(super::marks::HALF) => Some(Kind::Formula),
        _ => None,
    }
}
/// Whether this block is the last code of the source and still being written: then the line
/// that closes it is missing.
fn open(source: &str, code: &str) -> bool {
    let bare = |line: &str| line.trim_matches([' ', '\t', '>', '\r']).to_owned();
    let lines = |text: &str| {
        let all = text.lines().rev().map(bare);
        all.skip_while(String::is_empty).collect::<Vec<_>>()
    };
    let last = |text: &str| text.lines().rev().map(bare).find(|line| !line.is_empty());
    // Nearly every block is out after one look at two lines.
    last(code).is_none_or(|end| last(source) == Some(end))
        && unclosed(source).is_some_and(|rest| lines(rest) == lines(code))
}
/// What stands behind the sign of a block that has no end.
fn unclosed(source: &str) -> Option<&str> {
    let mut begun: Option<(char, usize, usize)> = None;
    let mut at = 0;
    for whole in source.split_inclusive('\n') {
        at += whole.len();
        let line = crate::markup::inside(whole.trim_end()).trim_end();
        let Some(sign) = line.chars().next().filter(|c| "`~".contains(*c)) else {
            continue;
        };
        let many = line.chars().take_while(|c| *c == sign).count();
        begun = match begun {
            // A row of the same signs, as long as the first one and with nothing behind it.
            Some((own, least, _)) if own == sign && many >= least && line.len() == many => None,
            // "```a``` b" is code in a sentence.
            None if many >= 3 && !(sign == '`' && line[many..].contains('`')) => {
                Some((sign, many, at))
            }
            other => other,
        }
    }
    begun.map(|(_, _, from)| &source[from..])
}
/// The room before something in the middle. A picture that begins in the middle of a pixel
/// becomes blurred, so it begins a little behind the edge of one.
pub fn middle(room: f32, own: f32) -> f32 {
    let scale = crate::graphics::scale();
    (((room - own) / 2. * scale).floor().max(0.) + 0.2) / scale
}
pub struct Block<'a> {
    kind: Kind,
    key: u64,
    code: &'a str,
}
/// What the page knows about the place of the block.
pub struct Place {
    pub c: Ink,
    /// The size of its letters, and its width.
    pub size: f32,
    pub width: f32,
    pub title: String,
    pub copy: Msg,
    pub copied: bool,
}
impl<'a> Block<'a> {
    /// None for code that is only code, and for as long as it is not whole.
    pub fn new(language: Option<&str>, code: &'a str, doc: &Doc, number: usize) -> Option<Self> {
        let kind = kind(language)?;
        let piece = doc.pieces.get(number / first_block(1));
        if piece.is_some_and(|piece| open(piece.source(&doc.raw), code)) {
            return None;
        }
        let code = code.trim_end();
        Some(Self {
            kind,
            key: store::key(kind, code),
            code,
        })
    }
    fn look(&self, place: &Place) -> Seen {
        let room = match self.kind {
            Kind::Diagram => Room {
                width: (place.width - SIDES).max(80.),
                height: f32::INFINITY,
                least: LEAST,
                most: 1.,
            },
            Kind::Formula => {
                let most = place.size / LETTERS;
                Room {
                    width: place.width.max(80.),
                    height: f32::INFINITY,
                    least: LEAST * most,
                    most,
                }
            }
        };
        store::look(self.kind, self.code, room, &place.c)
    }
    /// The drawing. None while there is none, and for a reader who wants the code.
    pub fn drawn(&self, place: &Place) -> Option<El<'a>> {
        let Seen::Drawn(handle, size) = self.look(place) else {
            return None;
        };
        if store::coded(self.key) {
            return None;
        }
        let c = place.c;
        let picture: El = match handle {
            Some(handle) => image(handle)
                .width(size.width)
                .height(size.height)
                .content_fit(ContentFit::Contain)
                .into(),
            None => space().width(size.width).height(size.height).into(),
        };
        let large: Msg = Act::Open(self.key).into();
        let picture = button(picture)
            .padding(0)
            .style(|_, _| button::Style::default())
            .on_press(large.clone());
        let picture = focusable(picture.into(), large.clone());
        let wide = |room: f32| -> El<'a> {
            match size.width > room {
                true => horiz(picture),
                false => {
                    let left = middle(room, size.width);
                    container(picture).padding(Padding::ZERO.left(left)).into()
                }
            }
        };
        let expand = small_tool("expand", "Büyük aç", large, false, c);
        Some(match self.kind {
            Kind::Diagram => {
                let copy = small_copying("Kodu kopyala", place.copy.clone(), place.copied, c);
                let head = row![
                    small(place.title.clone(), c.muted),
                    space().width(Fill),
                    self.switch(c),
                    expand,
                    copy
                ]
                .spacing(2)
                .align_y(Center);
                let body = container(wide(place.width - SIDES));
                let body = body.padding(Padding::from([0., SIDES / 2.]).bottom(12));
                container(column![container(head).padding(crate::prose::CARD), body])
                    .width(Fill)
                    .style(move |_| surface(c.sunken, Color::TRANSPARENT, 10.))
                    .into()
            }
            // A formula belongs to the text, so its tools only come with the pointer.
            Kind::Formula => {
                let copy = small_copying("Kodu kopyala", place.copy.clone(), place.copied, c);
                let code = small_tool("shell", "Kodu göster", self.act(true), false, c);
                let tools = container(row![code, expand, copy].spacing(2))
                    .style(move |_| surface(c.layer, c.edge, 7.));
                let body = container(wide(place.width)).padding([4, 0]).width(Fill);
                hover(body, container(tools).align_right(Fill))
            }
        })
    }
    fn act(&self, coded: bool) -> Msg {
        Act::Switch(self.key, coded).into()
    }
    /// Between the drawing and its code. Nothing when there is only code.
    pub fn switch(&self, c: Ink) -> El<'a> {
        let coded = store::coded(self.key);
        let sides = [
            ("Çizim", !coded, self.act(false)),
            ("Kod", coded, self.act(true)),
        ];
        segmented_small(sides, c)
    }
    /// The same over its code, once it is known that there is a drawing.
    pub fn choice(&self, c: Ink) -> Option<El<'a>> {
        store::coded(self.key).then(|| self.switch(c))
    }
    /// The line below the code that says why nothing is drawn.
    pub fn why(&self, place: &Place) -> Option<El<'a>> {
        let Seen::Cannot(why) = self.look(place) else {
            return None;
        };
        let words = match (self.kind, why) {
            (Kind::Diagram, Why::Unknown) => "Bu tür şema burada çizilemiyor.",
            (Kind::Diagram, Why::Broken) => "Şema çizilemedi, kodu görünüyor.",
            (Kind::Diagram, Why::Large) => "Şema çizmek için çok büyük.",
            (Kind::Formula, _) => "Formül çizilemedi, kodu görünüyor.",
        };
        let line = container(small(words, place.c.muted));
        Some(line.padding(Padding::from([0, 16]).bottom(12)).into())
    }
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Drawing(act).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_block_can_be_open() {
        for (source, code, is) in [
            ("```mermaid\nA\nend\n", "A\nend\n", true),
            (
                "```mermaid\nA\nend\n```\n\n```mermaid\nB\nend",
                "A\nend\n",
                false,
            ),
            ("> ```mermaid\n> A\n>   end", "A\n  end", true),
            (
                "```mermaid\nA\nend\n```\n\n```mermaid\nB\nend",
                "B\nend",
                true,
            ),
            ("```mermaid\nA\nend\n```\n", "A\nend\n", false),
            ("- x\n  ```mermaid\n  A\n  ```", "A\n", false),
            ("````mermaid\nA\n```\n", "A\n```\n", true),
            ("```a``` söz", "", false),
            ("$$\nx = 5\n$$\n\nx = 5", "x = 5", false),
        ] {
            assert_eq!(open(source, code), is, "{source}");
        }
        assert_eq!(kind(Some("math")), Some(Kind::Formula));
        assert_eq!(kind(Some("math open")), None);
    }
}
