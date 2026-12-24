//! In-memory public excerpts. Selection only prepares an editable draft.
use crate::{approval, catalog::Catalog, chat::Chat, json::quote, output, paint};
use huddlemux_core::{connection::Connection, handoff::Transfer};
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
        let mut end = text.len().min(8192);
        while !text.is_char_boundary(end) {
            end -= 1
        }
        self.0.push((user, text[..end].to_owned()))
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
