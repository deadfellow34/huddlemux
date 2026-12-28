//! In-memory public excerpts. Selection only prepares an editable draft.
use crate::{
    approval,
    catalog::Catalog,
    chat::{self, Chat},
    json::quote,
    model::Provider,
    output, paint,
};
use huddlemux_core::{
    archive::goal,
    connection::Connection,
    handoff::{self, Carried, Transfer},
};
use std::path::Path;

/// So many messages are kept.
const MOST: usize = 49;

#[derive(Clone, Default)]
pub struct History {
    rows: Vec<(bool, String)>,
    /// How many messages of the chat are not among them.
    away: usize,
    /// There are even more, and nobody has counted them.
    older: bool,
    /// All messages before the assistant was changed. The next message says which went along.
    before: usize,
}
/// What the next assistant can get of it.
struct Offer {
    transfer: Transfer,
    /// How many messages the chat has.
    total: usize,
    /// The message that is being written.
    words: String,
}
impl History {
    pub fn add(&mut self, user: bool, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let sent = user.then(|| handoff::carried(text)).flatten();
        let Some(sent) = sent else {
            self.away += std::mem::take(&mut self.before);
            return self.keep(user, text);
        };
        // The same message once more, because the assistant could not answer it.
        let again = !self.quotes(&sent) && self.ends_with(sent.words);
        if !again && !sent.words.trim().is_empty() {
            self.keep(true, sent.words)
        }
    }
    /// Takes in what was said before a change of the assistant. The one that is there now got
    /// it as quotes, and the next one hears of it as well. False if they are here already.
    fn quotes(&mut self, sent: &Carried) -> bool {
        let quotes = &sent.quotes;
        let before = std::mem::take(&mut self.before);
        // Of quotes that were deleted by hand the line about the missing ones can be left.
        let long = quotes.len().max(1);
        if self.rows.windows(long).any(|rows| rows == quotes) {
            return false;
        }
        let along = handoff::messages(quotes);
        self.away += before.saturating_sub(along).max(sent.missed);
        self.older |= sent.older;
        for (user, text) in quotes {
            self.keep(*user, text)
        }
        true
    }
    fn ends_with(&self, words: &str) -> bool {
        let last = self.rows.last().filter(|(user, _)| *user);
        last.is_some_and(|(_, text)| text.trim() == words.trim())
    }
    fn keep(&mut self, user: bool, text: &str) {
        if self.rows.len() == MOST {
            // The first request and a summary say what the others were about.
            let sums_up = |(user, text): &(bool, String)| handoff::sums_up(*user, text);
            let old = self.rows.iter().skip(1).position(|row| !sums_up(row));
            self.rows.remove(old.unwrap_or(0) + 1);
            self.away += 1
        }
        // The picker shortens it to its room. A whole log must not stay in memory for that.
        let text = handoff::ends(text, 64 * 1024, "\n[… ortası kısaltıldı …]\n");
        self.rows.push((user, text.into_owned()))
    }
    /// The last messages of a log, which it returns. The first request says what they are
    /// about, so it goes before them when it is not one of them.
    pub fn open(&mut self, log: &Path, chat: &Chat) -> Vec<(bool, String)> {
        // A log that cannot be read tells no messages either, and that is said elsewhere.
        let first = goal::opening(log, chat).ok().flatten();
        let goal = first.as_deref().and_then(goal::request);
        let is_first =
            |(user, text): &(bool, String)| *user && goal.is_some() && goal::request(text) == goal;
        let (mut before, mut seen) = (0, false);
        let (api, provider) = (chat.connection.api(), chat.connection.provider());
        let last = chat::last(log, api, provider, |row| {
            before += told(&row);
            seen |= is_first(&row)
        });
        let there = last.iter().any(is_first);
        self.older = chat::longer(log) && !seen && !there;
        self.away += before;
        if let Some(first) = first.filter(|_| !there) {
            self.add(true, &first);
            // It is one of those.
            let known = if seen { told(&(true, first)) } else { 0 };
            self.away = self.away.saturating_sub(known)
        }
        for (user, text) in &last {
            self.add(*user, text)
        }
        last
    }
    fn offer(&self, to: Connection, model: String, window: Option<u64>, draft: &str) -> Offer {
        let mut all = self.clone();
        // The quotes of a change after which nothing was sent are still in the draft.
        let sent = handoff::carried(draft);
        let words = sent.as_ref().map_or(draft, |sent| sent.words).to_owned();
        if let Some(sent) = &sent {
            all.quotes(sent);
        }
        all.away += std::mem::take(&mut all.before);
        // It had no answer, and goes along as the new message.
        if all.ends_with(&words) {
            all.rows.pop();
        }
        let rows = &all.rows;
        let mut transfer = Transfer::preview(to, model, window, words.len(), rows.len(), |i| {
            (rows[i].0, &rows[i].1)
        });
        transfer.missed += all.away;
        transfer.older = all.older;
        transfer.rebuild();
        let total = all.away + handoff::messages(rows);
        Offer {
            transfer,
            total,
            words,
        }
    }
    pub fn select(
        &self,
        source: &Chat,
        cat: &Catalog,
        line: &str,
        draft: &str,
    ) -> Result<Option<(Chat, String, Self)>, String> {
        if !paint::enabled() {
            return Err("Aktarım etkileşimli terminal gerektirir.".into());
        }
        let mut parts = line.split_whitespace().skip(1);
        let name = parts.next().ok_or("/handoff codex|claude|agy [MODEL]")?;
        let to = target(name)?;
        let model = parts.next().map(String::from);
        if parts.next().is_some() || to == source.connection {
            return Err("Farklı bir asistan ve isteğe bağlı bir model seç.".into());
        }
        let mut next = Chat::at(to, source.cwd.clone(), model)?;
        next.thinking = source.thinking;
        cat.validate(&next)?;
        let choice = cat.current(&next);
        let mut offer = self.offer(to, choice.id, choice.window, draft);
        loop {
            output(&format!(
                "Bu bilgisayar · {} · {} · {} · Hesap doğrulanmadı · {} dışarıda",
                to.label(),
                offer.transfer.model,
                to.kind(),
                offer.stays()
            ))?;
            let transfer = &mut offer.transfer;
            for (i, item) in transfer.excerpts.iter().enumerate() {
                output(&format!(
                    "[{}] {} · {}",
                    if item.selected { "x" } else { " " },
                    i + 1,
                    crate::model::clean(&item.text)
                        .chars()
                        .take(48)
                        .collect::<String>()
                ))?
            }
            if transfer.count > 0 {
                output(&transfer.prefix)?
            }
            output(
                "Numara ile seç veya çıkar · 0 geçmişsiz geç · Enter önizlemeyi kabul et · /q vazgeç",
            )?;
            let typed = crate::transcript::typed("")?;
            let Some(input) = typed.filter(|line| line.trim() != "/q") else {
                return Ok(None);
            };
            if !matches!(input.trim(), "" | "0") {
                if let Ok(i) = input.trim().parse::<usize>()
                    && let Some(item) = transfer.excerpts.get_mut(i.wrapping_sub(1))
                {
                    item.selected = !item.selected;
                    transfer.rebuild();
                }
                continue;
            }
            let (text, after) = offer.taken(input.trim() == "0")?;
            if approval::ask(
                "Asistan değişimi",
                &quote(&format!(
                    "{} · {} · Taslağa dön. Otomatik gönderim yok. Yeni istek kotandan düşebilir.",
                    to.label(),
                    offer.transfer.model
                )),
            ) {
                return Ok(Some((next, text, after)));
            }
            return Ok(None);
        }
    }
}

