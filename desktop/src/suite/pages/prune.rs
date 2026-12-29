//! A new chat that goes on with only the messages that still matter.
use super::prelude::*;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn prune_page(&self, c: Ink) -> Page<'_> {
        let drop = &self.extra.suite.pro.prune_drop;
        let tab = self.current().id;
        let docs = &self.current().docs;
        if docs.is_empty() {
            let words = "Bu sohbette henüz mesaj yok.";
            return Page::new(column![nothing("chat", words, None, c)]);
        }
        let kept = |doc: &&crate::app::Doc| !drop.contains(&(tab, doc.key));
        let list = docs.iter().map(|doc| {
            let keep = kept(&doc);
            let text = doc.handed();
            let who = if doc.user { "Sen" } else { "Asistan" };
            let long = super::super::xray::estimate(text.len());
            let note = format!("{} · {}", crate::lang::say(who), crate::lang::say(&long));
            let first = crate::view::cut(&text, 110).replace('\n', " ");
            let toggle = switch(keep, Act::PruneToggle(tab, doc.key).into(), c);
            Item::own(first).own_note(note, c).end(toggle).view(c)
        });
        let left = docs.iter().filter(kept).count();
        let words = "Artık gerekmeyen mesajları kapat. Kalanlar yeni bir sohbette taslak olarak açılır, bu sohbet olduğu gibi kalır.";
        let title = format!("{left} / {} mesaj kalacak", docs.len());
        let fork = (left > 0).then(|| Act::PruneFork.into());
        Page::new(column![hint(words, c), part(title, None, list, c)]).action(press(
            "Yeni sohbette aç",
            Look::Primary,
            fork,
        ))
    }
}
