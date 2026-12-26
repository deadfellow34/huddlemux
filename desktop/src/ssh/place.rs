//! On which computer the open chat works. It stands over the list of the sidebar,
//! in the bar over the chat and on the task bar, with the address first: whoever
//! works on two computers at once must not have to look for it.
use super::{Access, Profile, Ui, message, page};
use crate::{
    app::App,
    fit::{fit, raw},
    kit::{badge, lamp, tip},
    layout::ROW,
    navigation::{entry, tool},
    theme::{Ink, RADIUS, colors, surface, weight},
    view::{El, cut, glyph, line, small},
};
use iced::{
    Alignment::Center,
    Border,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Row, button, column, container, row, space, tooltip},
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
        let name = raw(there.place())
            .width(Fill)
            .size(14.)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let head = row![name, badge("SSH", c.copper)].spacing(8);
        let detail = fit(words).size(crate::fonts::small().size()).color(tone);
        let body = column![head.align_y(Center), detail].spacing(2).width(Fill);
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
    /// Always-visible saved SSH quick-switch dock pinned above the sidebar footer.
    pub(crate) fn ssh_dock(&self, c: Ink) -> Option<El<'_>> {
        if self.is_far() || self.ssh.profiles.is_empty() {
            return None;
        }
        let active_id = self.ssh_link().map(|l| l.profile.id());
        let trying_id = self.ssh.trying();
        let head = row![
            glyph("server", c.muted, 12.),
            fit("Uzak bilgisayarlar")
                .width(Fill)
                .size(12.)
                .font(weight(Weight::Semibold))
                .color(c.muted),
            tool("plus", "Bilgisayar ekle", page(Access::Ssh), c),
            tool("settings", "Bilgisayarları yönet", page(Access::Connect), c),
        ]
        .spacing(5)
        .align_y(Center);

        let mut pills: Vec<El<'_>> = Vec::new();
        if self.current().ssh.is_some() {
            let local_btn = button(
                row![
                    glyph("computer", c.fg, 12.),
                    crate::lang::text("Bu PC")
                        .size(12)
                        .font(weight(Weight::Medium))
                        .color(c.fg)
                ]
                .spacing(5)
                .align_y(Center),
            )
            .padding([4, 8])
            .style(|theme, status| {
                let c = colors(theme);
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(if hot { c.active } else { c.layer }.into()),
                    text_color: c.fg,
                    border: Border::default().rounded(7.).width(1).color(if hot {
                        c.strong
                    } else {
                        c.edge
                    }),
                    ..Default::default()
                }
            })
            .on_press(message(Ui::Local));
            pills.push(tip(local_btn, "Bu bilgisayara dön", tooltip::Position::Top));
        }

        const MAX_PILLS: usize = 6;
        for p in self.ssh.profiles.iter().take(MAX_PILLS) {
            let id = p.id();
            let link = self
                .ssh
                .links
                .values()
                .find(|l| l.profile.id() == id && !l.pipe.closed());
            let connected = link.is_some();
            let active = active_id.as_deref() == Some(id.as_str());
            let trying = trying_id.as_deref() == Some(id.as_str());
            let status_sign: El<'_> = if connected {
                lamp(c.success)
            } else if trying {
                small("…", c.gold)
            } else {
                glyph("server", if active { c.copper } else { c.muted }, 12.)
            };
            let label_text = cut(&p.name, 16);
            let label = raw(label_text)
                .size(12.)
                .font(weight(if active {
                    Weight::Semibold
                } else {
                    Weight::Medium
                }))
                .color(if active || connected { c.fg } else { c.muted });
            let pill = button(row![status_sign, label].spacing(5).align_y(Center))
                .padding([4, 8])
                .style(move |theme, status| {
                    let c = colors(theme);
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    let (bg, border) = if active {
                        (
                            c.copper.scale_alpha(if hot { 0.22 } else { 0.14 }),
                            c.copper.scale_alpha(0.55),
                        )
                    } else if hot {
                        (c.active, c.strong)
                    } else {
                        (c.layer, c.edge)
                    };
                    button::Style {
                        background: Some(bg.into()),
                        text_color: c.fg,
                        border: Border::default().rounded(7.).width(1).color(border),
                        ..Default::default()
                    }
                })
                .on_press(message(Ui::Test(Some(p.clone()))));
            let state_word = if let Some(l) = link {
                format!("Bağlı · {}", super::computers::folder(&l.dir))
            } else if trying {
                "Bağlanıyor…".to_owned()
            } else {
                "Bağlanmak için tıkla".to_owned()
            };
            let tip_text = format!("{}\n{}\n{}", p.name, p.address(), state_word);
            pills.push(tip(pill, tip_text, tooltip::Position::Top));
        }

        if self.ssh.profiles.len() > MAX_PILLS {
            let extra = self.ssh.profiles.len() - MAX_PILLS;
            let more = button(small(format!("+{extra}"), c.muted))
                .padding([4, 8])
                .style(|theme, status| {
                    let c = colors(theme);
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: Some(if hot { c.active } else { c.sunken }.into()),
                        text_color: c.muted,
                        border: Border::default().rounded(7.).width(1).color(c.edge),
                        ..Default::default()
                    }
                })
                .on_press(page(Access::Connect));
            pills.push(tip(
                more,
                "Tüm bilgisayarları göster",
                tooltip::Position::Top,
            ));
        }

        let strip = Row::with_children(pills)
            .spacing(5)
            .wrap()
            .vertical_spacing(5);
        let box_view = container(column![head, strip].spacing(5))
            .width(Fill)
            .padding(Padding::from([6, 4]).bottom(8));
        Some(column![line(c), box_view].into())
    }
}

#[cfg(test)]
#[test]
fn english_dock_keeps_distinct_user_supplied_names() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.ssh.profiles[0].name = "Sunucu".to_owned();
    a.ssh.profiles[1].name = "Server".to_owned();
    a.prefs.language = crate::lang::Language::English;
    a.left = true;
    let seen = crate::testing::Window::new().texts(&a);
    assert!(seen.iter().any(|word| word == "Sunucu"));
    assert!(seen.iter().any(|word| word == "Server"));
}
