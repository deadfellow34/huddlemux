//! One fixed line above the composer while a turn runs: stage, the running
//! step, elapsed time, output tokens, effort and a warning when the provider
//! has been silent. It reads the same Attempt state as progress_row, which
//! stays at the top of the answer and scrolls away in a long reply.
use crate::lang::text;
use crate::{
    app::{App, Tab},
    permit::Want,
    story::hint::about,
    theme::Ink,
    turn::{Attempt, Phase},
    view::{El, cut, glyph},
};
use huddlemux_core::model::Provider;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    widget::{container, row},
};

/// Height of the line slot. Fixed, so the composer never moves with it.
pub const LINE_H: f32 = 18.;
/// Spacing of the composer block the line is pushed into.
pub const BLOCK_SPACING: f32 = 6.;
/// Bottom padding of the message list while the line is shown.
const LIST_BOTTOM_BUSY: f32 = 18.;
/// While idle the list takes back the slot, so with the bottom-anchored
/// scrollable no message moves when the line appears or disappears.
const LIST_BOTTOM_IDLE: f32 = LIST_BOTTOM_BUSY + LINE_H + BLOCK_SPACING;
/// Seconds without a provider event before the line says so.
const QUIET_AFTER: u64 = 30;
const TEXT_SIZE: f32 = 13.;
const ICON_SIZE: f32 = 13.;
/// Average advance of a 13 px character, for the truncation budget.
const CHAR_PX: f32 = 6.8;
/// Horizontal room the icon, gaps and inset take, in characters.
const CHROME_CHARS: usize = 6;
/// Box padding (10) plus editor padding (6): the icon lines up with the draft text.
const INSET: f32 = 16.;
/// A running command or file shorter than this is dropped, not cut.
const DETAIL_MIN: usize = 12;
const SEP: &str = " · ";
/// Gap between the parts of the line, about one character wide.
const ROW_SPACING: f32 = 6.;
/// The gap before the step detail, in characters.
const GAP_CHARS: usize = 1;
/// "(" and ")" around the meta part plus the gap before it, in characters.
const META_WRAP: usize = 3;
/// "· " before the quiet warning plus the gap before it, in characters.
const QUIET_WRAP: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Live,
    Approval,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub tone: Tone,
    pub label: String,
    /// Provider status, retained on hover during a word rotation.
    pub original: Option<String>,
    pub detail: String,
    pub meta: String,
    pub quiet: Option<String>,
}

/// Everything the line depends on, already filtered by the preferences.
#[derive(Default)]
pub struct Facts<'a> {
    pub cancelled: bool,
    /// What the user has to do before it goes on.
    pub waiting: Option<Want>,
    pub starting: bool,
    /// Attempt::stage() when summaries are shown for this provider.
    pub stage: Option<&'a str>,
    /// What the running step is about when summaries and steps are on.
    pub detail: &'a str,
    pub seconds: u64,
    /// Seconds since the last provider event, None when not known.
    pub silent: Option<u64>,
    pub rate_warning: Option<String>,
    pub tokens: u64,
    pub effort: &'a str,
}

/// List bottom padding for the current turn state (see LIST_BOTTOM_IDLE).
pub fn list_bottom(live: bool) -> f32 {
    if live {
        LIST_BOTTOM_BUSY
    } else {
        LIST_BOTTOM_IDLE
    }
}

/// Character budget for a line in a chat column of `width` px.
pub fn budget(width: f32) -> usize {
    ((width - INSET) / CHAR_PX).max(0.) as usize
}

/// "2,4K", "12,3K", "1M", "18,8 Mr": rounded half up, Turkish decimal comma.
pub fn tokens(n: u64) -> String {
    let short = |tenths: u64, unit: &str| match tenths % 10 {
        0 => format!("{}{unit}", tenths / 10),
        d => format!("{},{d}{unit}", tenths / 10),
    };
    match n {
        0..=999 => n.to_string(),
        _ if n.saturating_add(50) / 100 < 10_000 => short(n.saturating_add(50) / 100, "K"),
        _ if n.saturating_add(50_000) / 100_000 < 10_000 => {
            short(n.saturating_add(50_000) / 100_000, "M")
        }
        _ => short(n.saturating_add(50_000_000) / 100_000_000, " Mr"),
    }
}

