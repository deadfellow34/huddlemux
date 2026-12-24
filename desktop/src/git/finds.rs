//! The findings of a review over the page: how many there are, and the way from one
//! to the next. The cards stand under their lines (along/finds.rs).
use super::{Pane, Repo, Side, view::stripe};
use crate::lang::text;
use crate::{
    along::Act,
    app::{App, Msg},
    navigation::tool,
    theme::{Ink, weight},
    toast::Toast,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    font::Weight,
    widget::{container, row},
};

impl Repo {
    /// The changed file that is called this from the folder of the chat.
    fn change_called(&self, path: &str) -> Option<&str> {
        let mut paths = self.changes().iter().map(|change| change.path.as_str());
        // A review of one below the project runs in its folder.
        let named = |own: &&str| match self.outer.as_str() {
            "" => self.called(own) == path,
            _ => *own == path,
        };
        paths.find(named)
    }
}
impl App {
    /// Opens the file of a finding at its line.
    pub(crate) fn lead_to_find(&mut self, path: &str, line: u32) -> Task<Msg> {
        let known = self.shown_repo().filter(|repo| repo.status.is_some());
        let own = match known {
            // The page was not read yet. It shows the way itself.
            None => return Task::none(),
            Some(repo) => repo.change_called(path).map(str::to_owned),
        };
        match own {
            Some(own) => self.find_line(own, line),
            None => {
                let words = format!("{path} artık değişenler arasında değil.");
                self.toast(Toast::error(words))
            }
        }
    }
    /// The line over the changed lines when a review found something in them.
    pub(super) fn found_there<'a>(&'a self, repo: &'a Repo, c: Ink) -> Option<El<'a>> {
        let shown = repo.pane == Pane::Changes && matches!(repo.side, Side::File(_) | Side::All);
        let finds = self.finds().iter().filter(|_| shown);
        let there = |find: &&crate::along::Remark| repo.change_called(&find.path).is_some();
        let finds: Vec<_> = finds.filter(there).collect();
        let count = finds.len();
        if count == 0 {
            return None;
        }
        let here = finds.iter().position(|find| {
            let open = |path: &str| repo.side == Side::File(path.to_owned());
            repo.target == Some(find.line()) && repo.change_called(&find.path).is_some_and(open)
        });
        let title = text(format!("{count} bulgu"))
            .size(13)
            .font(weight(Weight::Medium))
            .color(c.fg);
        let words = "İnceleme yazdı, satırlarının altında duruyor";
        let place = here.map(|i| small(format!("{} / {count}", i + 1), c.muted));
        let turn =
            |sign, hint, to: usize| tool(sign, hint, Act::ToFind(Some(finds[to].key)).into(), c);
        let steps = row![
            place,
            turn(
                "less",
                "Önceki bulgu",
                here.map_or(count - 1, |i| (i + count - 1) % count)
            ),
            turn("down", "Sonraki bulgu", here.map_or(0, |i| (i + 1) % count)),
            tool("close", "Bulguları kaldır", Act::FindsOver.into(), c)
        ];
        let bar = row![
            glyph("eye", c.muted, 16.),
            title,
            container(small(words, c.muted))
                .width(Fill)
                .height(18)
                .clip(true),
            steps.spacing(4).align_y(Center)
        ];
        Some(stripe(bar.spacing(9), 6.))
    }
}
