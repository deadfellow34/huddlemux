//! How a message is sent, and what a chat shows of the work behind an answer.
use super::{DEPTH, Depth, Reading, Set, named};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    kit::{group, mark_in, segmented, setting, setting_in, still, switch, tick},
    layer::focusable,
    theme::{Ink, RADIUS},
    view::{El, short_name, small},
};
use huddlemux_core::connection::Connection;
use iced::{
    Alignment::Center,
    Border, Color,
    widget::{Row, button, column, row},
};

impl App {
    pub(super) fn chat_settings(&self, c: Ink) -> El<'_> {
        let p = &self.prefs;
        let depth = Depth::of(p);
        let levels = Depth::ALL.map(|one| (one.title(), one == depth, one.set(p).into()));
        // Without the work, what only shapes it rests where it is.
        let shown = depth != Depth::Off;
        let full = depth == Depth::Full;
        let shapes = |title: &'static str, hint: &'static str, on: bool, msg: Set| {
            // In full, the steps stay open whatever these two say.
            let rests = full && !matches!(msg, Set::Steps(_) | Set::Reading(_));
            Some(if shown && !rests {
                setting(title, hint, switch(on, msg.into(), c), c)
            } else {
                setting_in(c.muted, title, hint, still(on, c), c)
            })
        };
        let work = [
            Some(setting(DEPTH, depth.hint(), segmented(levels, c), c)),
            shapes(
                "Araç adımlarını göster",
                "Okunan dosyalar, çalışan komutlar ve değişiklikler.",
                p.steps,
                Set::Steps(!p.steps),
            ),
            shapes(
                "Düşünceleri göster",
                "Asistan düşünürken düşüncesi açık durur, bitenler tek satıra iner.",
                p.reading.thoughts,
                Set::Reading(Reading {
                    thoughts: !p.reading.thoughts,
                    ..p.reading
                }),
            ),
            shapes(
                "Yanıt sürerken açık tut",
                "Kapalıyken adımlar tek satırda durur, o satıra basınca açılır.",
                p.expand,
                Set::Expand(!p.expand),
            ),
            shapes(
                "Yanıt bitince daralt",
                "Bütün adımlar tek satıra toplanır.",
                p.collapse,
                Set::Collapse(!p.collapse),
            ),
            Some(self.thoughts(shown, c)),
            Some(setting(
                "Alt ajanları göster",
                "Sohbette başlatılan ajanların durumu ve sonucu.",
                switch(p.subagents, Set::Agents(!p.subagents).into(), c),
                c,
            )),
            Some(setting(
                "Bekleme sözcükleri",
                "Mesaj kutusunun üstünde değişir. Gerçek durumu görmek için sözcüğün üzerine gel veya Klasik’i seç.",
                crate::kit::pick(
                    crate::lang::waiting::Style::ALL.to_vec(),
                    Some(p.waiting_words),
                    |s| Set::WaitingWords(s).into(),
                    c,
                ),
                c,
            )),
        ];
        let policy = [
            (0, "Her sohbette sor"),
            (1, "Program kapanana kadar"),
            (2, "Bu projede hep"),
        ]
        .map(|(n, label)| (label, p.bypass_policy == n, Set::BypassPolicy(n).into()));
        let hint = match p.bypass_policy {
            1 => {
                "Bir sohbette tam yetki verdiğin bilgisayarda yeni sohbetler de onunla başlar. Program kapanınca unutulur."
            }
            2 => {
                "Bir sohbette tam yetki verdiğin projede yeni sohbetler de onunla başlar, program kapansa da. Sohbette başka bir izin seçince geri alınır."
            }
            _ => "Tam yetki yalnızca verdiğin sohbette geçerlidir, yeni sohbette yeniden sorulur.",
        };
        let bypass = setting("Tam yetkiyi hatırla", hint, segmented(policy, c), c);
        let note = "Bu seçenekler yalnızca görünümü değiştirir, modelin çabası aynı kalır.";
        let work = column![
            group("Yanıtın arkasındaki iş", work, c),
            small(note, c.muted)
        ];
        column![
            self.begin_settings(c),
            self.typing_settings(c),
            work.spacing(12),
            self.browser_settings(c),
            self.size_settings(c),
            self.agent_limits(c),
            group("İzin politikası", [Some(bypass)], c)
        ]
        .spacing(22)
        .into()
    }
    fn agent_limits(&self, c: Ink) -> El<'_> {
        let rows = crate::platform::limits::SUPPORTED.map(|conn| {
            let input = |ssh: bool| {
                let old = self.prefs.agent_limits.get(conn, ssh);
                let value = old.map(|n| n.to_string()).unwrap_or_default();
                let scope = if ssh { "ssh" } else { "local" };
                let field = crate::kit::field("Varsayılan", &value)
                    .id(format!("agent-limit-{}-{scope}", conn.provider().bin()))
                    .width(106)
                    .on_input(move |s| {
                        let n = if s.is_empty() {
                            None
                        } else {
                            s.parse().ok().or(old)
                        };
                        Set::AgentLimit(conn, ssh, n).into()
                    });
                column![
                    small(if ssh { "SSH" } else { "Bu bilgisayar" }, c.muted),
                    field
                ]
                .spacing(4)
            };
            let (name, hint) = match conn {
                Connection::Claude => ("Claude Code", "Standart alt ajanlar için oturum sınırı."),
                Connection::Codex => ("Codex", "Açık alt ajan sınırı. Ana ajan sayılmaz."),
                _ => (
                    "Antigravity (agy)",
                    "Alt ajan sınırı modele talimat olarak iletilir. Model bu sayıyı aşabilir.",
                ),
            };
            Some(setting(
                name,
                hint,
                row![input(false), input(true)].spacing(12),
                c,
            ))
        });
        let hands = self.hands_settings(c).into_iter().map(Some);
        let limits = column![
            group("Eş zamanlı alt ajan sınırı", std::iter::once(Some(self.agents_switch(c))).chain(rows), c),
            small("1–255 arası bir sayı gir. Sağlayıcının varsayılanı için alanı boşalt. Sohbette ayrı bir sınır seçersen o değer geçerli olur.", c.muted)
        ].spacing(10);
        column![group("Alt ajanlar", hands, c), limits]
            .spacing(22)
            .into()
    }
    /// Whose summaries show.
    fn thoughts(&self, shown: bool, c: Ink) -> El<'_> {
        let all = Connection::ALL.iter().filter(|conn| !conn.api());
        let chips = all.fold(Row::new().spacing(8), |chips, &conn| {
            let on = self.prefs.provider_enabled(conn.provider());
            chips.push(chip(conn, on, shown, c))
        });
        let title = "Özeti gösterilen asistanlar";
        let hint = "Codex ve Claude seçimi API bağlantıları için de geçerlidir.";
        let row = column![
            text(title)
                .size(14)
                .color(if shown { c.fg } else { c.muted }),
            small(hint, c.muted),
            iced::widget::container(chips.wrap().vertical_spacing(8))
                .padding(iced::Padding::ZERO.top(8))
        ];
        named(title, hint, row.spacing(3))
    }
}
fn chip<'a>(conn: Connection, on: bool, shown: bool, c: Ink) -> El<'a> {
    let provider = conn.provider();
    let msg: Msg = Set::Thoughts(provider, !on).into();
    let ink = if on && shown { c.fg } else { c.muted };
    let sign = if shown {
        c.provider(provider)
    } else {
        c.strong
    };
    let mut box_ink = c;
    if !shown {
        box_ink.muted = c.strong
    }
    let face = button(
        row![
            tick(on.then_some("check"), true, box_ink),
            mark_in(provider, 14., sign),
            text(short_name(conn)).size(13).color(ink)
        ]
        .spacing(8)
        .align_y(Center),
    )
    .padding([6, 10])
    .on_press_maybe(shown.then(|| msg.clone()))
    .style(move |_, status| {
        let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(if hot { c.active } else { Color::TRANSPARENT }.into()),
            border: Border::default().rounded(RADIUS).width(1).color(if hot {
                c.strong
            } else {
                c.edge
            }),
            ..Default::default()
        }
    });
    match shown {
        true => focusable(face.into(), msg),
        false => face.into(),
    }
}
