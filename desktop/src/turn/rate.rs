//! A turn's token counters. Use changes in reported usage, never the context
//! size or an estimate from text. No timers, prompt data or persistent history.
use huddlemux_core::{agents::Agent, model::Tokens};
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(10);
const STALE: Duration = Duration::from_secs(45);
const LEARN: Duration = Duration::from_secs(60);
const FAST: u64 = 120_000;
const FLOOR: u64 = 30_000;

#[derive(Clone, Copy)]
struct Sample {
    at: Instant,
    tokens: Tokens,
}

#[derive(Clone, Copy)]
struct Delta {
    at: Instant,
    parts: [u64; 3],
}

#[derive(Default)]
struct Meter {
    recent: VecDeque<Delta>,
    start: Option<Sample>,
    last: Option<Sample>,
    /// A running average, excluding the bursts it is compared with.
    ordinary: u64,
    duration: Duration,
    high: bool,
    warning: Option<u64>,
    told: bool,
}

fn per_minute(tokens: u64, elapsed: Duration) -> u64 {
    (tokens as f64 * 60. / elapsed.as_secs_f64()).round() as u64
}

impl Meter {
    fn update(&mut self, now: Instant, tokens: Tokens) {
        let sample = Sample { at: now, tokens };
        // Start from a real reading. On resume this can be an entire thread.
        let (Some(start), Some(last)) = (self.start, self.last) else {
            self.start = Some(sample);
            self.last = Some(sample);
            return;
        };
        if now < last.at || tokens == last.tokens {
            return;
        }
        let old = last.tokens;
        if now - last.at > STALE
            || tokens.read < old.read
            || tokens.input - tokens.read < old.input - old.read
            || tokens.output < old.output
        {
            *self = Self::default();
            return self.update(now, tokens);
        }
        let parts = [
            tokens.input - tokens.read - (old.input - old.read),
            tokens.read - old.read,
            tokens.output - old.output,
        ];
        while self.recent.front().is_some_and(|d| now - d.at >= LEARN) {
            self.recent.pop_front();
        }
        // Bound storage even if the provider emits a reading per token.
        if let Some(last) = self.recent.back_mut()
            && now - last.at < Duration::from_millis(250)
        {
            for (total, delta) in last.parts.iter_mut().zip(parts) {
                *total += delta;
            }
        } else {
            self.recent.push_back(Delta { at: now, parts });
        }
        self.last = Some(sample);
        let elapsed = now - start.at;
        if elapsed < INTERVAL {
            return;
        }
        self.start = Some(sample);
        let used = tokens.total - tokens.read;
        let delta = used - (start.tokens.total - start.tokens.read);
        let rate = per_minute(delta, elapsed);
        let unusual = self.duration >= LEARN
            && rate >= FLOOR
            && rate >= per_minute(self.ordinary, self.duration).saturating_mul(4);
        let high = rate >= FAST || unusual;
        if !high {
            self.duration += elapsed;
            self.ordinary = self.ordinary.saturating_add(delta);
            self.told = false;
        }
        // One large call or a delayed batch is not sustained use.
        self.warning = (high && self.high).then_some(rate);
        self.high = high;
    }

    fn buckets(&self, now: Instant) -> [Option<Delta>; 12] {
        let mut bins: [Option<Delta>; 12] = [None; 12];
        for d in &self.recent {
            let age = now.saturating_duration_since(d.at).as_secs();
            if age >= 60 {
                continue;
            }
            let bin = bins[11 - age as usize / 5].get_or_insert(Delta {
                at: d.at,
                parts: [0; 3],
            });
            bin.at = d.at;
            for (total, count) in bin.parts.iter_mut().zip(d.parts) {
                *total += count;
            }
        }
        bins
    }

    fn warning(&self, now: Instant) -> Option<u64> {
        self.warning.filter(|_| {
            self.last
                .is_some_and(|s| now.saturating_duration_since(s.at) <= STALE)
        })
    }
}

/// The last minute in twelve parts, and nothing in those of which nothing is known.
fn drawn(
    bins: [Option<Delta>; 12],
    now: Instant,
    c: crate::theme::Ink,
) -> crate::view::El<'static> {
    use crate::{lang::text, theme::surface};
    use iced::{
        Alignment::{Center, End},
        Color,
        Length::Fill,
        widget::{Row, column, container, row, space, tooltip},
    };
    let stamp = |d: &Delta| {
        let at = huddlemux_core::time::now() - now.saturating_duration_since(d.at).as_secs() as i64;
        format!(
            "{}:{:02}",
            huddlemux_core::time::clock(at),
            at.rem_euclid(60)
        )
    };
    let latest = bins.iter().flatten().next_back();
    let head = row![
        text("Son 60 sn").size(11).color(c.muted),
        space().width(Fill),
        text(latest.map(stamp).unwrap_or_default())
            .size(11)
            .color(c.muted)
    ];
    let mut chart = column![head].spacing(1);
    for (i, (name, color)) in [("Girdi", c.fg), ("Önbellek", c.gold), ("Çıktı", c.success)]
        .into_iter()
        .enumerate()
    {
        let values = bins.iter().flatten().map(|d| d.parts[i]);
        let peak = values.clone().max().unwrap_or(0).max(1);
        let sum = crate::busy_line::tokens(values.sum());
        let mut bars = Row::new().spacing(2).width(Fill).height(12).align_y(End);
        for bin in bins {
            let Some(d) = bin else {
                bars = bars.push(space().width(Fill));
                continue;
            };
            let height = 1. + 11. * (d.parts[i] as f32 / peak as f32);
            let bar = container(space())
                .height(height)
                .width(Fill)
                .style(move |_| surface(color, Color::TRANSPARENT, 1.));
            let hint = format!("{} · {}", stamp(&d), d.parts[i]);
            bars = bars.push(crate::kit::tip(bar, hint, tooltip::Position::Top));
        }
        chart = chart.push(
            row![
                text(name).size(11).width(60).color(color),
                bars,
                text(sum).size(11).width(53).color(color)
            ]
            .align_y(Center)
            .spacing(5),
        );
    }
    chart.into()
}

