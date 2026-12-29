//! The page about other computers: the ones reached over SSH, one that is
//! opened with an address and a code, and this one while it is shared.
use super::*;
use crate::{
    anew::anew, kit::segmented, navigation::tool, preferences::title, theme::Ink, view::El,
};
use iced::{Length::Fill, widget::column};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Access {
    /// The computers that were reached before.
    #[default]
    Connect,
    /// The way to one of them.
    Ssh,
    Code,
    Share,
}
pub fn page(p: Access) -> Msg {
    message(Ui::Page(p))
}
impl App {
    pub fn ssh_settings(&self, c: Ink) -> El<'_> {
        let here = self.ssh.access;
        let parts = [
            (
                "Bilgisayarlar",
                here == Access::Connect,
                page(Access::Connect),
            ),
            ("Kodla bağlan", here == Access::Code, page(Access::Code)),
            (
                "Bu bilgisayarı paylaş",
                here == Access::Share,
                page(Access::Share),
            ),
        ];
        // Each of these opens at its top.
        let (shown, body) = match here {
            Access::Connect if self.sleeping() => (30, self.asleep_page(c)),
            Access::Connect => (0, self.computer_page(c)),
            Access::Ssh => (1 + self.ssh.place(), self.way_page(c)),
            Access::Share => (10, self.share_page(c)),
            Access::Code => (20 + self.remote.place(), self.remote_view(c)),
        };
        // Whoever went further in finds the way back in the head of the page.
        let inner = here == Access::Ssh || here == Access::Code && self.remote.place() > 1;
        // The window of one computer neither shares this one nor opens others here.
        let parts = (!inner && !self.is_far()).then(|| segmented(parts, c));
        column![parts, anew(shown, body)]
            .spacing(16)
            .height(Fill)
            .into()
    }
    /// The way back and what is open, for a page that is further in than the pages of
    /// the settings: the steps to a computer and a chat of one.
    pub(crate) fn far_head(&self, c: Ink) -> Option<[El<'_>; 2]> {
        match self.ssh.access {
            _ if self.page != Page::Remote => None,
            Access::Ssh => {
                let back = tool("back", "Bilgisayarlar", page(Access::Connect), c);
                Some([back, title(self.way_title(), c)])
            }
            Access::Code => self.remote_head(c),
            _ => None,
        }
    }
}
