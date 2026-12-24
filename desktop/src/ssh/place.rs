//! On which computer the open chat works. It stands over the list of the sidebar,
//! in the bar over the chat and on the task bar, with the address first: whoever
//! works on two computers at once must not have to look for it.
use super::{Profile, Ui, message};
use crate::{
    app::App,
    fit::fit,
    kit::{badge, tip},
    layout::ROW,
    navigation::entry,
    theme::{Ink, RADIUS, surface, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    font::Weight,
    widget::{column, container, row, space, tooltip},
};

const CARD_H: f32 = 54.;
const GAP: f32 = 4.;
/// Room between the way back and what stands below it.
const BELOW: f32 = 8.;

impl Profile {
    /// Its address without the account. The usual port goes without saying.
    pub(crate) fn place(&self) -> String {
        match self.port.as_str() {
            "22" => self.host.clone(),
            port => format!("{}:{port}", self.host),
        }
    }
}
impl App {
    /// The other computer that the open chat works on, or that this window is for.
    pub(crate) fn there(&self) -> Option<&Profile> {
        let own = self.ssh.own.as_ref().map(|own| &own.profile);
        self.ssh_link().map(|l| &l.profile).or(own)
    }
    /// How far the card moves down what stands below it in the sidebar.
    pub(crate) fn place_height(&self) -> f32 {
        match self.ssh_link() {
            Some(_) if self.is_far() => CARD_H + BELOW,
            Some(_) => CARD_H + GAP + ROW + BELOW,
            None => 0.,
        }
    }
    /// The computer, and the way back to this one.
    pub(crate) fn place_card(&self, c: Ink) -> Option<El<'_>> {
        let link = self.ssh_link()?;
        let there = &link.profile;
        let same = |host: &str| there.name.eq_ignore_ascii_case(host);
        let (words, tone) = match link.pipe.closed() {
            true => ("Bağlantı kesildi".to_owned(), c.red),
            // Its name in the list says more, unless it is the address again.
            false if !same(&there.host) && !same(&there.guess()) => {
                (format!("Uzak sunucu · {}", there.name), c.muted)
            }
            false => ("Uzak sunucu".to_owned(), c.muted),
        };
        let name = fit(there.place())
            .size(14.)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let head = row![name, badge("SSH", c.copper)].spacing(8);
        let body = column![head.align_y(Center), small(words, tone)].spacing(2);
        let card = container(
            row![glyph("server", c.copper, 18.), body]
                .spacing(10)
                .align_y(Center),
        )
        .width(Fill)
        .center_y(CARD_H)
        .padding([0, 10])
        .clip(true)
        .style(move |_| surface(c.copper.scale_alpha(0.1), c.copper.scale_alpha(0.4), RADIUS));
        let hint = format!("{}\n{}", there.name, there.address());
        // A window of its own shows nothing of this computer.
        let back = (!self.is_far()).then(|| {
            let back = entry("back", "Bu bilgisayara dön", message(Ui::Local), false, c);
            column![space().height(GAP), back]
        });
        let all = column![
            tip(card, hint, tooltip::Position::Right),
            back,
            space().height(BELOW)
        ];
        Some(all.into())
    }
}
