//! In-memory public excerpts. Selection only prepares an editable draft.
use crate::{approval, catalog::Catalog, chat::Chat, json::quote, output, paint};
use huddlemux_core::{
    archive::goal,
    connection::Connection,
    handoff::{self, Transfer},
};
use std::path::Path;

#[derive(Default)]
pub struct History(Vec<(bool, String)>);
impl History {
    pub fn add(&mut self, user: bool, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        if self.0.len() == 49 {
            self.0.remove(1);
        }
        self.0.push((user, handoff::head(text, 8192).to_owned()))
    }
    /// The last messages of a log. The first request says what they are about, so it goes
    /// before them when it is not one of them.
    pub fn open(&mut self, log: &Path, chat: &Chat, last: &[(bool, String)]) {
        // A log that cannot be read tells no messages either, and that is said elsewhere.
        let is_there = |first: &String| {
            let mut asked = last.iter().filter(|(user, _)| *user);
            asked.any(|(_, text)| goal::request(text).as_ref() == Some(first))
        };
        if let Ok(Some(first)) = goal::of(log, chat)
            && !is_there(&first)
        {
            self.add(true, &first)
        }
        for (user, text) in last {
            self.add(*user, text)
        }
    }
    pub fn select(
        &self,
        source: &Chat,
        cat: &Catalog,
        line: &str,
        draft: &str,
    ) -> Result<Option<(Chat, String)>, String> {
        if !paint::enabled() {
            return Err("Aktarım etkileşimli terminal gerektirir.".into());
        }
        let mut parts = line.split_whitespace().skip(1);
        let name = parts.next().ok_or("/handoff codex|claude [MODEL]")?;
        let to = Connection::slash("/sub", name)?;
        let model = parts.next().map(String::from);
        if parts.next().is_some() || to == source.connection {
            return Err("Farklı bir abonelik ve isteğe bağlı bir model seç.".into());
        }
        let mut next = Chat::at(to, source.cwd.clone(), model)?;
        next.thinking = source.thinking;
        cat.validate(&next)?;
        let choice = cat.current(&next);
        let mut transfer = Transfer::preview(
            to,
            choice.id,
            choice.window,
            draft.len(),
            self.0.len(),
            |i| (self.0[i].0, &self.0[i].1),
        );
        loop {
            output(&format!(
                "Bu bilgisayar · {} · {} · {} · Hesap doğrulanmadı · {} kayıt dışarıda",
                to.label(),
                transfer.model,
                to.kind(),
                self.0.len() - transfer.count
            ))?;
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
            let mut text = if input.trim() == "0" || transfer.count == 0 {
                String::new()
            } else {
                transfer.prefix.clone()
            };
            text.push_str(draft);
            if text.len() > transfer.limit && text != draft {
                return Err("Hedef bağlamı için alıntıları kısalt.".into());
            }
            if approval::ask(
                "Asistan değişimi",
                &quote(&format!(
                    "{} · {} · Taslağa dön. Otomatik gönderim yok. Yeni istek kotandan düşebilir.",
                    to.label(),
                    transfer.model
                )),
            ) {
                return Ok(Some((next, text)));
            }
            return Ok(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::excerpt;

    /// What is kept of a log that begins with these messages and goes on for `more`.
    fn kept(name: &str, first: &[(bool, &str)], more: usize) -> Vec<(bool, String)> {
        let line = |user: bool, text: &str| {
            let kind = if user { "user" } else { "agent" };
            let text = quote(text);
            format!(
                r#"{{"type":"event_msg","payload":{{"type":"{kind}_message","message":{text}}}}}"#
            ) + "\n"
        };
        let mut log: String = first.iter().map(|(user, text)| line(*user, text)).collect();
        log.extend((0..more).map(|i| line(i % 2 == 0, &format!("Adım {i} {}", "iş ".repeat(400)))));
        let name = format!("hmux-kept-{name}-{}.jsonl", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, log).unwrap();
        let chat = Chat::at(Connection::Codex, std::env::temp_dir(), None).unwrap();
        let mut history = History::default();
        let last = excerpt(&path, false, chat.connection.provider());
        history.open(&path, &chat, &last);
        let _ = std::fs::remove_file(&path);
        history.0
    }

    #[test]
    fn a_long_chat_keeps_its_first_request() {
        let first = [(true, "Kargo paneli yap"), (false, "Başladım.")];
        let long = kept("long", &first, 1200);
        assert_eq!((long.len(), &long[0]), (13, &(true, first[0].1.into())));
        assert!(long[1..].iter().all(|(_, text)| text.starts_with("Adım")));
        // More messages of this chat do not push it out.
        let mut history = History(long);
        (0..60).for_each(|i| history.add(false, &format!("Yeni {i}")));
        assert_eq!(history.0[0].1, first[0].1);
    }
    #[test]
    fn a_first_request_that_is_there_is_not_kept_twice() {
        let short = kept(
            "short",
            &[(true, "\nKargo paneli yap\n"), (false, "Tamam")],
            4,
        );
        assert_eq!(short.len(), 6);
        let rows = [(true, "Kargo paneli yap"), (false, "Yaptım.")];
        let sent = Transfer::preview(Connection::Codex, String::new(), None, 0, 2, |i| rows[i]);
        let carried = format!("{}Rengi değiştir", sent.prefix);
        let short = kept("carried", &[(true, &carried), (false, "Tamam")], 4);
        assert_eq!(short.len(), 6);
    }
}
