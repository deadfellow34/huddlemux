//! Tags of the chats: which this one has, and the open ones that have any.
use super::prelude::*;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn tags_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pro;
        let mine = self.current_chat_tags();
        let all = p.tags.all_tags().into_iter().map(|tag| {
            let on = mine.iter().any(|one| one.eq_ignore_ascii_case(&tag));
            let toggle = switch(on, Act::TagToggle(tag.clone()).into(), c);
            Item::own(tag).sign("pin", c.muted).end(toggle).view(c)
        });
        let list = part("Bu sohbetin etiketleri", None, all, c);
        let new = field("Örnek: Müşteri", &p.tag_input)
            .on_input(|s| Act::TagInput(s).into())
            .on_submit(Act::TagAddCustom.into());
        let new = form([Some(labelled("Yeni etiket", new, None, c))], c);
        let tagged: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|tab| self.tagged(tab, c))
            .collect();
        let tagged = (!tagged.is_empty()).then(|| part("Etiketli açık sohbetler", None, tagged, c));
        let add = (!p.tag_input.trim().is_empty()).then(|| Act::TagAddCustom.into());
        Page::new(column![list, new, tagged]).action(press("Etiketi ekle", Look::Primary, add))
    }
    fn tagged(&self, tab: &crate::app::Tab, c: Ink) -> Option<El<'_>> {
        let key = self
            .chat_key(tab)
            .unwrap_or_else(|| format!("tab:{}", tab.id));
        let tags = self.extra.suite.pro.tags.chat_tags.get(&key)?;
        let item = Item::own(tab.title.clone()).sign("chat", c.muted);
        (!tags.is_empty()).then(|| {
            item.own_note(tags.join(", "), c)
                .opens(Msg::Focus(tab.id))
                .view(c)
        })
    }
}
