//! The line below the message box: where a message will act, or what Ortak
//! has to say, and on the right how much of the quota is left.
use super::NARROW;
use crate::lang::text;
use crate::{
    app::{App, Menu, Msg, Page},
    bleed::bleed,
    fit::fit,
    kit::tip,
    layer::focusable,
    theme::{Ink, control, surface},
    view::{El, glyph, short_name, small},
    worker::Command,
};
use huddlemux_core::{allowance::pct, connection::Connection, mode::Mode};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    widget::{Row, button, container, row, space, tooltip},
};

pub const FOOT_H: f32 = 28.;
/// Quota bars need this much chat width, two quotas this much, and so do both sentences
/// about the permissions of a new chat.
const BARS: f32 = 620.;
const PAIR: f32 = 480.;
const BOTH: f32 = 700.;
const BAR_W: f32 = 44.;

/// Quiet until it matters.
pub(crate) fn tone(used: f64, c: Ink) -> Color {
    if used >= 90. {
        c.red
    } else if used >= 75. {
        c.gold
    } else {
        c.muted
    }
}
/// As full as the quota still is.
fn bar<'a>(left: f64, ink: Color) -> El<'a> {
    let filled = left.clamp(0., 100.) as f32 / 100. * BAR_W;
    let filled = if left > 0. { filled.max(2.) } else { 0. };
    container(
        container(space().width(filled).height(4))
            .style(move |_| surface(ink, Color::TRANSPARENT, 2.)),
    )
    .width(BAR_W)
    .height(4)
    .style(move |_| surface(ink.scale_alpha(TRACK), Color::TRANSPARENT, 2.))
    .into()
}
/// The empty part of a bar, in the colour of the full one.
pub(crate) const TRACK: f32 = 0.18;
/// A bar has the colour of the assistant it belongs to, until something runs out.
pub(crate) fn lasting(used: f64, conn: Connection, c: Ink) -> Color {
    let tone = tone(used, c);
    if tone == c.muted {
        c.chart(conn.provider())
    } else {
        tone
    }
}

