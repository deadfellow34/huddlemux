//! The work of the board, one after the other, each in a chat of its own.
use super::prelude::*;
use iced::widget::column;

/// So many of the waiting ones are named.
const SHOWN: usize = 30;

impl App {
    pub(in crate::suite) fn sprint_page(&self, c: Ink) -> Page<'_> {
        let sp = &self.extra.suite.sprint;
        let project = self.automation_project(self.current());
        let waiting = sp.preview.as_ref().filter(|(of, _)| *of == project);
        let waiting = waiting.map_or(&[][..], |(_, all)| all.as_slice());
        let again: Msg = Act::Open(DialogKind::Sprint).into();
        let board = || Some(crate::board::Act::Open.into());
        let now = match &sp.current {
            _ if sp.stopping => Some(waits(crate::app::STOPPING, c)),
            Some((_, title, run)) => {
                let chat = press_small("Sohbet", Look::Outline, Some(Msg::Focus(run.tab)));
                let item = Item::own(title.clone()).sign("clock", c.fg);
                let item = item.state("Çalışıyor", c.fg).act(chat);
                Some(part("Şu an", None, [item.view(c)], c))
            }
            None if sp.running => Some(waits("Sıradaki iş hazırlanıyor…", c)),
            None => None,
        };
        let names = match sp.running {
            true => sp.queue.as_slice(),
            false => waiting,
        };
        let list = names.iter().take(SHOWN).enumerate().map(|(i, (_, title))| {
            let number = crate::lang::own((i + 1).to_string())
                .size(13.)
                .color(c.muted);
            Item::own(title.clone()).lead(number.into()).view(c)
        });
        let list = match (names.is_empty(), sp.loading) {
            (true, true) => Some(waits("İş panosu okunuyor…", c)),
            (true, _) if sp.running => None,
            (true, _) => {
                let words = "İş panosunda “Yapılacak” bir iş yok. Oraya eklediğin işler burada sırayla yapılır.";
                let open = press("İş panosunu aç", Look::Outline, board());
                Some(nothing("list", words, Some(open), c))
            }
            (false, _) => Some(part("Sıradaki işler", Some(count(names.len(), c)), list, c)),
        };
        let done = sp.report.iter().map(|one| done(one, c));
        let done = (!sp.report.is_empty()).then(|| part("Bitenler", None, done, c));
        let page = Page::new(column![now, list, done]);
        if sp.running {
            let stop = (!sp.stopping).then(|| Act::SprintStop.into());
            return page.action(press("Durdur", Look::Danger, stop));
        }
        let start = (!waiting.is_empty() && !sp.loading).then(|| Act::SprintStart.into());
        // An empty list has this button already.
        let board = (!waiting.is_empty()).then(|| press("İş panosu", Look::Raised, board()));
        page.refresh(again, sp.loading)
            .maybe(board)
            .action(press("Başlat", Look::Primary, start))
    }
}
/// A task that has ended, and how.
fn done<'a>((title, ok, note): &(String, bool, String), c: Ink) -> El<'a> {
    let (sign, tone) = match ok {
        true => ("check", c.success),
        false => ("close", c.red),
    };
    let note = crate::view::cut(note, 240).replace('\n', " ");
    let item = Item::own(title.clone()).sign(sign, tone);
    item.own_note(note, c).view(c)
}
