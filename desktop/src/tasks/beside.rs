//! What the assistant itself has started in the background stands in the list of the tasks
//! too, under a heading of its own: whoever looks for something that runs looks here.
use super::view::listed;
use crate::{
    app::App,
    chores, fit,
    kit::{SCROLL_LANE, empty, heading, tip},
    theme::{Ink, mono},
    view::{El, glyph, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    widget::{Column, container, row, tooltip},
};

const TITLE: &str = "Asistanın arkada çalıştırdıkları";

impl App {
    /// The rows with their heading. `first`: nothing stands above them.
    pub(super) fn beside_rows(&self, first: bool, c: Ink) -> Option<El<'_>> {
        let all = self.current().chores();
        if all.is_empty() {
            return None;
        }
        let above = if first { 2. } else { 12. };
        let title = container(heading(TITLE, c));
        let title = title.padding(Padding::new(8.).top(above).bottom(4).right(SCROLL_LANE));
        let rows = all.iter().map(|chore| {
            let name = match chore.title.is_empty() {
                true => fit::own(chores::many(1)).size(13.),
                false => fit::own(&chore.title).size(12.5).font(mono()),
            };
            let seconds = chore.since.elapsed().as_secs();
            let words = row![
                container(glyph(chores::SIGN, c.muted, 13.)).center_x(16),
                name.color(c.fg).width(Fill),
                small(time::elapsed(seconds), c.muted)
            ];
            let words = words.spacing(8).align_y(Center).height(Fill);
            let row = listed(words, false, chores::Act::Look(chore.id.clone()).into());
            tip(row, chore.title.clone(), tooltip::Position::Top)
        });
        let rows = Column::with_children(rows).spacing(1);
        Some(Column::new().push(title).push(rows).into())
    }
    /// The page beside the list while no task was picked.
    pub(super) fn no_task(&self, c: Ink) -> El<'_> {
        match self.current().chores() {
            [] => {
                let first = "Yukarıya bir komut yaz ya da Codex’e, Claude’a görev ver.\nSohbet sürerken çalışır, paneli kapatsan da durmaz.";
                empty("tasks", "Henüz görev yok", first, None, c)
            }
            _ => {
                let title = "Asistanın arkada çalıştırdığı komutlar var";
                let about = "Çıktısını görmek ya da durdurmak için soldaki satıra bas.";
                empty(chores::SIGN, title, about, None, c)
            }
        }
    }
}
