//! `/context` in the terminal: how much the chat keeps in mind, and how that is changed.
use crate::{
    catalog::Catalog,
    chat::Chat,
    hud::{Hud, amount},
    paint::{self, BOLD, DIM, MINT, style},
};
use huddlemux_core::context_size::{
    self as sizes, CREW, Limits, NEXT, Order, Own, PRICE, Shelf, Size, UNREAD, fixed, shrinks,
};

/// The size of the chat in front.
pub struct Held {
    own: Own,
    shelf: Shelf,
}
impl Default for Held {
    fn default() -> Self {
        Self {
            own: Own::default(),
            shelf: Shelf::home(),
        }
    }
}
/// The model that the assistant has named, for a chat that leaves the choice to it.
fn limits(chat: &Chat, cat: &Catalog, model: &str) -> Option<Limits> {
    Limits::of(cat, chat, Some(model).filter(|m| !m.is_empty()))
}
/// The rows of the menu behind `/context `.
pub fn choices(chat: &Chat, cat: &Catalog) -> Vec<(String, &'static str, String, bool)> {
    let Some(limits) = limits(chat, cat, "") else {
        return Vec::new();
    };
    let row = |size: Size| {
        let detail = match size {
            Size::Auto => "Asistanın kendi seçimi",
            Size::Largest => "Bu modelin sınırı · Daha çok kota harcar",
            Size::Tokens(_) => "",
        };
        let word = match size {
            Size::Auto => "otomatik".into(),
            Size::Largest => "en büyük".into(),
            Size::Tokens(n) => sizes::short(n),
        };
        let on = limits.program(size) == chat.requested_window;
        (limits.title(size), detail, format!("/context {word}"), on)
    };
    limits.choices().into_iter().map(row).collect()
}
impl Held {
    fn now(&self, chat: &Chat) -> Size {
        let new = chat.id.is_none() && chat.fork.is_none();
        self.own.now(new, self.shelf.usual(chat.connection))
    }
    fn give(&self, chat: &mut Chat, cat: &Catalog, model: &str) {
        let limits = limits(chat, cat, model);
        chat.requested_window = limits.and_then(|l| l.program(self.now(chat)))
    }
    /// Another chat stands here now. What was picked for one that never began is not for a
    /// chat with a size of its own.
    pub fn opened(&mut self, chat: &Chat) {
        if chat.id.is_some() {
            self.own = Own::default()
        }
    }
    /// The chat was opened or has got its name.
    pub fn follow(&mut self, chat: &mut Chat, cat: &Catalog, hud: &mut Hud) {
        let kept = self
            .own
            .follow(chat.connection, chat.id.as_deref(), "", &self.shelf);
        if let Err(why) = kept {
            hud.notice = why
        }
        self.give(chat, cat, &hud.model)
    }
    /// A message is about to go out.
    pub fn begins(&mut self, chat: &mut Chat, cat: &Catalog, model: &str) {
        if chat.id.is_none() && chat.fork.is_none() {
            self.own.begins(self.shelf.usual(chat.connection))
        }
        self.give(chat, cat, model)
    }
    pub fn command(
        &mut self,
        line: &str,
        chat: &mut Chat,
        cat: &Catalog,
        hud: &mut Hud,
    ) -> Result<Vec<String>, String> {
        let words = line.trim().strip_prefix("/context").unwrap_or_default();
        let order = Order::read(words).ok_or(UNREAD)?;
        let limits = limits(chat, cat, &hud.model);
        let (size, sure) = match order {
            Order::Show => return Ok(self.card(chat, limits, hud)),
            Order::Usual => {
                let size = self.now(chat);
                self.shelf.keep_usual(chat.connection, size)?;
                let title = limits.map_or_else(String::new, |l| l.title(size));
                hud.notice = format!("Yeni {} sohbetleri: {title}", chat.connection.provider());
                return Ok(told(hud));
            }
            Order::Pick { size, sure } => (size, sure),
        };
        let limits = limits.ok_or_else(|| fixed(chat.connection.label()))?;
        let (tokens, bound) = limits.fit(size)?;
        if let Some((used, tokens)) = sizes::cuts(&limits, size, hud.context).filter(|_| !sure) {
            let typed = words.trim();
            return Err(format!(
                "{} İstiyorsan /context {typed} evet yaz.",
                shrinks(used, tokens)
            ));
        }
        // What goes beyond the model is kept as what the chat really gets.
        let size = match (bound, tokens) {
            (Some(_), Some(n)) => Size::Tokens(n),
            _ => size,
        };
        let kept = self.own.pick(size, chat.id.as_deref(), "", &self.shelf);
        self.give(chat, cat, &hud.model);
        let mut words = vec![format!("Bağlam boyutu: {}.", limits.title(size))];
        words.extend(bound.zip(tokens).map(|(bound, n)| bound.words(n)));
        words.push(NEXT.into());
        words.extend(kept.err());
        hud.notice = words.join(" ");
        Ok(told(hud))
    }
    fn card(&self, chat: &Chat, limits: Option<Limits>, hud: &Hud) -> Vec<String> {
        let paint = |tone, words: String| match paint::enabled() {
            true => style(tone, words),
            false => words,
        };
        let context = hud.snapshot();
        let full = context.percent().map(|p| format!(" · %{p:.0}"));
        let full = format!("{}{}", context.label(false), full.unwrap_or_default());
        let mut rows = vec![paint(BOLD, "  Bağlam boyutu".into()), format!("  {full}")];
        let Some(limits) = limits else {
            rows.push(paint(DIM, format!("  {}", fixed(chat.connection.label()))));
            return rows;
        };
        let now = self.now(chat);
        let mut all = limits.choices();
        if !all.contains(&now) {
            all.push(now)
        }
        rows.extend(all.into_iter().map(|size| {
            let title = limits.title(size);
            match size == now {
                true => paint(MINT, format!("  ✓ {title}")),
                false => format!("    {title}"),
            }
        }));
        if let Some(n) = limits.tokens(now) {
            let at = amount(limits.compacts_at(n));
            rows.push(paint(
                DIM,
                format!("  Konuşma {at} token dolunca özetlenir."),
            ))
        }
        rows.push(paint(DIM, format!("  {PRICE} {CREW}")));
        let help = "  /context 800k · /context en büyük · /context otomatik · /context kaydet: yeni sohbetlerde de kullan";
        rows.push(paint(DIM, help.into()));
        rows
    }
}
/// Without the bars nobody would see the notice.
fn told(hud: &mut Hud) -> Vec<String> {
    match paint::enabled() {
        true => Vec::new(),
        false => vec![std::mem::take(&mut hud.notice)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::connection::{Connection, Profile};

    fn held(dir: &std::path::Path) -> Held {
        Held {
            own: Own::default(),
            shelf: Shelf::at(dir),
        }
    }
    #[test]
    fn a_size_is_picked_in_the_terminal_and_is_there_the_next_time() {
        let dir = std::env::temp_dir().join(format!("ortak-context-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cat = Catalog::default();
        let mut chat = Chat::at(Connection::Claude, "/".into(), Some("opus".into())).unwrap();
        chat.id = Some("bir".into());
        let mut hud = Hud::new(&chat, &cat);
        let mut own = held(&dir);
        own.follow(&mut chat, &cat, &mut hud);
        assert_eq!(chat.requested_window, None);
        let mut say = |own: &mut Held, chat: &mut Chat, line: &str| {
            own.command(line, chat, &cat, &mut hud)
                .map(|r| r.join("\n"))
        };
        let card = say(&mut own, &mut chat, "/context").unwrap();
        for words in [
            "Bağlam boyutu",
            "✓ Otomatik · 400K",
            "En büyük · 1M",
            PRICE,
            CREW,
        ] {
            assert!(card.contains(words), "{words}\n{card}");
        }
        let much = say(&mut own, &mut chat, "/context 3m").unwrap();
        assert!(much.contains("en büyüğü 1M"), "{much}");
        assert_eq!(chat.requested_window, Some(1_000_000));
        assert!(say(&mut own, &mut chat, "/context çok").is_err());
        say(&mut own, &mut chat, "/context 600k").unwrap();
        assert_eq!(chat.requested_window, Some(600_000));
        say(&mut own, &mut chat, "/context kaydet").unwrap();
        // Another run, and then a new chat.
        let mut own = held(&dir);
        chat.requested_window = None;
        let mut hud = Hud::new(&chat, &cat);
        own.follow(&mut chat, &cat, &mut hud);
        assert_eq!(chat.requested_window, Some(600_000));
        // A smaller one than what stands in it asks before.
        hud.context = Some(380_000);
        let less = own.command("/context otomatik", &mut chat, &cat, &mut hud);
        assert!(less.unwrap_err().contains("özetlenir"));
        assert_eq!(chat.requested_window, Some(600_000));
        let sure = own.command("/context otomatik evet", &mut chat, &cat, &mut hud);
        assert!(sure.is_ok() && chat.requested_window.is_none());
        let mut own = held(&dir);
        let mut new = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        own.follow(&mut new, &cat, &mut hud);
        assert_eq!(new.requested_window, Some(600_000));
        let agy = Connection::LocalAcp(Profile::Antigravity);
        let mut agy = Chat::at(agy, "/".into(), None).unwrap();
        let mut own = held(&dir);
        own.follow(&mut agy, &cat, &mut hud);
        let no = own.command("/context 800k", &mut agy, &cat, &mut hud);
        assert!(no.unwrap_err().contains("kendisi belirler"));
        assert!(choices(&agy, &cat).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_pick_for_an_unbegun_chat_is_not_given_to_one_that_is_opened() {
        let dir = std::env::temp_dir().join(format!("ortak-context-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cat = Catalog::default();
        let mut chat = Chat::at(Connection::Claude, "/".into(), Some("opus".into())).unwrap();
        let mut hud = Hud::new(&chat, &cat);
        let mut own = held(&dir);
        own.opened(&chat);
        own.follow(&mut chat, &cat, &mut hud);
        own.command("/context 200k", &mut chat, &cat, &mut hud)
            .unwrap();
        assert_eq!(chat.requested_window, Some(200_000));
        // The chat begins and gets its name.
        let mut begun = chat.clone();
        begun.id = Some("bir".into());
        let mut other = held(&dir);
        other.own = own.own.clone();
        other.follow(&mut begun, &cat, &mut hud);
        assert_eq!(begun.requested_window, Some(200_000));
        // Another one is opened instead.
        chat.id = Some("eski".into());
        own.opened(&chat);
        own.follow(&mut chat, &cat, &mut hud);
        assert_eq!(chat.requested_window, None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
