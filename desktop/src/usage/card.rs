//! One part for each assistant: how much of every quota is left and until when.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    kit::{Look as Face, badge, mark, press, tip},
    probes::State,
    theme::{Ink, surface, weight},
    view::{El, glyph, provider_name, small},
};
use huddlemux_core::{
    allowance::{Card, Window},
    connection::{Connection, Profile},
    model::Provider,
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::{Fill, FillPortion},
    font::Weight,
    widget::{Column, Row, column, container, progress_bar, row, space, stack, tooltip},
};

/// A reading older than this is still shown while its window runs (usage
/// only grows within a window), but with its age and faded.
const AGED: i64 = time::DAY;
/// Gauge alpha for an aged reading.
pub(super) const FADED: f32 = 0.4;
/// A quota that ends sooner than this is worth a colour.
const SOON: i64 = time::DAY;
/// Remaining percent at or below which a row is red and check_low warns.
pub(super) const LOW: f64 = 10.;
const NBSP: char = '\u{a0}';
/// Height of a gauge, and of the mark on it.
const GAUGE: f32 = 6.;
const PACE: f32 = 12.;
/// The names of the assistants stand in a lane of their own, so that all gauges begin at
/// one line.
const WHO: f32 = 190.;
const LANE: f32 = 24.;
/// Narrowest gauge: the line below it, "5g 20sa sonra yenilenir, 28 Aralık 19:40".
const NARROWEST: f32 = 230.;
const APART: f32 = 28.;
/// More beside each other are too short to compare.
const MOST: usize = 3;

/// How the parts of the assistants use the width they have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    /// The name stands beside the gauges, not above them.
    pub beside: bool,
    /// Gauges in a line.
    pub across: usize,
}
impl Shape {
    pub fn of(room: f32) -> Self {
        let fit = |room: f32| ((room + APART) / (NARROWEST + APART)).floor().max(1.) as usize;
        let beside = fit(room - WHO - LANE);
        let above = fit(room);
        Self {
            beside: beside > 1 || above == 1 && room > WHO + LANE + NARROWEST,
            across: if beside > 1 { beside } else { above }.min(MOST),
        }
    }
}

