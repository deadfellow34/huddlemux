//! The last step: what was picked, with a way back to each, and where the first chat works.
use super::{
    Act, STEPS,
    frame::{aside, rows, spaced},
};
use crate::{
    app::{App, Msg},
    bleed::bleed,
    fit::fit,
    free,
    kit::{Look, press, press_small},
    platform::tilde,
    theme::Ink,
    view::{El, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, container, row},
};

/// Width of the names of the steps.
const NAMES: f32 = 120.;

pub(super) fn view(a: &App, c: Ink) -> El<'_> {
    let steps = STEPS.iter().enumerate().take(STEPS.len() - 1);
    let steps = steps.map(|(i, step)| {
        let said = fit((step.said)(a)).size(13.5).color(c.fg).width(Fill);
        let back = press_small("Düzenle", Look::Plain, Some(Act::Go(i).into()));
        let back = bleed(back, 10.);
        row![
            container(small(step.name, c.muted)).width(NAMES),
            said,
            back
        ]
        .spacing(12)
        .align_y(Center)
        .into()
    });
    let list = spaced(steps, 6, c);
    column![list, rows([Some(place(a, c))], c)]
        .spacing(14)
        .into()
}
/// Where the first chat works. A folder is not needed to go on: the start page asks again.
fn place(a: &App, c: Ink) -> El<'_> {
    let t = a.current();
    if let Some((_, _, name)) = a.far_place() {
        return aside("server", "İlk sohbet", name, None::<El>, c);
    }
    let (title, hint) = match (t.homeless(), t.free()) {
        (true, _) => (
            "Hangi projede çalışacaksın?".to_owned(),
            "Bir klasör seç. Kod içermeyen işler için projesiz de sohbet edebilirsin.".to_owned(),
        ),
        (_, true) => (free::TITLE.to_owned(), free::NOTE.to_owned()),
        _ => (a.project_name(t), tilde(&t.chat.cwd)),
    };
    let none = (!t.free()).then(|| press(free::TITLE, Look::Plain, Some(free::Act::Begin.into())));
    let folder = press("Klasör seç…", Look::Outline, Some(Msg::Choose));
    let both = row![none, folder].spacing(8).align_y(Center);
    aside("folder", title, hint, both, c)
}
