//! With which size new chats begin, on the page of the settings for chats.
use crate::{
    app::App,
    kit::{group, pick, setting},
    platform::sizes::SUPPORTED,
    preferences::Set,
    theme::Ink,
    view::{El, short_name, small},
};
use huddlemux_core::{
    connection::{Connection, Profile},
    context_size::{Size, fixed, short},
};
use iced::widget::column;
use std::fmt;

/// Without a model nobody can say how large the largest one is.
const OFFERS: [Size; 6] = [
    Size::Auto,
    Size::Tokens(200_000),
    Size::Tokens(400_000),
    Size::Tokens(600_000),
    Size::Tokens(800_000),
    Size::Largest,
];
#[derive(Clone, Copy, PartialEq)]
struct Offer(Size);
impl fmt::Display for Offer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Size::Auto => f.write_str("Otomatik"),
            Size::Largest => f.write_str("En büyük"),
            Size::Tokens(n) => f.write_str(&short(n)),
        }
    }
}
/// Another number, picked in a chat, has a place of its own.
fn offers(now: Size) -> Vec<Offer> {
    let other = (!OFFERS.contains(&now)).then_some(now);
    OFFERS.into_iter().chain(other).map(Offer).collect()
}
impl App {
    /// One row for each assistant that can have another size.
    pub(crate) fn usual_sizes(&self, c: Ink) -> [Option<El<'_>>; SUPPORTED.len()] {
        SUPPORTED.map(|conn| {
            let now = self.prefs.context_sizes.get(conn);
            let hint = match conn {
                Connection::Codex => "Otomatik, modelin bugünkü varsayılanıdır.",
                _ => "Otomatikte Claude Code, 1M’lik modellerde 400K’ya yaklaşınca özetler.",
            };
            let list = pick(
                offers(now),
                Some(Offer(now)),
                move |Offer(size)| Set::ContextSize(conn, size).into(),
                c,
            );
            Some(setting(
                format!("{} bağlam boyutu", short_name(conn)),
                hint,
                list,
                c,
            ))
        })
    }
    pub(crate) fn size_settings(&self, c: Ink) -> El<'_> {
        let agy = Connection::LocalAcp(Profile::Antigravity);
        let more = "Bir sohbetin boyutunu /context ile değiştirirsin, orada başka bir sayı da yazabilirsin. Büyük boyutta her mesaj daha çok kota harcar.";
        column![
            group("Yeni sohbetlerde bağlam boyutu", self.usual_sizes(c), c),
            small(more, c.muted),
            small(fixed(short_name(agy)), c.muted)
        ]
        .spacing(10)
        .into()
    }
}
