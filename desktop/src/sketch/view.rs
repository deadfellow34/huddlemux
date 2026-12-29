//! The page to draw on: the tools, a line about the chosen one, and the picture.
use super::{
    Act, Draft, FIELD, Sketch,
    canvas::Canvas,
    shape::{INKS, Thick, Tool},
};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    kit::{self, Look, empty, press, press_small, tip},
    layer::focusable,
    navigation::{toggle, tool},
    theme::{Ink, control, surface},
    view::{El, glyph, line, small},
};
use iced::{
    Alignment::Center,
    Border, Color, Fill, Padding,
    widget::{Row, button, column, container, opaque, row, space, tooltip},
};

const BAR: f32 = 50.;
const HINT: f32 = 46.;
/// Room around the picture.
const EDGE: f32 = 20.;

fn rule<'a>(c: Ink) -> El<'a> {
    container(space().width(1).height(22))
        .style(move |_| surface(c.edge, Color::TRANSPARENT, 0.))
        .into()
}
/// A small button whose face is drawn here.
fn pick<'a>(face: impl Into<El<'a>>, hint: &'a str, act: Act, on: bool) -> El<'a> {
    let msg = Msg::from(act);
    let face = button(container(face).center(28))
        .padding(0)
        .style(move |theme, state| control(theme, state, on))
        .on_press(msg.clone());
    tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
}
fn swatch<'a>([r, g, b]: [u8; 3], on: bool, c: Ink) -> El<'a> {
    let own = Color::from_rgb8(r, g, b);
    let edge = if on { c.fg } else { c.strong };
    let side = if on { 18. } else { 14. };
    container(space().width(side).height(side))
        .style(move |_| iced::widget::container::Style {
            background: Some(own.into()),
            border: Border::default()
                .rounded(side / 2.)
                .width(if on { 2. } else { 1. })
                .color(edge),
            ..Default::default()
        })
        .into()
}
fn bar_of<'a>(height: f32, on: bool, c: Ink) -> El<'a> {
    let ink = if on { c.fg } else { c.muted };
    container(space().width(15).height(height))
        .style(move |_| surface(ink, Color::TRANSPARENT, height / 2.))
        .into()
}
impl Tool {
    /// What to do with the pointer now.
    fn how(self) -> &'static str {
        match self {
            Self::Arrow => "Göstermek istediğin yere doğru sürükle.",
            Self::Frame => "Bir köşeden öbürüne sürükle.",
            Self::Pen => "Basılı tutup çiz.",
            Self::Words => "Yazının duracağı yere tıkla.",
            Self::Number => "Tıkladığın yere sıradaki numara konur.",
            Self::Blur => {
                "Okunmaması gereken yerin üstünden sürükle. Gönderilen görselden tümüyle silinir."
            }
            Self::Crop => "Kalacak yeri sürükleyerek seç.",
        }
    }
}
impl Sketch {
    fn tools(&self, c: Ink) -> El<'_> {
        let tools = Tool::ALL.map(|own| {
            let on = self.tool == own;
            toggle(own.sign(), own.hint(), Act::Tool(own).into(), on, c)
        });
        let inks = INKS.iter().enumerate().map(|(i, (ink, name))| {
            let on = self.ink == i;
            pick(swatch(*ink, on, c), name, Act::Ink(i), false)
        });
        let widths = Thick::ALL.iter().enumerate().map(|(i, (thick, name))| {
            let on = self.thick == *thick;
            pick(
                bar_of(2. + 2.5 * i as f32, on, c),
                name,
                Act::Thick(*thick),
                on,
            )
        });
        // They keep their place, also when there is nothing to take back.
        let step = |on: bool, sign: &str, hint: &'static str, act: Act| match on {
            true => tool(sign, hint, act.into(), c),
            false => container(glyph(sign, c.strong, 18.)).center(34).into(),
        };
        let undo = !self.past.is_empty() || self.draft.is_some();
        let undo = step(undo, "undo", "Geri al (Ctrl+Z)", Act::Undo);
        let redo = step(!self.next.is_empty(), "redo", "Yinele (Ctrl+Y)", Act::Redo);
        let bar = row![
            Row::with_children(tools).spacing(1),
            rule(c),
            Row::with_children(inks),
            rule(c),
            Row::with_children(widths).spacing(1),
            rule(c),
            row![undo, redo],
            space().width(Fill),
            press("Vazgeç", Look::Outline, Some(Act::Leave.into())),
            press("Bitti", Look::Primary, Some(Act::Done.into()))
        ];
        let bar = bar.spacing(8).align_y(Center).height(BAR);
        container(bar).padding([0, 10]).into()
    }
    /// The line below the tools: a question, the field for words, or what to do.
    fn below(&self, c: Ink) -> El<'_> {
        let content: El<'_> = if self.leaves {
            row![
                text("Çizdiklerin silinsin mi?").size(13.5).color(c.fg),
                space().width(Fill),
                press_small("Çizmeye dön", Look::Outline, Some(Act::Stay.into())),
                press_small("Sil ve kapat", Look::Danger, Some(Act::Drop.into()))
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        } else if let Some(Draft::Words(_, words)) = &self.draft {
            let field = kit::field("Yazını yaz, Enter ile bitir", words)
                .id(FIELD)
                .size(13.5)
                .padding([6, 10])
                .on_input(|words| Act::Write(words).into())
                .on_submit(Act::Written.into());
            container(field).max_width(560).into()
        } else {
            let (w, h) = (self.crop().w, self.crop().h);
            row![
                small(self.tool.how(), c.muted),
                space().width(Fill),
                small(format!("{w} × {h}"), c.muted)
            ]
            .align_y(Center)
            .into()
        };
        container(content)
            .height(HINT)
            .align_y(Center)
            .padding(Padding::from([0, 14]))
            .into()
    }
    fn page(&self, room: (f32, f32), c: Ink) -> El<'_> {
        let scale = crate::graphics::scale();
        // One point of the window for each of the picture is the most, or a small one
        // would be only a blot.
        let room = (room.0.max(40.) * scale, room.1.max(40.) * scale);
        match self.drawing(room, scale) {
            Some((mosaic, look)) => Canvas {
                mosaic,
                look,
                scale,
                tool: self.tool,
                crop: self.cropping(),
                writes: matches!(self.draft, Some(Draft::Words(..))),
            }
            .into(),
            None if self.unreadable => empty(
                "image",
                "Bu görsel burada açılamıyor",
                "Dosya taşınmış, bozulmuş ya da çok büyük olabilir.",
                None,
                c,
            ),
            None => space().width(Fill).height(Fill).into(),
        }
    }
}
impl App {
    pub(crate) fn sketch_card<'a>(&'a self, sketch: &'a Sketch, c: Ink) -> El<'a> {
        let room = (
            self.width - 2. * EDGE,
            self.height - BAR - HINT - 2. - 2. * EDGE,
        );
        let page = container(sketch.page(room, c))
            .center(Fill)
            .style(move |_| surface(c.sunken, Color::TRANSPARENT, 0.));
        let body = column![sketch.tools(c), line(c), sketch.below(c), line(c), page];
        opaque(
            container(body)
                .width(Fill)
                .height(Fill)
                .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.)),
        )
    }
}