/// None is the main agent. A child number is meaningful only within its turn.
#[derive(Default)]
pub(crate) struct Rates(HashMap<Option<u64>, Meter>);

impl Rates {
    pub(super) fn record(&mut self, number: Option<u64>, now: Instant, tokens: Tokens) {
        if tokens.total == 0
            || tokens.read > tokens.input
            || tokens.input.checked_add(tokens.output) != Some(tokens.total)
        {
            self.0.remove(&number);
            return;
        }
        self.0.entry(number).or_default().update(now, tokens);
    }

    pub(crate) fn agents(&mut self, now: Instant, rows: &[Agent]) {
        self.0.retain(|key, _| {
            key.is_none_or(|n| rows.iter().any(|r| r.number == n && r.status.live()))
        });
        for row in rows.iter().filter(|a| a.status.live()) {
            // A total alone may be mostly cache reads.
            if let Some(parts) = row.breakdown.filter(|t| Some(t.total) == row.tokens) {
                self.record(Some(row.number), now, parts);
            } else {
                self.0.remove(&Some(row.number));
            }
        }
    }

    /// That of the main agent. Its room is there also while there is nothing to draw.
    pub(crate) fn standing_chart(&self, c: crate::theme::Ink) -> crate::view::El<'static> {
        let now = Instant::now();
        let bins = self.0.get(&None).map(|meter| meter.buckets(now));
        drawn(bins.unwrap_or_default(), now, c)
    }
    pub(crate) fn chart(
        &self,
        number: Option<u64>,
        c: crate::theme::Ink,
    ) -> Option<crate::view::El<'static>> {
        let now = Instant::now();
        let bins = self.0.get(&number)?.buckets(now);
        bins.iter().flatten().next()?;
        Some(drawn(bins, now, c))
    }
    pub(crate) fn warning(&self, number: Option<u64>) -> Option<String> {
        let rate = self.0.get(&number)?.warning(Instant::now())?;
        Some(format!(
            "Yüksek tüketim · {} token/dk",
            crate::busy_line::tokens(rate)
        ))
    }

    pub(crate) fn take(&mut self, root_live: bool, agents: &[Agent]) -> Option<String> {
        let now = Instant::now();
        for (&number, meter) in &mut self.0 {
            if meter.told {
                continue;
            }
            let Some(rate) = meter.warning(now) else {
                continue;
            };
            let rate = crate::busy_line::tokens(rate);
            let words = match number {
                Some(n) if agents.iter().any(|a| a.number == n && a.status.live()) => {
                    format!(
                        "Alt ajan #{n} hızlı token tüketiyor · {rate} token/dk (önbellek okumaları hariç)"
                    )
                }
                None if root_live => {
                    format!(
                        "Ana ajan hızlı token tüketiyor · {rate} token/dk (önbellek okumaları hariç)"
                    )
                }
                _ => continue,
            };
            meter.told = true;
            return Some(words);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::App, testing::Window, toast::Toast};
    use huddlemux_core::{agents::Status, json};

    fn input(used: u64, cached: u64) -> Tokens {
        Tokens {
            input: used + cached,
            total: used + cached,
            read: cached,
            ..Default::default()
        }
    }

    #[test]
    fn charts_keep_read_output_and_input_distinct_with_gaps() {
        let mut meter = Meter::default();
        let start = Instant::now();
        meter.update(start, input(100, 0));
        meter.update(
            start + INTERVAL,
            Tokens {
                input: 50104,
                read: 50000,
                output: 7,
                total: 50111,
                ..Default::default()
            },
        );
        let bins = meter.buckets(start + INTERVAL * 2);
        assert_eq!(bins[9].unwrap().parts, [4, 50000, 7]);
        assert_eq!(bins.iter().flatten().count(), 1);
        assert_eq!(
            meter
                .buckets(start + LEARN + INTERVAL)
                .iter()
                .flatten()
                .count(),
            0
        );
    }

    #[test]
    fn repeated_counters_cache_reads_and_one_large_call_are_quiet() {
        let mut rates = Rates::default();
        let start = Instant::now();
        for (s, used, cache) in [
            (0, 900_000, 100_000),
            (10, 900_000, 250_000),
            (20, 900_000, 400_000),
            (30, 950_000, 400_000),
            (31, 950_000, 400_000),
            (44, 950_001, 400_000),
        ] {
            let now = start + Duration::from_secs(s);
            rates.record(None, now, input(used, cache));
            assert_eq!(rates.0[&None].warning(now), None);
        }
        rates.record(None, start, input(9_000_000, 0));
        assert_eq!(rates.0[&None].last.unwrap().tokens.total, 1_350_001);
        rates.record(
            None,
            start,
            Tokens {
                total: 300,
                ..Default::default()
            },
        );
        assert!(rates.0.is_empty());
    }

    #[test]
    fn alerts_compare_elapsed_time_and_expire_or_restart_after_a_gap_or_reset() {
        let mut rates = Rates::default();
        let start = Instant::now();
        for (s, used, expected) in [
            (0, 500, None),
            (15, 30_500, None),
            (18, 36_500, None),
            (35, 70_500, Some(120_000)),
            (100, 500_000, None),
            (110, 600_000, None),
            (120, 1, None),
            (130, 50_001, None),
            (140, 100_001, Some(300_000)),
        ] {
            let now = start + Duration::from_secs(s);
            rates.record(None, now, input(used, s * 5_000));
            assert_eq!(rates.0[&None].warning(now), expected, "{s}");
        }
        assert_eq!(
            rates.0[&None].warning(start + Duration::from_secs(190)),
            None
        );
    }

    #[test]
    fn a_sustained_fourfold_increase_has_a_floor_and_an_agent_specific_baseline() {
        let mut rates = Rates::default();
        let start = Instant::now();
        for i in 0..=6 {
            let now = start + Duration::from_secs(i * 10);
            rates.record(None, now, input(1 + i * 1_000, 0));
            rates.record(Some(1), now, input(1 + i * 4_000, 0));
        }
        for i in 1..=2 {
            let now = start + Duration::from_secs(60 + 10 * i);
            rates.record(None, now, input(6_001 + i * 4_200, 0));
            assert_eq!(rates.0[&None].warning(now), None);
        }
        for i in 1..=2 {
            let now = start + Duration::from_secs(80 + 10 * i);
            rates.record(None, now, input(14_401 + i * 10_000, 0));
            rates.record(Some(1), now, input(24_001 + (2 + i) * 10_000, 0));
        }
        let now = start + Duration::from_secs(100);
        assert_eq!(rates.0[&None].warning(now), Some(60_000));
        assert_eq!(rates.0[&Some(1)].warning(now), None);
    }

    #[test]
    fn what_all_steps_of_an_agent_have_processed_moves_no_meter() {
        let data = r#"{"number":1,"title":"Denetle","status":"Çalışıyor","ms":5000,"tokens":500}"#;
        let mut child = Agent::decode(&json::parse(data.as_bytes()).unwrap()).unwrap();
        let mut rates = Rates::default();
        let now = Instant::now();
        for i in 0..=2 {
            child.steps = Some(input(1 + i * 250_000, i * 90_000));
            let at = now - Duration::from_secs(20 - 10 * i);
            rates.agents(at, std::slice::from_ref(&child));
        }
        assert!(rates.0.is_empty());
    }

    #[test]
    fn a_live_agent_warns_in_its_row_and_once_in_a_toast_without_replacing_undo() {
        let mut app = App::new().0;
        app.focused = true;
        let t = app.tab();
        t.turn = 1;
        t.busy = true;
        t.begin_attempt("Dene".into(), None);
        let a = t.attempt().unwrap();
        let data = r#"{"number":1,"title":"Denetle","status":"Çalışıyor","ms":5000}"#;
        let mut child = Agent::decode(&json::parse(data.as_bytes()).unwrap()).unwrap();
        let now = Instant::now();
        for i in 0..=2 {
            let tokens = input(1 + i * 25_000, i * 90_000);
            child.tokens = Some(tokens.total);
            child.breakdown = Some(tokens);
            let at = now - Duration::from_secs(20 - 10 * i);
            a.rates.agents(at, std::slice::from_ref(&child));
        }
        a.agents.push(child);
        let a = app.current().open_attempt().unwrap();
        let words = Window::new().read(app.agent_rows(a, app.ink(), true));
        assert!(
            words.iter().any(|s| s == "Yüksek tüketim · 150K token/dk"),
            "{words:?}"
        );
        app.toast = Some(Toast::new("Geri al"));
        let _ = app.tell();
        assert_eq!(app.toast.take().unwrap().words(), "Geri al");
        let _ = app.tell();
        let words = app.toast.take().unwrap().words();
        assert!(
            words.contains("Alt ajan #1") && words.contains("150K token/dk"),
            "{words}"
        );
        let _ = app.tell();
        assert!(app.toast.is_none());
        let a = app.tab().attempt().unwrap();
        a.agents[0].status = Status::Complete;
        a.rates.agents(now, &a.agents);
        assert!(a.rates.warning(Some(1)).is_none());
    }
}
