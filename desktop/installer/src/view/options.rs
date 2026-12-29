//! What only a few people want to change: which parts, and what happens beside them.
use super::El;
use crate::{
    app::{Action, App},
    icon::{Icon, icon},
    install::Mode,
    keys::{Control, MODES},
    theme::{self, QUIET},
    words,
};
use iced::{
    Alignment::Center,
    Fill, Padding,
    widget::{button, column, container, row, text},
};

/// Every line of the list is as high as this, so that both columns keep step.
const ROW: f32 = 28.0;

pub fn view(app: &App) -> El<'_> {
    let modes = column(MODES.map(|mode| choice(app, mode))).width(210);
    row![modes, beside(app)]
        .spacing(28)
        .padding(Padding::ZERO.top(20))
        .into()
}
fn choice(app: &App, mode: Mode) -> El<'_> {
    let on = app.mode == mode;
    let sign = icon(Icon::Radio(on), app.paint.canvas.scale());
    let focus = on && app.focus == Some(Control::Modes);
    line(sign, words::choice(mode), on, focus, Action::Choose(mode))
}
fn line<'a>(sign: El<'a>, words: &'a str, on: bool, focus: bool, action: Action) -> El<'a> {
    let line = row![sign, text(words).size(14)].spacing(10);
    button(line.align_y(Center).height(Fill))
        .padding([0, 8])
        .width(Fill)
        .height(ROW)
        .style(theme::line(on, focus))
        .on_press(action)
        .into()
}

/// The two wishes, the folder and the room on the disk.
fn beside(app: &App) -> El<'_> {
    let wishes = app.env.includes_gui(app.mode).then(|| {
        let wish = |on, words, action, control| {
            let sign = icon(Icon::Check(on), app.paint.canvas.scale());
            line(sign, words, on, app.focus == Some(control), action)
        };
        column![
            wish(
                app.folders,
                "Klasör menüsüne “Huddlemux’ta aç” ekle",
                Action::Folders,
                Control::Folders,
            ),
            wish(
                app.opens,
                "Bitince Huddlemux’u aç",
                Action::Opens,
                Control::Opens,
            ),
        ]
    });
    let fact = |words: String| text(words).size(13).line_height(1.5).color(QUIET);
    let facts = column![
        fact(words::short(&app.env.root, 46)),
        words::space(&app.env, app.mode).map(fact),
    ];
    let above = if wishes.is_some() { 12 } else { 4 };
    let facts = container(facts).padding(Padding::from([0, 8]).top(above));
    column![wishes, facts].width(Fill).into()
}
