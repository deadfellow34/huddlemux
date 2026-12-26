//! HUDDLEMUX_CASE=busy-line: a long live answer from the Codex test peer
//! (scripts/test_peer.py, case busy-line), scrolled up, then the same turn
//! with the busy line hidden, quiet, without summaries, waiting for approval and
//! finished. Records the composer and viewport geometry per shot in
//! busy-line.json for scripts/turn_smoke.py. Never compiled into the shipped
//! app.
use super::shot;
use crate::{
    app::{App, Msg},
    busy_line::{BLOCK_SPACING, LINE_H, Line, Tone},
};
use huddlemux_core::stream::Answer;
use iced::{
    Task,
    widget::{operation, scrollable, text_editor},
};
use serde_json::json;
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// How far the case scrolls up from the end of the long answer.
const SCROLL_UP: f32 = 900.;
/// Every shot shows the same elapsed time, so before/after shots compare.
const PINNED: Duration = Duration::from_secs(72);
/// Pinned send time (10:38:48 at UTC+03): the turn ends at 10:40.
const SENT: &str = "2026-12-20T07:38:48Z";
/// Silence shown in the quiet shot.
const SILENT: Duration = Duration::from_secs(31);
/// Visual ticks (90 ms) to wait after hiding the line before measuring.
const SETTLE: usize = 4;
/// Give up waiting for the viewport to follow the hidden line after this.
const SETTLE_MAX: usize = 40;

#[derive(Default)]
pub struct Record {
    ticks: usize,
    busy: Option<(iced::Rectangle, f32)>,
    rows: Vec<serde_json::Value>,
}

fn ready(app: &App) -> bool {
    let t = app.current();
    t.busy
        && t.state.stats.tokens.output >= 2400
        && t.docs
            .last()
            .is_some_and(|d| d.raw.contains("SON-PARAGRAF"))
        && t.docs
            .last()
            .and_then(|d| d.attempt.as_ref())
            .is_some_and(|a| a.steps.iter().any(|s| s.seconds.is_none()))
}

/// Pin the elapsed time and the last event, so the clock text is the same in
/// every run; `silent` back-dates the last event for the quiet warning.
fn pin(app: &mut App, silent: Duration) {
    if let Some(a) = app.tab().attempt() {
        a.start = Instant::now().checked_sub(PINNED).unwrap();
        a.last_event = Instant::now().checked_sub(silent);
    }
}

/// Pin the send time and the finished turn's length and end clock, so the
/// footer in the idle shot reads the same in every run.
fn pin_end(app: &mut App) {
    let sent = huddlemux_core::time::parse(SENT).unwrap();
    let t = app.tab();
    let user = t.docs.iter_mut().rev().find(|d| d.user).unwrap();
    user.at = Some(sent);
    let a = t
        .docs
        .iter_mut()
        .rev()
        .find_map(|d| d.attempt.as_mut())
        .unwrap();
    a.end = Some(a.start + PINNED);
    a.started = Some(sent);
    a.ended = Some(sent + PINNED.as_secs() as i64);
}

/// Layout floats differ in the last bits between frames.
fn same(a: iced::Rectangle, b: iced::Rectangle) -> bool {
    [a.x - b.x, a.y - b.y, a.width - b.width, a.height - b.height]
        .iter()
        .all(|d| d.abs() < 0.01)
}

fn line(app: &App) -> Option<Line> {
    app.busy_line()
}

fn note(app: &mut App, name: &str) {
    let t = app.current();
    let b = t.composer_bounds;
    let line = line(app).map(|l| {
        json!({
            "tone": format!("{:?}", l.tone),
            "label": l.label,
            "detail": l.detail,
            "meta": l.meta,
            "quiet": l.quiet,
        })
    });
    let row = json!({
        "name": name,
        "window": [app.width, app.height],
        "composer": [b.x, b.y, b.width, b.height],
        "viewport": t.viewport,
        "follow": t.follow,
        "busy": t.busy,
        "line": line,
    });
    println!("busy-line: {row}");
    app.visual.busy.rows.push(row);
}

