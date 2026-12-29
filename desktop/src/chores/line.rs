//! The one line over the message box about what runs in the background. It only shows and
//! leads on: a press beside what one is writing must not end a server.
use super::{Act, many, since};
use crate::{
    app::App,
    fit::fit,
    kit::{Look, press},
    server,
    story::{hint::named, pressed},
    theme::Ink,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{container, row},
};

impl App {
    /// An assistant can go on with its answer, or wait for the command without a word.
    pub(crate) fn chores_line(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let all = t.chores();
        let (words, age, shows) = match all {
            [] => return None,
            [one] => {
                let words = match one.title.is_empty() {
                    true => many(1),
                    false => {
                        let dir = self.chat_dir();
                        format!("Arkada çalışıyor: {}", named(&one.title, &dir))
                    }
                };
                (words, Some(since(one.since)), Act::Look(one.id.clone()))
            }
            all => (many(all.len()), None, Act::Show),
        };
        // The newest page is most likely the one that was just asked for.
        let page = all.iter().rev().find_map(|c| Some((c, t.page_of(c)?)));
        let page = page.map(|(chore, url)| server::button(&chore.id, url, false));
        let words = pressed(
            fit(words).size(13.).color(c.muted),
            2.,
            shows.clone().into(),
        );
        let words = container(words).width(Fill);
        let line = row![
            glyph(super::SIGN, c.muted, 15.),
            words,
            age.map(|age| small(age, c.muted)),
            page,
            press("Göster", Look::Outline, Some(shows.into()))
        ];
        Some(line.spacing(10).align_y(Center).into())
    }
}
