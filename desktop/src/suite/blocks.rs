//! What the pages of the tools are made of, so that all of them look alike. Rows of settings
//! and their cards come from `kit`.
use crate::{
    app::Msg,
    kit::{self, heading, ink, sheet},
    lang::say,
    theme::{Ink, RADIUS, control, mono, surface, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::{Fill, Shrink},
    Padding,
    font::Weight,
    widget::{Column, Row, button, column, container, row, text},
};

/// Around each row of a list.
const INSET: Padding = Padding {
    top: 9.,
    right: 12.,
    bottom: 9.,
    left: 14.,
};

/// A part of a page: its name, what stands at the end of that line, and its rows on a card.
pub(super) fn part<'a>(
    title: impl Into<String>,
    end: Option<El<'a>>,
    rows: impl IntoIterator<Item = El<'a>>,
    c: Ink,
) -> El<'a> {
    let head = row![container(heading(title, c)).width(Fill), end];
    let head = head.spacing(10).align_y(Center);
    column![head, sheet(rows, INSET, c)].spacing(8).into()
}
/// Rows on a card without a name.
pub(super) fn rows<'a>(rows: impl IntoIterator<Item = El<'a>>, c: Ink) -> El<'a> {
    sheet(rows, INSET, c)
}
/// Fields that belong together, on one card.
pub(super) fn form<'a>(fields: impl IntoIterator<Item = Option<El<'a>>>, c: Ink) -> El<'a> {
    let fields = Column::with_children(fields.into_iter().flatten());
    container(fields.spacing(12))
        .padding(14)
        .width(Fill)
        .style(move |_| surface(c.layer, c.edge, 12.))
        .into()
}
/// How much stands under the name of a part.
pub(super) fn count<'a>(n: usize, c: Ink) -> El<'a> {
    small(n.to_string(), c.muted)
}

/// What the title of a row is.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Words of ours, which have another language too.
    Ours,
    /// The name of a file, a branch or a chat.
    Own,
    /// A path or a command.
    Code,
    /// What somebody has written. It may be longer than a line.
    Text,
}
/// One thing of a list: a sign, its name, a quiet line below, how it stands, and what can be
/// done with it.
pub(super) struct Item<'a> {
    lead: Option<El<'a>>,
    title: String,
    kind: Kind,
    note: Option<El<'a>>,
    state: Option<El<'a>>,
    acts: Vec<El<'a>>,
    /// Where a press on the row leads.
    opens: Option<Msg>,
}
impl<'a> Item<'a> {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            lead: None,
            title: title.into(),
            kind: Kind::Ours,
            note: None,
            state: None,
            acts: Vec::new(),
            opens: None,
        }
    }
    /// A name that is not ours is never translated and stays on one line.
    pub fn own(title: impl Into<String>) -> Self {
        Self {
            kind: Kind::Own,
            ..Self::new(title)
        }
    }
    pub fn code(title: impl Into<String>) -> Self {
        Self {
            kind: Kind::Code,
            ..Self::new(title)
        }
    }
    pub fn text(title: impl Into<String>) -> Self {
        Self {
            kind: Kind::Text,
            ..Self::new(title)
        }
    }
    pub fn sign(self, name: &str, tone: Color) -> Self {
        self.lead(glyph(name, tone, 16.))
    }
    pub fn lead(mut self, lead: El<'a>) -> Self {
        self.lead = Some(lead);
        self
    }
    pub fn note(mut self, note: impl Into<String>, c: Ink) -> Self {
        let note = note.into();
        self.note = (!note.is_empty()).then(|| small(note, c.muted));
        self
    }
    /// The same for words that are not ours. They stay on one line.
    pub fn own_note(mut self, note: impl Into<String>, c: Ink) -> Self {
        let note = note.into();
        let line = |note| crate::fit::raw(note).size(12.5).color(c.muted).width(Fill);
        self.note = (!note.is_empty()).then(|| line(note).into());
        self
    }
    pub fn state(mut self, words: impl Into<String>, tone: Color) -> Self {
        self.state = Some(small(words, tone));
        self
    }
    pub fn end(mut self, end: impl Into<El<'a>>) -> Self {
        self.state = Some(end.into());
        self
    }
    /// The whole row leads there, and a sign at its end says so.
    pub fn opens(mut self, msg: impl Into<Option<Msg>>) -> Self {
        self.opens = msg.into();
        self
    }
    pub fn act(mut self, act: El<'a>) -> Self {
        self.acts.push(act);
        self
    }
    pub fn maybe(self, act: Option<El<'a>>) -> Self {
        match act {
            Some(act) => self.act(act),
            None => self,
        }
    }
    pub fn view(self, c: Ink) -> El<'a> {
        let line = |title: crate::fit::Fit| title.size(14.).color(c.fg).width(Fill);
        let title: El<'a> = match self.kind {
            Kind::Ours => line(crate::fit::fit(self.title))
                .font(weight(Weight::Medium))
                .into(),
            Kind::Own => line(crate::fit::raw(self.title))
                .font(weight(Weight::Medium))
                .into(),
            Kind::Code => line(crate::fit::raw(self.title))
                .size(12.5)
                .font(mono())
                .into(),
            Kind::Text => crate::lang::own(self.title)
                .size(13.5)
                .line_height(1.4)
                .color(c.fg)
                .width(Fill)
                .into(),
        };
        let words = column![title, self.note].spacing(3).width(Fill);
        let lead = self.lead.map(|lead| container(lead).center_x(20));
        let acts = (!self.acts.is_empty())
            .then(|| Row::with_children(self.acts).spacing(6).align_y(Center));
        let Some(msg) = self.opens else {
            return row![lead, words, self.state, acts]
                .spacing(12)
                .align_y(Center)
                .into();
        };
        let further = || glyph("next", c.muted, 13.);
        let inside = acts.is_none().then(further);
        let face = row![lead, words, self.state, inside];
        let face = button(face.spacing(12).align_y(Center))
            .padding([4, 6])
            .width(Fill)
            .style(|theme, status| control(theme, status, false))
            .on_press(msg.clone());
        let face = crate::layer::focusable(face.into(), msg.clone());
        let beyond = acts.is_some().then(|| {
            let sign = container(further()).center_y(Fill);
            iced::widget::mouse_area(sign.height(28)).on_press(msg)
        });
        row![face, acts, beyond].spacing(10).align_y(Center).into()
    }
}