/// The words of the effort menu, lowercased. No level chosen shows nothing.
pub fn effort(effort: &str) -> Option<String> {
    let (level, ultra) = huddlemux_core::catalog::parts(effort);
    let level = level.filter(|level| *level != "none").map(|level| {
        let name = crate::composer::effort_name(level).to_lowercase();
        format!("{name} çaba")
    });
    match (level, ultra) {
        (Some(level), true) => Some(format!("{level}, ultracode")),
        (None, true) => Some("ultracode".into()),
        (level, false) => level,
    }
}

pub fn quiet(secs: u64) -> Option<String> {
    if secs < QUIET_AFTER {
        return None;
    }
    Some(match secs {
        0..=59 => format!("{secs} sn'dir yeni olay yok"),
        60..=3599 => format!("{} dakikadır yeni olay yok", secs / 60),
        _ => format!("{} saattir yeni olay yok", secs / 3600),
    })
}

fn label(f: &Facts) -> (Tone, String) {
    let (tone, word) = if f.cancelled {
        (Tone::Live, "Durduruluyor")
    } else if let Some(want) = f.waiting {
        (Tone::Approval, want.line())
    } else if f.starting {
        (Tone::Live, "Başlatılıyor")
    } else {
        (Tone::Live, f.stage.unwrap_or("Çalışıyor"))
    };
    (tone, format!("{}…", word.trim_end_matches('…')))
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// Cut the step detail first, then drop effort, then tokens. Elapsed time and
/// the quiet warning always stay; the container clips as a last resort.
fn fit(detail: &str, parts: &[String], fixed: usize, budget: usize) -> (String, String) {
    let width = |parts: &[String]| {
        fixed
            + parts.iter().map(|s| chars(s)).sum::<usize>()
            + parts.len().saturating_sub(1) * chars(SEP)
    };
    let room = budget.saturating_sub(width(parts) + GAP_CHARS);
    if !detail.is_empty() && chars(detail) <= room {
        return (detail.to_owned(), parts.join(SEP));
    }
    if !detail.is_empty() && room >= DETAIL_MIN {
        return (cut(detail, room), parts.join(SEP));
    }
    let keep = (1..=parts.len())
        .rev()
        .find(|&n| width(&parts[..n]) <= budget)
        .unwrap_or(1);
    (String::new(), parts[..keep].join(SEP))
}

pub fn compose(f: &Facts, budget: usize) -> Line {
    let (tone, label) = label(f);
    let detail = if f.cancelled || f.waiting.is_some() || f.starting {
        ""
    } else {
        f.detail
    };
    let parts: Vec<String> = [
        Some(huddlemux_core::time::elapsed(f.seconds)),
        (f.tokens > 0).then(|| format!("↓ {} token", tokens(f.tokens))),
        effort(f.effort),
    ]
    .into_iter()
    .flatten()
    .collect();
    let quiet = if f.waiting.is_some() {
        None
    } else {
        f.silent.and_then(quiet).or_else(|| f.rate_warning.clone())
    };
    let fixed = CHROME_CHARS
        + chars(&label)
        + META_WRAP
        + quiet.as_deref().map_or(0, |q| chars(q) + QUIET_WRAP);
    let (detail, meta) = fit(detail, &parts, fixed, budget);
    Line {
        tone,
        label,
        original: None,
        detail,
        meta,
        quiet,
    }
}

impl Line {
    fn rotate(
        &mut self,
        words: crate::lang::waiting::Style,
        seed: u64,
        seconds: u64,
        budget: usize,
    ) {
        if seconds < 2
            || self.quiet.is_some()
            || self.tone != Tone::Live
            || !self.detail.is_empty()
            || !matches!(
                self.label.trim_end_matches('…'),
                "Düşünüyor"
                    | "Yanıt bekleniyor"
                    | "Yanıt hazırlanıyor"
                    | "Thinking"
                    | "Waiting for the answer"
                    | "Preparing the answer"
            )
        {
            return;
        }
        let Some(label) = words.word(seed, (seconds - 2) / 4) else {
            return;
        };
        // Keep every part of the real status visible, even in a narrow split.
        if CHROME_CHARS + chars(&label) + META_WRAP + chars(&self.meta) <= budget {
            self.original = Some(std::mem::replace(&mut self.label, label));
        }
    }
}

impl Tab {
    /// The slot over the message box has a line.
    pub(crate) fn lined(&self) -> bool {
        self.live().is_some() || self.goes_on_after() || self.runs_apart()
    }
    /// The answer is there, and its sub-agents or a workflow still work.
    fn after_line(&self) -> Option<Line> {
        let label = self.after_words()?;
        Some(Line {
            tone: Tone::Live,
            label,
            original: None,
            detail: String::new(),
            meta: String::new(),
            quiet: None,
        })
    }
}
impl App {
    /// The busy line of the current tab: Some exactly while `Tab::lined` is true,
    /// which also decides the message list padding.
    pub(crate) fn busy_line(&self) -> Option<Line> {
        let t = self.current();
        let Some(a) = t.live() else {
            return t.after_line();
        };
        let p = &self.prefs;
        let summary = p.show_summary(a.connection);
        let quiet_answer = t
            .response
            .and_then(|i| t.docs.get(i))
            .is_none_or(|d| d.raw.is_empty());
        let effort = if t.options.effort.current.is_empty() {
            t.state.effort.as_str()
        } else {
            t.options.effort.current.as_str()
        };
        // The same words as in the row of the step. They stay in this window.
        let step = a.running().filter(|_| summary && p.steps);
        let about = step.map(|step| about(step, &self.chat_dir()));
        let facts = Facts {
            cancelled: t.cancelled,
            waiting: t.wants(),
            // Queued or Starting, or the local "Bağlanıyor" phase, until the
            // provider sends anything (SSH stays Queued until the first delta).
            starting: quiet_answer
                && a.steps.is_empty()
                && a.summary.is_empty()
                && a.plan.is_empty()
                && a.status != Phase::Approval
                && matches!(a.phase.as_str(), "" | "Bağlanıyor"),
            stage: summary.then(|| a.stage()),
            detail: about.as_deref().unwrap_or_default(),
            seconds: a.seconds(),
            silent: silence(t, a),
            rate_warning: a.rates.warning(None),
            tokens: a
                .output_base
                .map_or(0, |base| t.state.stats.tokens.output.saturating_sub(base)),
            effort,
        };
        let budget = budget(self.chat_width());
        let mut line = compose(&facts, budget);
        if p.motion && summary {
            use std::hash::BuildHasher;
            static RANDOM: std::sync::LazyLock<std::hash::RandomState> =
                std::sync::LazyLock::new(std::hash::RandomState::new);
            line.rotate(
                p.waiting_words,
                RANDOM.hash_one((a.start, a.id)),
                facts.seconds,
                budget,
            );
        }
        Some(line)
    }
}

/// Seconds since the last provider event; None when that cannot be known:
/// an older SSH host does not send its event counter, so the output of a
/// running command never reaches this window.
pub(crate) fn silence(t: &Tab, a: &Attempt) -> Option<u64> {
    let blind = t.ssh.as_ref().is_some_and(|s| !s.event_counter) && a.running().is_some();
    (!blind).then(|| a.last_event.unwrap_or(a.start).elapsed().as_secs())
}

/// `lit`: the window may move, see `App::gleams`.
pub fn view<'a>(l: Line, provider: Provider, lit: bool, c: Ink) -> El<'a> {
    let lit = lit && l.tone == Tone::Live;
    let sign = match l.tone {
        Tone::Live => crate::kit::mark(provider, ICON_SIZE, c),
        Tone::Approval => glyph("shield", c.gold, ICON_SIZE),
    };
    let word = |s: String, color| {
        text(s)
            .size(TEXT_SIZE)
            .color(color)
            .wrapping(text::Wrapping::None)
    };
    let label: El<'a> = match l.original {
        Some(original) => crate::kit::tip(
            crate::lang::own(l.label)
                .size(TEXT_SIZE)
                .color(c.fg)
                .wrapping(text::Wrapping::None),
            original,
            iced::widget::tooltip::Position::Top,
        ),
        None => word(
            l.label,
            if l.tone == Tone::Approval {
                c.gold
            } else {
                c.fg
            },
        )
        .into(),
    };
    let head = row![sign, label].spacing(ROW_SPACING).align_y(Center);
    let body = row![
        crate::motion::gleam(head, lit, c.bg),
        (!l.detail.is_empty()).then(|| word(l.detail, c.muted)),
        (!l.meta.is_empty()).then(|| word(format!("({})", l.meta), c.muted)),
        l.quiet.map(|q| word(format!("· {q}"), c.gold)),
    ]
    .spacing(ROW_SPACING)
    .align_y(Center);
    container(body)
        .padding(Padding::ZERO.left(INSET))
        .width(Fill)
        .center_y(LINE_H)
        .clip(true)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running<'a>() -> Facts<'a> {
        Facts {
            stage: Some("Testler çalışıyor"),
            detail: "cargo test --locked",
            seconds: 72,
            silent: Some(2),
            tokens: 2400,
            effort: "high",
            ..Default::default()
        }
    }

    #[test]
    fn waiting_words_do_not_hide_actions_warnings_or_counters() {
        use crate::lang::waiting::Style;
        let mut f = running();
        f.stage = Some("Düşünüyor");
        f.detail = "";
        let show = |f: &Facts, s, secs, limit| {
            let mut line = compose(f, 120);
            line.rotate(s, 24, secs, limit);
            line
        };
        let old = compose(&f, 120);
        let normal = show(&f, Style::Turkish, 2, 120);
        assert_eq!(normal.original.as_ref(), Some(&old.label));
        assert_eq!(normal.meta, old.meta);
        assert_eq!(normal, show(&f, Style::Turkish, 5, 120));
        assert_ne!(normal, show(&f, Style::Turkish, 6, 120));
        assert_eq!(old, show(&f, Style::Mixed, 1, 120));
        assert_eq!(old, show(&f, Style::Classic, 6, 120));
        assert_eq!(old, show(&f, Style::Mixed, 6, 12));
        f.silent = Some(QUIET_AFTER);
        assert_eq!(compose(&f, 120), show(&f, Style::Mixed, 44, 120));
        f.silent = None;
        for stage in ["Komut çalışıyor", "İzin bekleniyor", "Yanıt yazılıyor"] {
            f.stage = Some(stage);
            assert_eq!(compose(&f, 120), show(&f, Style::Mixed, 6, 120));
        }
    }

    #[test]
    fn tokens_use_turkish_decimal_comma() {
        for (n, s) in [
            (0, "0"),
            (999, "999"),
            (1000, "1K"),
            (2400, "2,4K"),
            (2449, "2,4K"),
            (2450, "2,5K"),
            (12_345, "12,3K"),
            (99_999, "100K"),
            (245_000, "245K"),
            (999_949, "999,9K"),
            (999_999, "1M"),
            (1_250_000, "1,3M"),
            (12_000_000, "12M"),
            // A provider total near u64::MAX must not overflow while rounding.
            (999_949_999, "999,9M"),
            (999_950_000, "1 Mr"),
            (18_810_000_000, "18,8 Mr"),
            (u64::MAX, "18446744073,7 Mr"),
        ] {
            assert_eq!(tokens(n), s, "{n}");
        }
    }

    #[test]
    fn effort_labels_follow_the_menu() {
        for (level, words) in [
            ("high", "yüksek çaba"),
            ("medium", "orta çaba"),
            ("low", "düşük çaba"),
            ("xhigh", "çok yüksek çaba"),
            ("persistent", "persistent çaba"),
            ("high+ultracode", "yüksek çaba, ultracode"),
            ("ultracode", "ultracode"),
        ] {
            assert_eq!(effort(level).as_deref(), Some(words));
        }
        for none in ["", "auto", "none"] {
            assert_eq!(effort(none), None);
        }
    }

    #[test]
    fn quiet_suffix_starts_at_thirty_seconds() {
        assert_eq!(quiet(29), None);
        assert_eq!(quiet(30).as_deref(), Some("30 sn'dir yeni olay yok"));
        assert_eq!(quiet(59).as_deref(), Some("59 sn'dir yeni olay yok"));
        assert_eq!(quiet(125).as_deref(), Some("2 dakikadır yeni olay yok"));
        assert_eq!(quiet(7200).as_deref(), Some("2 saattir yeni olay yok"));
    }

    #[test]
    fn running_turn_shows_stage_detail_and_meta() {
        let l = compose(&running(), 200);
        assert_eq!(l.tone, Tone::Live);
        assert_eq!(l.label, "Testler çalışıyor…");
        assert_eq!(l.detail, "cargo test --locked");
        assert_eq!(l.meta, "1dk 12sn · ↓ 2,4K token · yüksek çaba");
        assert_eq!(l.quiet, None);
    }

    #[test]
    fn compose_precedence() {
        let waiting = compose(
            &Facts {
                waiting: Some(Want::Permission),
                silent: Some(90),
                ..running()
            },
            200,
        );
        assert_eq!(
            (waiting.tone, waiting.label.as_str()),
            (Tone::Approval, "İzin bekleniyor…")
        );
        assert!(waiting.detail.is_empty() && waiting.quiet.is_none());
        let stopping = compose(
            &Facts {
                cancelled: true,
                waiting: Some(Want::Permission),
                ..running()
            },
            200,
        );
        assert_eq!(
            (stopping.tone, stopping.label.as_str()),
            (Tone::Live, "Durduruluyor…")
        );
        let starting = compose(
            &Facts {
                starting: true,
                ..running()
            },
            200,
        );
        assert_eq!(starting.label, "Başlatılıyor…");
        assert!(starting.detail.is_empty());
        let quiet = compose(
            &Facts {
                silent: Some(31),
                ..running()
            },
            200,
        );
        assert_eq!(quiet.quiet.as_deref(), Some("31 sn'dir yeni olay yok"));
        // An older SSH host cannot tell a running command from silence.
        let unknown = compose(
            &Facts {
                silent: None,
                ..running()
            },
            200,
        );
        assert_eq!(unknown.quiet, None);
    }

    #[test]
    fn summaries_off_keep_status_and_time() {
        let off = compose(
            &Facts {
                stage: None,
                detail: "",
                ..running()
            },
            200,
        );
        assert_eq!(off.label, "Çalışıyor…");
        assert_eq!(off.meta, "1dk 12sn · ↓ 2,4K token · yüksek çaba");
        let fresh = compose(
            &Facts {
                tokens: 0,
                effort: "",
                ..running()
            },
            200,
        );
        assert_eq!(fresh.meta, "1dk 12sn");
    }

    #[test]
    fn narrow_budget_cuts_detail_then_effort_then_tokens() {
        let f = Facts {
            detail: "src/progress.rs src/turn.rs src/stream.rs",
            silent: Some(45),
            ..running()
        };
        let wide = compose(&f, 200);
        assert_eq!(wide.detail, f.detail);
        let mut seen = vec![];
        for budget in (0..=110).rev() {
            let l = compose(&f, budget);
            assert!(l.meta.starts_with("1dk 12sn"));
            assert_eq!(l.quiet.as_deref(), Some("45 sn'dir yeni olay yok"));
            assert!(l.detail.is_empty() || chars(&l.detail) >= DETAIL_MIN);
            let used = CHROME_CHARS
                + chars(&l.label)
                + META_WRAP
                + chars(&l.meta)
                + chars(l.quiet.as_deref().unwrap_or(""))
                + QUIET_WRAP
                + if l.detail.is_empty() {
                    0
                } else {
                    chars(&l.detail) + GAP_CHARS
                };
            assert!(used <= budget || l.meta == "1dk 12sn", "{budget}: {l:?}");
            let stage = (
                !l.detail.is_empty(),
                l.meta.contains("çaba"),
                l.meta.contains("token"),
            );
            if seen.last() != Some(&stage) {
                seen.push(stage);
            }
        }
        assert_eq!(
            seen,
            [
                (true, true, true),
                (false, true, true),
                (false, false, true),
                (false, false, false)
            ]
        );
    }
}