impl App {
    /// What a new chat may do without asking. None once a mode was picked: its chip
    /// says it.
    fn unasked(&self) -> Option<String> {
        const FREE: &str = "İzin verdiğin araçlar sormadan çalışır";
        let t = self.current();
        let conn = t.chat.connection;
        if t.ssh.is_some() || t.homeless() || conn.api() {
            return None;
        }
        if conn.profile().is_some() {
            return Some(format!("{FREE}, ücret doğabilir"));
        }
        let own = match conn {
            Connection::Claude => "Claude Code",
            _ => short_name(conn),
        };
        let words = match self.chat_width() >= BOTH {
            true => format!("{own} ayarların geçerli. {FREE}."),
            false => FREE.into(),
        };
        (t.rights.mode == Mode::Provider).then_some(words)
    }
    /// What the left side says, with its sign.
    fn standing_line(&self) -> (&'static str, String) {
        let t = self.current();
        let f = &t.followups;
        let conn = t.chat.connection;
        // The words from the box stand over it.
        if f.direction.is_some() && f.sent().is_none() && !self.writes() {
            if f.sent_at.is_some_and(|at| at.elapsed().as_secs() >= 2) {
                ("info", "Asistanın mesajı kabul etmesi bekleniyor…".into())
            } else {
                ("", "Mesaj çalışan yanıta iletiliyor…".into())
            }
        } else if f.later.is_some() {
            ("", "Git bilgisi okunuyor, bitince mesajın gidecek…".into())
        } else if t.busy && t.response.is_none() && !t.cancelled {
            let words = match &t.order {
                Some(Command::Open(true)) => "Geçmiş yükleniyor…",
                Some(Command::Configure(..)) => "Seçim uygulanıyor…",
                _ => "Seçenekler yükleniyor…",
            };
            ("", words.into())
        } else if !t.notice.is_empty() {
            ("info", t.notice.clone())
        } else if let Some(words) = t.brings_words() {
            ("up", words)
        } else if t.busy && t.ssh.is_some() && !t.pictures.is_empty() {
            let words = "Dosyalı mesaj sıraya giremez, yanıt bitince gönder";
            ("info", words.into())
        } else if t.busy && f.can_steer && self.writes() && !t.pictures.is_empty() {
            (
                "",
                "Görselli mesaj sıraya eklenir, yanıt bitince gider".into(),
            )
        } else if t.busy && f.can_steer && self.writes() {
            ("", self.sending())
        } else if t.busy
            && !t.cancelled
            && f.accepted_at.is_some_and(|at| at.elapsed().as_secs() < 5)
        {
            (
                "info",
                "Asistan mesajı aldı. Çalışan işlem devam edebilir.".into(),
            )
        } else if t.makes() {
            self.place_words()
        } else if conn.api() {
            ("info", crate::view::PRICE.into())
        } else if t.ssh.is_some() {
            let link = self.ssh_link();
            let place = link.map(|l| format!("{}: {}", l.profile.name, l.place()));
            ("server", place.unwrap_or_default())
        } else if t.homeless() {
            (
                "info",
                "Bir proje ya da projesiz sohbet seç, yazdıkların kalır".into(),
            )
        } else {
            self.place_words()
        }
    }
    pub(super) fn foot(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let told = self.followups_still() && t.notice.is_empty();
        let refused = self.mode_refused().filter(|_| told);
        let (sign, words, ink) = match refused {
            Some(words) => ("shield", words, c.gold),
            None => {
                let (sign, words) = self.standing_line();
                (sign, words, c.muted)
            }
        };
        let sign = (!sign.is_empty()).then(|| glyph(sign, ink, 13.));
        // Before the first message the folder is a choice.
        let left: El = if ink == c.muted && t.notice.is_empty() && self.picks_place() {
            let open = self.menu == Some(Menu::Place);
            let face = row![
                sign,
                fit(words).size(12.).color(if open { c.fg } else { ink }),
                glyph("down", c.muted, 12.)
            ];
            let msg = Msg::Menu(Menu::Place);
            let face = button(face.spacing(6).align_y(Center).height(Fill))
                .padding([0, 7])
                .height(FOOT_H - 4.)
                .style(move |t, s| control(t, s, open))
                .on_press(msg.clone());
            let hint = "Sohbetin çalışacağı yeri seç";
            let face = tip(focusable(face.into(), msg), hint, tooltip::Position::Top);
            container(bleed(face, 7.)).width(Fill).into()
        } else {
            row![sign, fit(words).size(12.).color(ink).width(Fill)]
                .spacing(6)
                .align_y(Center)
                .width(Fill)
                .into()
        };
        let gauges = !t.docs.is_empty() && t.show_hud && self.prefs.gauges != 2;
        let right = if gauges {
            self.quotas(c)
        } else if t.docs.is_empty() {
            self.unasked().map(|words| self.permits(words, c))
        } else {
            None
        };
        let aside = self.drafts_aside(c);
        let heat = self.cache_heat(c);
        let rule_pill = self.has_suggested_rule().then(|| {
            let btn = button(
                row![glyph("plus", c.mint, 11.), small("Kurala ekle", c.mint)]
                    .spacing(4)
                    .align_y(Center),
            )
            .padding([2, 6])
            .style(|t, s| control(t, s, false))
            .on_press(
                crate::suite::Act::Intel(crate::suite::intel_ui::IntelAct::OpenSuggestedRule)
                    .into(),
            );
            tip(
                btn,
                "Son düzeltmeni AGENTS.md / CLAUDE.md / GEMINI.md kurallarına ekle",
                tooltip::Position::Top,
            )
        });
        container(
            row![left, rule_pill, heat, aside, right]
                .spacing(12)
                .align_y(Center),
        )
        .width(Fill)
        .padding([0, 14])
        .center_y(FOOT_H)
        .clip(true)
        .into()
    }
    /// #1 Prompt Cache Heat Timer: shows warm 5-minute prompt-cache countdown (0 extra tokens).
    fn cache_heat(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        if t.busy || t.docs.is_empty() || self.chat_width() < NARROW {
            return None;
        }
        let last_at = t.docs.iter().rev().find_map(|d| {
            d.attempt
                .as_ref()
                .and_then(|a| a.ended)
                .or_else(|| (!d.user).then_some(d.at).flatten())
        })?;
        let elapsed = huddlemux_core::time::now().saturating_sub(last_at);
        if !(0..300).contains(&elapsed) {
            return None;
        }
        let left = (300 - elapsed) as u64;
        let urgent = left < 60;
        let tone = if urgent { c.gold } else { c.mint };
        let label = if left >= 60 {
            format!(
                "{} ≈ {}{}",
                crate::lang::say("Önbellek"),
                left.div_ceil(60),
                crate::lang::say("dk")
            )
        } else {
            format!(
                "{} ≈ {left}{}",
                crate::lang::say("Önbellek"),
                crate::lang::say("sn")
            )
        };
        let hint = "Tahmini 5 dakikalık önbellek süresi. Gerçek süre ve tasarruf sağlayıcıya göre değişir.";
        let dot = container(space().width(6).height(6))
            .style(move |_| surface(tone, Color::TRANSPARENT, 3.));
        let pill = row![dot, small(label, tone)].spacing(5).align_y(Center);
        Some(tip(pill, hint, tooltip::Position::Top))
    }
    /// Nothing is on its way to the assistant that the line has to tell first.
    fn followups_still(&self) -> bool {
        let t = self.current();
        t.followups.direction.is_none() && (!t.busy || t.response.is_some())
    }
    /// Words about the permissions. They lead to the choice where there is one.
    fn permits(&self, words: String, c: Ink) -> El<'_> {
        let words = small(words, c.muted);
        if !self.current().governed() || self.chat_width() < NARROW {
            return words;
        }
        let msg = Msg::Menu(Menu::Mode);
        let face = button(container(words).center_y(Fill))
            .padding([0, 7])
            .height(FOOT_H - 4.)
            .style(|t, s| control(t, s, false))
            .on_press(msg.clone());
        let hint = "İzinleri değiştir";
        let face = tip(focusable(face.into(), msg), hint, tooltip::Position::Top);
        bleed(face, 7.)
    }
    fn quotas(&self, c: Ink) -> Option<El<'_>> {
        let width = self.chat_width();
        let bars = self.prefs.gauges == 0 && width >= BARS;
        let count = if width >= PAIR { 2 } else { 1 };
        let mut rights: Vec<_> = self
            .rights()
            .into_iter()
            .filter_map(|r| r.used.map(|used| (100. - used, r)))
            .take(2)
            .collect();
        // One place goes to the quota that runs out first.
        if count == 1 {
            rights.sort_by(|a, b| a.0.total_cmp(&b.0))
        }
        let rights = &rights[..rights.len().min(count)];
        if rights.is_empty() {
            return None;
        }
        let mut line = Row::new().spacing(14).align_y(Center).height(Fill);
        let mut hint = Vec::new();
        for (left, r) in rights {
            let rest = format!("%{} kaldı", pct(*left));
            let again = r.reset.map(|at| {
                let when = crate::usage::renewal(at, huddlemux_core::time::now());
                format!(", {when}")
            });
            hint.push(format!("{}: {rest}{}", r.name, again.unwrap_or_default()));
            let tone = tone(100. - left, c);
            let ink = if tone == c.muted { c.fg } else { tone };
            let fill = lasting(100. - left, self.current().chat.connection, c);
            line = line.push(
                row![
                    small(r.name.clone(), c.muted),
                    bars.then(|| bar(*left, fill)),
                    (tone == c.red).then(|| glyph("warn", c.red, 13.)),
                    text(rest).size(12).color(ink)
                ]
                .spacing(6)
                .align_y(Center),
            )
        }
        let msg = Msg::Page(Page::Usage);
        let face = button(line)
            .padding([0, 7])
            .height(FOOT_H - 4.)
            .style(|t, s| control(t, s, false))
            .on_press(msg.clone());
        let face = tip(
            focusable(face.into(), msg),
            hint.join("\n"),
            tooltip::Position::Top,
        );
        Some(bleed(face, 7.))
    }
}
