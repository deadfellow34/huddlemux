//! What is left of the quotas, and what was used of tokens. Quotas are what
//! the providers tell; the history is counted from the logs of this computer.
use crate::{
    app::{App, Msg, Page, Tab},
    kit::{Look, heading, press, sheet},
    navigation::tool,
    preferences::{SCROLL_GAP, SCROLLBAR, USAGE, body_width, pane},
    theme::Ink,
    view::{El, label, small},
};
use huddlemux_core::{allowance::Card, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Size,
    widget::{column, container, row, space},
};
mod ask;
mod card;
mod chart;
mod history;
mod low;
#[cfg(any(test, feature = "visual-test"))]
mod samples;
#[cfg(test)]
mod tests;
pub(crate) mod week;
pub(crate) use ask::{Answer, Asked, keep};
use card::Shape;
pub(crate) use card::{moment, renewal};
pub(crate) use low::Told;
#[cfg(any(test, feature = "visual-test"))]
pub(crate) use samples::{sample_cards, sample_report};

/// Room around what the sheet of the quotas says.
const INSET: f32 = 18.;

/// "24 Aralık", with the year when it is another one.
fn date(at: i64, now: i64) -> String {
    let year = |at| time::calendar(at).rsplit(' ').next().map(str::to_owned);
    let date = time::calendar(at);
    match date.rsplit_once(' ') {
        Some((day, _)) if year(at) == year(now) => day.to_owned(),
        _ => date,
    }
}
/// "Bugün", or the date of another day.
fn day_name(at: i64, now: i64) -> String {
    if time::day(at) == time::day(now) {
        return "Bugün".into();
    }
    date(at, now)
}
/// "24 Ara"
fn day_month(at: i64) -> String {
    let date = time::calendar(at);
    let mut parts = date.split(' ');
    let (day, month) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    format!("{day} {}", month.chars().take(3).collect::<String>())
}
impl crate::data::Usage {
    /// Whether a part of the history is left out on purpose.
    fn filtered(&self) -> bool {
        self.filter.is_some() || !self.model.is_empty()
    }
}
impl App {
    pub(crate) fn usage_view(&self, c: Ink) -> El<'_> {
        let u = &self.usage;
        let now = time::now();
        let local = self.current().ssh.is_none();
        let title = match self.ssh_link() {
            _ if local => "Kalan kota".to_owned(),
            Some(link) => format!("{} üzerindeki kalan kota", link.profile.name),
            None => "Kalan kota".to_owned(),
        };
        let state = if u.loading || local && self.asked.busy() {
            Some("Güncelleniyor…".to_owned())
        } else {
            (u.report.at > 0).then(|| format!("{} güncellendi", time::ago(now - u.report.at)))
        };
        let head = row![
            heading(title, c),
            space().width(Fill),
            state.map(|words| small(words, c.muted)),
            tool("refresh", "Yenile", Msg::QuotaRefresh, c)
        ]
        .spacing(4)
        .align_y(Center);
        let error = (!u.error.is_empty()).then(|| label(&u.error, c.red));
        let lost = !local
            && (self.current().ssh.as_ref().is_some_and(|s| s.lost)
                || self.ssh_link().is_none_or(|l| l.pipe.closed()));
        if lost {
            let words = "SSH bağlantısı kesildi. Yeniden bağlanınca ölçümler gelir.";
            return column![head, error, small(words, c.muted)]
                .spacing(12)
                .into();
        }
        // Nothing is said about what was not counted yet.
        if self.usage_owner() != u.owner || u.report.at == 0 {
            return column![head, error].spacing(12).into();
        }
        let lined = |card: &&Card| {
            let mut windows = card.windows.iter();
            windows.any(|w| card::pace(w, card.at, now).is_some())
        };
        let legend = self.quota_cards().iter().any(lined).then(|| {
            let words = "Dik çizgi, kotanı eşit kullansaydın şimdi kalacak olanı gösterir.";
            small(words, c.muted)
        });
        let far = (!local).then(|| {
            let words = "Seçili uzak projenin geçmişi ve uzak bilgisayardaki hesabın ölçümleri.";
            small(words, c.muted)
        });
        let page = column![
            column![head, error, self.quota_sheet(now, c), legend, far].spacing(10),
            self.history(now, c)
        ]
        .spacing(22)
        .width(Fill);
        let page = container(page).padding(Padding::ZERO.top(4).bottom(24));
        pane(page).id(USAGE).into()
    }
    /// Every assistant in one sheet, so that nothing stands apart from the others.
    fn quota_sheet(&self, now: i64, c: Ink) -> El<'_> {
        let cards = self.quota_cards();
        if cards.is_empty() {
            let words =
                "Kota bilgisi Codex, Claude Code veya Antigravity kurulunca burada görünür.";
            let open = press(
                "Bağlantıları aç",
                Look::Outline,
                Some(Msg::Page(Page::Connections)),
            );
            let words = container(small(words, c.muted)).width(Fill);
            let line = row![words, open].spacing(16).align_y(Center);
            return sheet([line.into()], Padding::from(16), c);
        }
        let body = body_width(Size::new(self.width, self.height));
        let shape = Shape::of(body - SCROLLBAR - SCROLL_GAP - 2. * INSET);
        // Those that told nothing stand below the others.
        let (told, silent): (Vec<&Card>, Vec<&Card>) =
            cards.into_iter().partition(|card| !card.windows.is_empty());
        let told = told.chunk_by(|a, b| a.provider == b.provider);
        let told = told.map(|cards| self.account(cards, shape, now, c));
        let silent = silent.iter().map(|card| self.no_quota(card, shape, now, c));
        sheet(told.chain(silent), Padding::from(INSET), c)
    }
}

impl App {
    pub(crate) fn rights(&self) -> Vec<huddlemux_core::indicators::Indicator> {
        self.rights_of(self.current())
    }
    /// What is left of the quota that a chat uses.
    pub(crate) fn rights_of(&self, t: &Tab) -> Vec<huddlemux_core::indicators::Indicator> {
        let cards = self.quota_cards_of(t);
        huddlemux_core::indicators::rights_for(
            t.chat.connection,
            &cards,
            &t.state.model,
            time::now(),
        )
    }

    fn quota_cards_of(&self, t: &Tab) -> Vec<Card> {
        let conn = t.chat.connection;
        let cleared = t.limits_known
            && t.limits.is_empty()
            && t.ssh
                .as_ref()
                .is_none_or(|s| s.lost || !s.terminal.is_empty());
        if cleared {
            Vec::new()
        } else {
            let local = t.chat.native.is_none() && t.ssh.is_none();
            let mut sources: Vec<&[Card]> = vec![];
            if local {
                sources.push(&self.library.cards);
                sources.push(&self.asked.cards);
            }
            if t.chat.native.is_none() && self.usage.owner == self.owner_of(t) {
                sources.push(&self.usage.report.cards)
            }
            sources.push(&t.limits);
            huddlemux_core::allowance::combined(
                conn.provider(),
                if local { t.chat.quota.as_ref() } else { None },
                &sources,
            )
        }
    }
}