/// What each shot must show; checked right before the screenshot.
fn check(app: &App, name: &str) {
    let l = line(app);
    match name {
        "busy-line-scrolled" => {
            let l = l.unwrap();
            assert!(!app.current().follow);
            assert_eq!(
                (l.tone, l.label.as_str()),
                (Tone::Live, "Testler çalışıyor…")
            );
            assert_eq!(l.detail, "cargo test --locked");
            assert!(l.meta.starts_with("1dk 12sn · ↓ 2,4K token"), "{l:?}");
            assert_eq!(l.quiet, None);
        }
        "busy-line-hidden" => assert_eq!(l, None),
        "busy-line-idle" => {
            assert_eq!(l, None);
            let t = app.current();
            let d = t.docs.iter().rev().find(|d| d.attempt.is_some()).unwrap();
            assert_eq!(
                crate::clock::footer(d).as_deref(),
                Some("1dk 12sn sürdü · 10:40")
            );
        }
        "busy-line-quiet" => {
            let quiet = l.unwrap().quiet.unwrap();
            assert!(quiet.ends_with(" sn'dir yeni olay yok"), "{quiet}");
            assert!(
                ["31 ", "32 "].iter().any(|s| quiet.starts_with(s)),
                "{quiet}"
            );
        }
        "busy-line-low" => {
            let l = l.unwrap();
            assert_eq!(l.label, "Çalışıyor…");
            assert!(l.detail.is_empty());
            assert!(l.meta.starts_with("1dk 12sn · ↓ 2,4K token"), "{l:?}");
        }
        "busy-line-approval" => {
            let l = l.unwrap();
            assert_eq!(
                (l.tone, l.label.as_str()),
                (Tone::Approval, "İzin bekleniyor…")
            );
            assert_eq!(l.quiet, None);
        }
        _ => {}
    }
}

/// Pins the clocks again: a slow machine can need seconds for the frame
/// between the stage that pinned them and this one.
fn snap(app: &mut App, name: &'static str) -> Task<Msg> {
    if app.current().busy {
        let quiet = name == "busy-line-quiet";
        pin(app, if quiet { SILENT } else { Duration::ZERO })
    }
    check(app, name);
    shot(app, name)
}

/// The line slot goes back to the list: the viewport grows by exactly the
/// slot and the composer box does not move.
fn settled(app: &mut App) -> bool {
    app.visual.busy.ticks += 1;
    let (bounds, viewport) = app.visual.busy.busy.unwrap();
    let t = app.current();
    let grown = t.viewport - viewport;
    let slot = LINE_H + BLOCK_SPACING;
    let ticks = app.visual.busy.ticks;
    if ticks < SETTLE || (grown - slot).abs() > 0.5 {
        assert!(ticks < SETTLE_MAX, "viewport grew {grown}, want {slot}");
        return false;
    }
    assert!(same(t.composer_bounds, bounds), "{:?}", t.composer_bounds);
    true
}

fn send(app: &mut App) -> Task<Msg> {
    app.tab().draft = text_editor::Content::with_text(
        "Testleri çalıştırıp uzun bir yanıt yazar mısın? Sonra izin iste.",
    );
    app.update(Msg::Send)
}

fn go() {
    let home = std::path::PathBuf::from(huddlemux_core::model::home().unwrap());
    std::fs::write(home.join("busy-line-go"), "go").unwrap();
}

pub fn run(app: &mut App, dir: &Path) -> Task<Msg> {
    let stage = app.visual.stage;
    let next = match stage {
        0 => send(app),
        1 if ready(app) => operation::scroll_to(
            "messages",
            scrollable::AbsoluteOffset {
                x: 0.,
                y: SCROLL_UP,
            },
        ),
        2 if !app.current().follow => {
            pin(app, Duration::ZERO);
            note(app, "busy-line-scrolled");
            let t = app.current();
            app.visual.busy.busy = Some((t.composer_bounds, t.viewport));
            Task::none()
        }
        3 => return snap(app, "busy-line-scrolled"),
        4 => {
            assert!(app.current().chat.last_diff.is_none());
            app.visual.busy.ticks = 0;
            app.tab().busy = false;
            Task::none()
        }
        5 if settled(app) => {
            note(app, "busy-line-hidden");
            Task::none()
        }
        6 => return snap(app, "busy-line-hidden"),
        7 => {
            app.tab().busy = true;
            pin(app, SILENT);
            Task::none()
        }
        8 => return snap(app, "busy-line-quiet"),
        9 => {
            pin(app, Duration::ZERO);
            app.update(Msg::Pick("thinking".into(), "low".into()))
        }
        10 => return snap(app, "busy-line-low"),
        11 => {
            go();
            app.update(Msg::Pick("thinking".into(), "medium".into()))
        }
        12 if app.current().waiting() => {
            pin(app, Duration::ZERO);
            Task::none()
        }
        13 => return snap(app, "busy-line-approval"),
        14 => {
            let r = app.current().pending[0].clone();
            app.respond(r.id, r.turn, r.key, Answer::Allow)
        }
        15 if !app.current().busy => {
            pin_end(app);
            app.update(Msg::Latest)
        }
        16 => {
            let (bounds, _) = app.visual.busy.busy.unwrap();
            assert!(same(app.current().composer_bounds, bounds));
            note(app, "busy-line-idle");
            return snap(app, "busy-line-idle");
        }
        17 => return finish(app, dir),
        _ => return Task::none(),
    };
    app.visual.stage += 1;
    next
}

fn finish(app: &mut App, dir: &Path) -> Task<Msg> {
    let rows = serde_json::Value::Array(std::mem::take(&mut app.visual.busy.rows));
    std::fs::write(
        dir.join("busy-line.json"),
        serde_json::to_string_pretty(&rows).unwrap(),
    )
    .unwrap();
    app.update(Msg::Quit)
}
