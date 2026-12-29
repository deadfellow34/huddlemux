//! The window: one picture, and the words on its panel.
use crate::{
    app::{Action, App, Work},
    icon::{Icon, icon},
    install::TARGET,
    keys::Control,
    layout::{BUTTON, INSET},
    picture::{Tone, lens::Plate},
    theme::{self, QUIET, TEXT},
    words::Line,
};
use iced::{
    Alignment::Center,
    ContentFit, Element, Fill, Padding,
    font::Weight,
    widget::{
        button, column, container, image, pin, progress_bar, rich_text, row, space, span, stack,
        text,
    },
};

mod details;
mod options;

pub type El<'a> = Element<'a, Action>;

pub fn view(app: &App) -> El<'_> {
    let frame = app.frame(app.paint.canvas);
    let words = place(panel(app), frame.panel);
    let press = app
        .primary()
        .map(|(word, action)| place(primary(word, action, app.tone()), frame.button));
    let ring = (app.focus == Some(Control::Primary)).then(|| {
        let ring = container(space()).style(theme::around);
        place(ring.width(Fill).height(Fill), frame.button.grown(4.0))
    });
    container(stack![picture(app), words, press, ring])
        .width(Fill)
        .height(Fill)
        .style(|_| container::background(theme::GROUND).color(TEXT))
        .into()
}
fn place<'a>(what: impl Into<El<'a>>, plate: Plate) -> El<'a> {
    let what = container(what).width(plate.width).height(plate.height);
    pin(what).x(plate.x).y(plate.y).into()
}
fn picture(app: &App) -> El<'_> {
    let Some(picture) = &app.paint.picture else {
        return space().into();
    };
    // Pixel for pixel, except while the window is being resized.
    let filter = match picture.wish.canvas == app.paint.canvas {
        true => image::FilterMethod::Nearest,
        false => image::FilterMethod::Linear,
    };
    image(&picture.handle)
        .width(Fill)
        .height(Fill)
        .content_fit(ContentFit::Fill)
        .filter_method(filter)
        .into()
}

fn panel(app: &App) -> El<'_> {
    let open = match &app.work {
        None if app.options => Some(options::view(app)),
        Some(work) if app.details => Some(details::view(app, work)),
        _ => None,
    };
    let going = app.work.as_ref().filter(|work| work.end.is_none());
    let bar = going.map(|work| {
        let bar = progress_bar(0.0..=1.0, work.shown).girth(3);
        container(bar.style(theme::progress)).padding(Padding::ZERO.top(20))
    });
    // What is open takes the room that is left, and without it the room stays empty.
    let middle = container(open).height(Fill).width(Fill);
    column![inset(head(app)), bar.map(inset), middle, foot(app)]
        .padding(Padding::from(INSET).left(INSET - RING))
        .into()
}
/// What can be pressed starts this much further left than the words, so that there is room for
/// the ring of the keyboard and all words still stand in one line.
pub const RING: f32 = 8.0;
fn inset<'a>(what: impl Into<El<'a>>) -> El<'a> {
    container(what).padding(Padding::ZERO.left(RING)).into()
}

fn head(app: &App) -> El<'_> {
    let title = span(app.title())
        .size(30)
        .font(theme::font(Weight::Semibold));
    let version = [span("  "), span(TARGET)].map(|part| part.size(15).color(QUIET));
    let version = version.into_iter().filter(|_| app.work.is_none());
    let title: Vec<text::Span<'_, ()>> = std::iter::once(title).chain(version).collect();
    let title = rich_text(title).line_height(1.2);
    let scale = app.paint.canvas.scale();
    let lines = app.lines().into_iter().enumerate();
    let lines = lines.map(|(i, line)| said(i, line, scale));
    column![title, column(lines).spacing(1)].spacing(8).into()
}
/// The first line is the message. What follows is a little quieter, unless something is wrong.
fn said<'a>(at: usize, line: Line, scale: f32) -> El<'a> {
    let color = if line.bad || at == 0 { TEXT } else { QUIET };
    let words = text(line.text).size(15).line_height(1.45).color(color);
    let sign = line.bad.then(|| icon(Icon::Alert, scale));
    row![sign, words].spacing(8).align_y(Center).into()
}

/// The quiet row at the bottom. The one button lies at its end.
fn foot(app: &App) -> El<'_> {
    let scale = app.paint.canvas.scale();
    let more = |word: &'static str, open, action, control| {
        let label = row![label(word), icon(Icon::More { open }, scale)];
        quiet(
            label.spacing(6).align_y(Center),
            action,
            app.focus == Some(control),
        )
    };
    let row = match &app.work {
        None => {
            let more = more("Seçenekler", app.options, Action::Options, Control::Options);
            row![app.probed.then_some(more)]
        }
        Some(work) => {
            let back = work.end.is_some().then(|| {
                let focus = app.focus == Some(Control::Back);
                quiet(label("Seçenekler"), Action::Back, focus)
            });
            row![
                more("Ayrıntılar", app.details, Action::Details, Control::Details),
                back,
                space().width(Fill),
                work.end.is_none().then(|| seconds(work)),
            ]
        }
    };
    container(row.spacing(8).align_y(Center))
        .height(BUTTON.height)
        .align_y(Center)
        .into()
}
fn seconds<'a>(work: &Work) -> El<'a> {
    let words = format!("{} sn", work.elapsed.as_secs());
    text(words).size(14).color(QUIET).into()
}
fn label<'a>(words: &'a str) -> iced::widget::Text<'a> {
    text(words).size(14).font(theme::font(Weight::Medium))
}
/// Words that can be pressed.
fn quiet<'a>(what: impl Into<El<'a>>, action: Action, focus: bool) -> El<'a> {
    let press = button(what).padding([6.0, RING]).on_press(action);
    press.style(theme::plain(focus)).into()
}

fn primary<'a>(word: &'a str, action: Action, tone: Tone) -> El<'a> {
    let label = text(word).size(15).font(theme::font(Weight::Semibold));
    let press = button(label.center().width(Fill).height(Fill))
        .padding(0)
        .width(Fill)
        .height(Fill)
        .style(theme::primary(tone == Tone::Red))
        .on_press(action);
    press.into()
}
