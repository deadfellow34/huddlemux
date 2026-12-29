//! The steps of the work and its log, for whoever wants to know or has to.
use super::{El, RING, label, quiet};
use crate::{
    app::{Action, App, Work},
    icon::{Icon, icon},
    install::{LogEntry, LogLevel, Stage, StageStatus},
    keys::Control,
    theme::{self, QUIET, TEXT},
};
use iced::{
    Alignment::Center,
    Fill, Padding,
    widget::{column, container, row, scrollable, text},
};

pub fn view<'a>(app: &App, work: &'a Work) -> El<'a> {
    let scale = app.paint.canvas.scale();
    let steps = work.stages.iter().map(|stage| step(stage, scale));
    let steps = column(steps).spacing(5).width(226);
    let steps = steps.padding(Padding::ZERO.left(RING));
    let copy = match work.copied {
        true => "Kopyalandı",
        false => "Günlüğü kopyala",
    };
    let act = |words, action, control| quiet(label(words), action, app.focus == Some(control));
    let acts = row![
        act(copy, Action::CopyLog, Control::CopyLog),
        act("Klasörü aç", Action::Folder, Control::Folder),
    ];
    let log = column![log(&work.logs), acts.spacing(8)].spacing(8);
    row![steps, log.width(Fill)]
        .spacing(20)
        .padding(Padding::ZERO.top(20).bottom(10))
        .into()
}

fn step(stage: &Stage, scale: f32) -> El<'_> {
    let (sign, color) = match stage.status {
        StageStatus::Pending => (Icon::Later, QUIET),
        StageStatus::Active => (Icon::Now, TEXT),
        StageStatus::Done => (Icon::Done, QUIET),
        StageStatus::Skipped => (Icon::Skipped, QUIET),
        StageStatus::Failed => (Icon::Failed, TEXT),
    };
    let title = text(stage.title).size(13).color(color);
    // A time worth waiting for is worth telling.
    let seconds = stage.elapsed_ms.map(|ms| ms / 1000).filter(|s| *s > 0);
    let time = seconds.map(|s| text(format!("{s} sn")).size(13).color(QUIET));
    row![icon(sign, scale), title, time]
        .spacing(8)
        .align_y(Center)
        .into()
}

fn log(entries: &[LogEntry]) -> El<'_> {
    let lines = column(entries.iter().map(entry)).spacing(3);
    // Room on the right for the bar. The newest line stays in sight.
    let lines = lines
        .padding(Padding::ZERO.left(RING).right(16))
        .width(Fill);
    let log = scrollable(lines).height(Fill);
    let bar = scrollable::Scrollbar::new().width(6).scroller_width(6);
    let bar = bar.anchor(scrollable::Anchor::End);
    container(
        log.direction(scrollable::Direction::Vertical(bar))
            .style(theme::scroll),
    )
    .height(Fill)
    .into()
}
fn entry(entry: &LogEntry) -> El<'_> {
    let color = match entry.level {
        LogLevel::Err | LogLevel::Warn => TEXT,
        LogLevel::Info | LogLevel::Ok => QUIET,
    };
    let words = text(&entry.text).size(12.5).line_height(1.45);
    // A path has no spaces to break at.
    let words = words.wrapping(text::Wrapping::WordOrGlyph);
    words.color(color).into()
}