/// Who takes over: with a subscription, or a program that has its own account.
fn target(name: &str) -> Result<Connection, String> {
    Connection::resolve(Provider::parse(name)?, None)
}
/// How many messages it tells of, with the quotes in it and those that they lack.
fn told((user, text): &(bool, String)) -> usize {
    let sent = user.then(|| handoff::carried(text)).flatten();
    1 + sent.map_or(0, |sent| handoff::messages(&sent.quotes) + sent.missed)
}

impl Offer {
    /// How many messages stay here.
    fn left_out(&self) -> usize {
        self.total - self.transfer.chosen()
    }
    fn stays(&self) -> String {
        match (self.left_out(), self.transfer.older) {
            (0, true) => "daha eski kayıtlar".into(),
            (n, false) => format!("{n} kayıt"),
            (n, true) => format!("en az {n} kayıt"),
        }
    }
    /// The draft for the next assistant, `bare` without any quotes, and what is left of the
    /// chat for the one after it.
    fn taken(&self, bare: bool) -> Result<(String, History), String> {
        let mut text = if bare || self.transfer.count == 0 {
            String::new()
        } else {
            self.transfer.prefix.clone()
        };
        text.push_str(&self.words);
        if text.len() > self.transfer.limit && text != self.words {
            return Err("Hedef bağlamı için alıntıları kısalt.".into());
        }
        let mut after = History::default();
        if !bare {
            (after.before, after.older) = (self.total, self.transfer.older)
        }
        Ok((text, after))
    }
}

#[cfg(test)]
mod tests;