/// "6g önce ölçüldü" for a reading taken more than a day before `now`. None
/// for an unknown time (a snapshot without a cache) and for a clock ahead.
/// No-break spaces keep the words together when a narrow card wraps the line.
pub(super) fn age(measured: i64, now: i64) -> Option<String> {
    let secs = now.saturating_sub(measured);
    (measured > 0 && secs > AGED).then(|| format!("{}{NBSP}önce{NBSP}ölçüldü", time::age(secs)))
}
/// Who told the reading. The core names the way it came.
fn source(name: &str) -> &'static str {
    match name {
        "App Server" => "Codex’ten",
        "Yerel kayıt" => "Codex’in son kaydından",
        "Claude Code" | "Claude usage_report" => "Claude Code’dan",
        "Claude Code · rate_limit_event" => "Claude’un son yanıtından",
        "statusLine" => "Claude Code’un durum satırından",
        "agy usage --json" => "Antigravity’den",
        _ => "Kayıtlı ölçümden",
    }
}
/// Where the reading comes from and how old it is.
pub(super) fn header(data: &Card, now: i64) -> String {
    if data.at <= 0 {
        return "Henüz ölçülmedi".into();
    }
    let aged = age(data.at, now);
    let aged = aged.unwrap_or_else(|| time::ago(now - data.at));
    format!("{}, {aged}", source(&data.source))
}
/// "yarın 08:00" for a time near now, "24 Aralık 08:00" for another.
pub(crate) fn moment(at: i64, now: i64) -> String {
    let clock = time::clock(at);
    match time::day(at) - time::day(now) {
        0 => format!("bugün {clock}"),
        1 => format!("yarın {clock}"),
        _ => format!("{} {clock}", super::date(at, now)),
    }
}
/// "2g 4sa sonra yenilenir, 24 Aralık 08:00"
pub(crate) fn renewal(at: i64, now: i64) -> String {
    format!("{}, {}", again(at, now), moment(at, now))
}
/// The same without the hour and the day.
pub(crate) fn again(at: i64, now: i64) -> String {
    // Whole minutes, and at least one of them.
    let when = time::elapsed((at - now).max(60).unsigned_abs() / 60 * 60);
    format!("{when} sonra yenilenir")
}
/// A length that is only guessed, without the accuracy it does not have.
pub(super) fn about(secs: i64) -> String {
    let step = match secs {
        ..3600 => 300,
        3600..18_000 => 1800,
        _ => 3600,
    };
    let secs = ((secs + step / 2) / step * step).max(step);
    time::elapsed(secs.unsigned_abs())
}
/// How one quota row on a card is drawn.
#[derive(Debug, PartialEq)]
pub(super) struct Look {
    /// The reading no longer describes its window (Window::stale).
    pub stale: bool,
    /// Little left. Stays red when aged: usage only grows within a window.
    pub low: bool,
    /// Still in its window but measured over a day ago.
    pub faded: bool,
    /// The row's own age, when it is older than its card (carried over from
    /// an earlier reading). The header already gives the card's age.
    pub suffix: Option<String>,
}
impl Look {
    /// Colour of the number and of the gauge. The gauge has the colour of its
    /// assistant until little is left.
    pub fn tones(&self, provider: Provider, c: Ink) -> (Color, Color) {
        let status = match self {
            Look { stale: true, .. } => c.muted,
            Look { low: true, .. } => c.red,
            Look { faded: true, .. } => c.muted,
            _ => c.fg,
        };
        let bar = if self.low { c.red } else { c.chart(provider) };
        let bar = if self.faded {
            bar.scale_alpha(FADED)
        } else {
            bar
        };
        (status, bar)
    }
}
/// Window::stale decides validity and also drives merging, the composer
/// gauges, SSH and the CLI, so it stays as it is. Age is display-only.
pub(super) fn row_look(w: &Window, at: i64, now: i64) -> Look {
    let stale = w.stale(at, now);
    let measured = w.measured.unwrap_or(at);
    let aged = if stale { None } else { age(measured, now) };
    Look {
        stale,
        low: !stale && w.remaining.is_some_and(|n| n <= LOW),
        faded: aged.is_some(),
        suffix: aged.filter(|_| measured != at),
    }
}
/// How much would be left now if the window were used evenly, in percent.
pub(super) fn even(w: &Window, now: i64) -> Option<f64> {
    let whole = w.minutes as i64 * 60;
    let left = w.reset? - now;
    (whole > 0 && (0..=whole).contains(&left)).then_some(left as f64 / whole as f64 * 100.)
}
/// The place of the line on a gauge that has one: [`even`] for a reading that
/// is as good as new.
pub(super) fn pace(w: &Window, at: i64, now: i64) -> Option<f64> {
    let look = row_look(w, at, now);
    let drawn = w.remaining.is_some() && !look.stale && !look.faded;
    even(w, now).filter(|_| drawn)
}
/// What comes of a quota when it goes on as it did since its window began.
#[derive(Debug, PartialEq)]
pub(super) enum Outlook {
    /// It starts anew before nothing is left.
    Enough,
    /// Nothing is left in so many seconds.
    Ends(i64),
}
/// None in the first twentieth of the window, when it is too early to tell,
/// and when nothing is left already.
pub(super) fn outlook(w: &Window, at: i64, now: i64) -> Option<Outlook> {
    let whole = w.minutes as i64 * 60;
    let (left, reset) = (w.remaining?, w.reset?);
    let measured = w.measured.unwrap_or(at);
    let spent = measured - (reset - whole);
    if whole <= 0 || spent < whole / 20 {
        return None;
    }
    // Without any use it lasts for ever.
    let lasts = left * spent as f64 / (100. - left);
    if lasts >= (reset - measured) as f64 {
        return (reset > now).then_some(Outlook::Enough);
    }
    let secs = measured + lasts as i64 - now;
    (secs > 0).then_some(Outlook::Ends(secs))
}
fn gauge(left: f64, pace: Option<f64>, tone: Color, c: Ink) -> El<'static> {
    let bar = progress_bar(0.0..=100., left.clamp(0., 100.) as f32)
        .length(Fill)
        .girth(GAUGE)
        .style(move |_| progress_bar::Style {
            background: tone.scale_alpha(0.18).into(),
            bar: tone.into(),
            border: iced::Border::default().rounded(GAUGE / 2.),
        });
    let bar = container(bar).center_y(PACE);
    let Some(pace) = pace else {
        return bar.into();
    };
    let part = (pace * 10.).round() as u16;
    let mark = container(space().width(2).height(PACE))
        .style(move |_| surface(c.fg, Color::TRANSPARENT, 1.));
    let place = row![
        space().width(FillPortion(part.max(1))),
        mark,
        space().width(FillPortion((1000 - part.min(1000)).max(1)))
    ];
    let hint = format!("Kotanı eşit kullansaydın şimdi %{} kalırdı.", pace.round());
    tip(stack![bar, place], hint, tooltip::Position::Top)
}
fn quota(w: &Window, data: &Card, now: i64, c: Ink) -> El<'static> {
    let look = row_look(w, data.at, now);
    let (tone, bar) = look.tones(data.provider, c);
    let status = w.status(data.at, now);
    // The sign and the colour say it.
    let status = status.trim_end_matches(" · Düşük").to_owned();
    let name = w.period.replace(" · ", ", ");
    let head = row![
        container(text(name).size(13).color(c.fg)).width(Fill),
        look.low.then(|| glyph("warn", c.red, 14.)),
        text(status)
            .size(13)
            .font(weight(Weight::Medium))
            .color(tone)
    ]
    .spacing(6)
    .align_y(Center);
    let left = w.remaining.filter(|_| !look.stale);
    let pace = pace(w, data.at, now);
    let info = match w.reset {
        _ if look.stale => "Süresi doldu, sonraki yanıtla yenilenir".into(),
        Some(at) => renewal(at, now),
        None => "Yenilenme zamanı bildirilmedi".into(),
    };
    let info = match &look.suffix {
        Some(age) => format!("{info}, {age}"),
        None => info,
    };
    let fresh = !look.stale && !look.faded;
    let after = outlook(w, data.at, now).filter(|_| fresh).map(|then| {
        let Outlook::Ends(secs) = then else {
            return small("Bu hızla yenilenene kadar yeter", c.muted);
        };
        let words = format!("Bu hızla yaklaşık {} sonra biter", about(secs));
        small(words, if secs <= SOON { c.gold } else { c.muted })
    });
    column![
        head,
        left.map(|n| gauge(n, pace, bar, c)),
        small(info, c.muted),
        after
    ]
    .spacing(4)
    .into()
}
impl App {
    /// Whose quota it is, where an assistant has several accounts.
    fn card_account(&self, card: &Card) -> Option<String> {
        if !card.who.is_empty() {
            return Some(card.who.clone());
        }
        let known = self.accounts_of(self.current());
        known.name(card.owner()).map(str::to_owned)
    }
    /// Cards worth showing. A program that is not here has no quota to tell.
    pub(super) fn quota_cards(&self) -> Vec<&Card> {
        let t = self.current();
        let gone = |card: &Card| {
            let conn = match card.provider {
                Provider::Codex => Connection::Codex,
                Provider::Claude => Connection::Claude,
                Provider::Acp(profile) => Connection::LocalAcp(profile),
            };
            t.ssh.is_none() && self.diagnostics.state(conn, &t.chat.cwd) == State::Missing
        };
        let cards = self.usage.report.cards.iter();
        cards
            .filter(|card| !card.windows.is_empty() || !gone(card))
            .collect()
    }
    /// What an assistant has told. Its cards are one for each group of its models.
    pub(super) fn account<'a>(
        &'a self,
        cards: &[&'a Card],
        shape: Shape,
        now: i64,
        c: Ink,
    ) -> El<'a> {
        let first = cards[0];
        let plan = (!first.plan.is_empty()).then(|| badge(first.plan.clone(), c.muted));
        let title = row![name(first.provider), plan].spacing(8).align_y(Center);
        let whose = self.card_account(first).map(|who| small(who, c.fg));
        let words = column![title.wrap(), whose, small(header(first, now), c.muted)].spacing(3);
        let who = row![mark(first.provider, 18., c), words].spacing(10);
        let groups = cards.iter().map(|card| group(card, shape.across, now, c));
        let told = Column::with_children(groups).spacing(18).width(Fill);
        lanes(who.into(), told.into(), shape)
    }
    /// An account without any quota to show: why, and what brings the first reading.
    pub(super) fn no_quota<'a>(&'a self, data: &'a Card, shape: Shape, now: i64, c: Ink) -> El<'a> {
        let here = self.current().ssh.is_none();
        let conn = match data.provider {
            Provider::Codex => Some(Connection::Codex),
            Provider::Claude => Some(Connection::Claude),
            Provider::Acp(Profile::Antigravity) => Some(Connection::LocalAcp(Profile::Antigravity)),
            Provider::Acp(_) => None,
        };
        let asks = here && self.asked.asks(data.owner());
        let words = if asks {
            "Soruluyor…".to_owned()
        } else {
            unknown(data, conn.is_some(), now)
        };
        let open = conn.filter(|_| here && !asks);
        let open = open.map(|conn| press("Bağlantıyı aç", Face::Outline, Some(Msg::Program(conn))));
        let whose = self.card_account(data).map(|who| small(who, c.fg));
        let who = column![name(data.provider), whose].spacing(3);
        let who = row![mark(data.provider, 18., c), who].spacing(10);
        let told = row![container(small(words, c.muted)).width(Fill), open].spacing(12);
        lanes(
            who.align_y(Center).into(),
            told.align_y(Center).into(),
            shape,
        )
    }
}
/// The assistant and what it told, beside or below each other.
fn lanes<'a>(who: El<'a>, told: El<'a>, shape: Shape) -> El<'a> {
    if shape.beside {
        let who = container(who).width(WHO);
        return row![who, told].spacing(LANE).align_y(Center).into();
    }
    column![who, told].spacing(12).into()
}
/// The quotas of one group of models. The last line of gauges is as wide as the others,
/// however many stand in it.
fn group<'a>(data: &Card, across: usize, now: i64, c: Ink) -> El<'a> {
    let mut windows: Vec<_> = data.windows.iter().collect();
    // What counts for every model comes first, and the longest before the shorter ones.
    windows.sort_by_key(|w| (!w.scope.is_empty(), std::cmp::Reverse(w.minutes)));
    let lines = windows.chunks(across).map(|line| {
        let gauges = line.iter().map(|w| {
            container(quota(w, data, now, c))
                .width(FillPortion(1))
                .into()
        });
        Row::with_children(gauges).spacing(APART).into()
    });
    let title = (!data.group.is_empty()).then(|| small(data.group.clone(), c.muted));
    let note = (!data.note.is_empty()).then(|| small(data.note.clone(), c.muted));
    let gauges = Column::with_children(lines).spacing(14);
    column![title, gauges, note].spacing(8).into()
}
fn name(provider: Provider) -> El<'static> {
    text(provider_name(provider))
        .size(15)
        .font(weight(Weight::Semibold))
        .into()
}
/// Why an account has no quota to show.
pub(super) fn unknown(data: &Card, tells: bool, now: i64) -> String {
    if !tells {
        return "Bu program kotasını bildirmez.".into();
    }
    if !data.note.is_empty() {
        return data.note.clone();
    }
    if data.at > 0 {
        return format!("Kota bildirmedi, {} soruldu.", time::ago(now - data.at));
    }
    "Henüz ölçülmedi. Kota kendiliğinden sorulur, mesaj gönderilmez.".into()
}