/// Nothing is there yet: why, in one sentence, and what to do about it.
pub(super) fn nothing<'a>(
    sign: &str,
    words: impl Into<String>,
    action: Option<El<'a>>,
    c: Ink,
) -> El<'a> {
    let words = crate::lang::text(words.into())
        .size(13.5)
        .line_height(1.45)
        .color(c.muted)
        .center();
    let words = container(words).max_width(440);
    let inside = column![glyph(sign, c.strong, 24.), words, action];
    container(inside.spacing(12).align_x(Center))
        .center_x(Fill)
        .padding([30, 20])
        .style(move |_| surface(c.layer, c.edge, 12.))
        .into()
}
/// Something went wrong: what, in plain words, and a way out of it.
pub(super) fn trouble<'a>(words: impl Into<String>, way: Option<El<'a>>, c: Ink) -> El<'a> {
    told("warn", c.red, words, way, c)
}
/// The same for something that only has to be known.
pub(super) fn told<'a>(
    sign: &'static str,
    tone: Color,
    words: impl Into<String>,
    way: Option<El<'a>>,
    c: Ink,
) -> El<'a> {
    let words = iced_selection::text(say(&words.into()).into_owned())
        .size(13)
        .line_height(1.4)
        .wrapping(text::Wrapping::WordOrGlyph)
        .style(ink(c.fg))
        .width(Fill);
    let sign = container(glyph(sign, tone, 16.));
    container(row![sign, words, way].spacing(12).align_y(Center))
        .padding([11, 14])
        .width(Fill)
        .style(move |_| surface(tone.scale_alpha(0.08), tone.scale_alpha(0.3), 12.))
        .into()
}
/// An answer is on its way.
pub(super) fn waits<'a>(words: impl Into<String>, c: Ink) -> El<'a> {
    let words = row![glyph("clock", c.muted, 15.), small(words, c.muted)];
    container(words.spacing(9).align_y(Center))
        .padding([14, 14])
        .width(Fill)
        .style(move |_| surface(c.layer, c.edge, 12.))
        .into()
}
/// A quiet sentence under a part.
pub(super) fn hint<'a>(words: impl Into<String>, c: Ink) -> El<'a> {
    small(words, c.muted)
}
/// What a program has printed. It can be selected, and long ones scroll in their box.
pub(super) fn output<'a>(words: impl Into<String>, height: f32, c: Ink) -> El<'a> {
    let words = iced_selection::text(words.into())
        .size(12.5)
        .line_height(1.45)
        .font(mono())
        .wrapping(text::Wrapping::WordOrGlyph)
        .style(ink(c.fg))
        .width(Fill);
    let words = container(words).padding([10, 12]);
    container(kit::scroll(words).height(Shrink))
        .max_height(height)
        .width(Fill)
        .style(move |_| surface(c.sunken, c.edge, RADIUS))
        .into()
}
/// What something is set to where it is only told.
pub(super) fn fact<'a>(name: impl Into<String>, value: impl Into<String>, c: Ink) -> El<'a> {
    known(name.into(), value.into(), weight(Weight::Normal), c)
}
/// A [`fact`] whose value is a command or another word of a program.
pub(super) fn command<'a>(name: impl Into<String>, value: impl Into<String>, c: Ink) -> El<'a> {
    known(name.into(), value.into(), mono(), c)
}
fn known<'a>(name: String, value: String, font: iced::Font, c: Ink) -> El<'a> {
    let value = if value.is_empty() {
        "—".into()
    } else {
        value
    };
    let value = crate::fit::raw(value).size(13.).font(font).color(c.fg);
    let name = crate::lang::text(name).size(13.5).color(c.muted);
    row![container(name).width(190), value.width(Fill)]
        .spacing(12)
        .align_y(Center)
        .into()
}
/// Fields beside each other where there is room, one below the other where not.
pub(super) fn beside<'a>(room: f32, all: Vec<El<'a>>) -> El<'a> {
    match room >= 520. {
        true => Row::with_children(all.into_iter().map(|one| container(one).width(Fill).into()))
            .spacing(12)
            .into(),
        false => Column::with_children(all).spacing(12).into(),
    }
}
/// The name over something that is no field.
pub(super) fn name<'a>(title: &'static str, below: impl Into<El<'a>>, c: Ink) -> El<'a> {
    let title = crate::lang::text(title).size(12).color(c.muted);
    column![title.font(weight(Weight::Medium)), below.into()]
        .spacing(6)
        .into()
}
/// Changed lines whose place in the file nobody has told, in the colours of the Git page.
pub(super) fn changes<'a>(lines: &str, c: Ink) -> El<'a> {
    const SHOWN: usize = 400;
    let all = lines
        .lines()
        .filter(|line| !line.starts_with("\\ No newline"));
    let one = |line: &str| {
        let (tone, ink) = match line.as_bytes().first() {
            Some(b'+') => (c.success.scale_alpha(0.13), c.fg),
            Some(b'-') => (c.red.scale_alpha(0.13), c.fg),
            _ => (Color::TRANSPARENT, c.muted),
        };
        // Where a part begins is told in signs for programs.
        let line = if line.starts_with("@@") { "⋯" } else { line };
        let line = crate::lang::own(line.replace('\t', "    "))
            .size(12.5)
            .font(mono())
            .color(ink)
            .wrapping(text::Wrapping::WordOrGlyph);
        container(line)
            .padding([1, 10])
            .width(Fill)
            .style(move |_| surface(tone, Color::TRANSPARENT, 0.))
            .into()
    };
    let lines = Column::with_children(all.take(SHOWN).map(one));
    container(lines)
        .padding([6, 1])
        .width(Fill)
        .style(move |_| surface(c.sunken, c.edge, RADIUS))
        .into()
}
/// The name of an assistant by the word that files and records know it by.
pub(super) fn agent(word: &str) -> &str {
    match huddlemux_core::model::Provider::parse(word) {
        Ok(provider) => crate::view::provider_name(provider),
        Err(_) => word,
    }
}
/// The way through a list that comes in parts.
pub(super) fn pager<'a>(
    shown: std::ops::Range<u64>,
    total: u64,
    before: Option<Msg>,
    after: Option<Msg>,
    c: Ink,
) -> El<'a> {
    let words = format!("{}–{} / {total}", shown.start + 1, shown.end.min(total));
    row![
        kit::press_small("Önceki", kit::Look::Outline, before),
        small(words, c.muted),
        kit::press_small("Sonraki", kit::Look::Outline, after)
    ]
    .spacing(10)
    .align_y(Center)
    .into()
}
/// How big something is, in the unit that fits.
pub(super) fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    let mut value = bytes as f64 / 1024.;
    let mut unit = 0;
    while value >= 1000. && unit + 1 < UNITS.len() {
        value /= 1024.;
        unit += 1;
    }
    let told = match (unit, value < 10.) {
        (0, _) => format!("{}", (value.ceil() as u64).max(u64::from(bytes > 0))),
        (_, true) => format!("{value:.1}"),
        (_, false) => format!("{value:.0}"),
    };
    format!("{} {}", point(told), UNITS[unit])
}
/// A number with the sign for its fraction that the language uses.
pub(super) fn point(number: String) -> String {
    match crate::lang::english() {
        true => number,
        false => number.replace('.', ","),
    }
}

#[test]
fn a_size_is_told_in_the_unit_that_fits() {
    let told = [0, 300, 40 * 1024, 5 << 20, 1 << 30].map(size);
    assert_eq!(told, ["0 KB", "1 KB", "40 KB", "5,0 MB", "1,0 GB"]);
}
/// Columns of text that stand below each other only while no line is broken.
pub(super) fn columns<'a>(words: &str, height: f32, c: Ink) -> El<'a> {
    let words = iced_selection::text(words.to_owned())
        .size(12.5)
        .line_height(1.5)
        .font(mono())
        .wrapping(text::Wrapping::None)
        .style(ink(c.fg));
    let words = container(words).padding([10, 12]);
    container(kit::scroll_both(words).width(Fill))
        .max_height(height)
        .width(Fill)
        .style(move |_| surface(c.sunken, c.edge, RADIUS))
        .into()
}
