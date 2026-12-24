//! ORTAK_CASE=times: message clocks, day headings and turn footers. A fixed
//! two-day Codex log is written into HOME and read back through the real
//! Archive::page path, then three live turns are added: one finished with a
//! tool step, one stopped and one that ran a tool without answer text. Every
//! time is pinned, so the shots do not depend on when the case runs and
//! before/after shots compare pixel for pixel. Never compiled into the
//! shipped app.
use super::shot;
use crate::{
    app::{App, Doc, Msg, Prepared, Tab},
    clock,
};
use huddlemux_core::{archive::Archive, chat::Chat, connection::Connection, stream::Tool, time};
use iced::{
    Task,
    widget::{operation, scrollable},
};
use std::time::{Duration, Instant};

/// A Codex session log over two local (UTC+03) days: 20 Aralık 10:40-10:42
/// with two answers to one question, then 21 Aralık 09:05.
const LOG: &str = r#"{"timestamp":"2026-12-20T07:39:58.000Z","type":"session_meta","payload":{"id":"times","cwd":"/proje"}}
{"timestamp":"2026-12-20T07:40:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"Dünkü test sonuçlarını özetler misin?"}}
{"timestamp":"2026-12-20T07:41:12.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Önce arşivdeki son çalıştırmayı okudum. Gece yapılan iki çalıştırma var."}}
{"timestamp":"2026-12-20T07:42:30.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Özet: 214 test geçti, 2 test atlandı. Hata yok."}}
{"timestamp":"2026-12-21T06:05:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"Sabah raporunu hazırla."}}
{"timestamp":"2026-12-21T06:06:40.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Rapor hazır. Gece çalışan iki işin ikisi de başarılı."}}
"#;
/// Pinned live turn: sent 10:38:06, finished 10:40:00 (1dk 54sn).
const TURN_SECONDS: u64 = 114;
/// The tool step starts this long after the turn.
const STEP_OFFSET: u64 = 20;
/// Pinned stopped turn: 9 s.
const STOPPED_SECONDS: u64 = 9;
/// Pinned turn that ran a tool and wrote no answer text: 12 s.
const TOOLS_SECONDS: u64 = 12;
/// Past the top of the whole conversation (clamped by the scrollable).
const TOP_OFFSET: f32 = 100_000.;

fn history(app: &mut App) {
    let home = std::path::PathBuf::from(huddlemux_core::model::home().unwrap());
    let path = home.join("times.jsonl");
    std::fs::write(&path, LOG).unwrap();
    let chat = Chat::at(Connection::Codex, home, None).unwrap();
    let (messages, _) = Archive::page(&path, &chat, "", None).unwrap();
    let t = app.tab();
    t.title = "Test raporu".into();
    for m in messages {
        t.add_doc(Doc::from_prepared(Prepared::new(m)));
    }
}

fn tool() -> Tool {
    Tool {
        id: "cargo".into(),
        name: "cargo test --locked".into(),
        status: "completed".into(),
        kind: "Bash".into(),
        detail: "cargo test --locked".into(),
        duration: Some(41_000),
        ..Default::default()
    }
}

/// Pin the send, start and end clock of the last turn (the pre-fix build
/// shot the same content without times).
fn pin(t: &mut Tab, sent: &str, ended: &str) {
    let (sent, ended) = (time::parse(sent).unwrap(), time::parse(ended).unwrap());
    let n = t.docs.len();
    t.docs[n - 2].at = Some(sent);
    let a = t.docs[n - 1].attempt.as_mut().unwrap();
    a.started = Some(sent);
    a.ended = Some(ended);
}

/// What each shot must show; checked right before the screenshot.
fn check(app: &App, name: &str) {
    let t = app.current();
    let now = time::now();
    let clocks: Vec<_> = t.docs.iter().map(|d| d.at.map(time::clock)).collect();
    let days = clock::day_breaks(&t.docs, 0..t.docs.len(), |i| t.hidden(i), now);
    let footers: Vec<_> = t.docs.iter().map(clock::footer).collect();
    println!("times: {name} clocks={clocks:?} days={days:?} footers={footers:?}");
    let some = |s: &str| Some(s.to_owned());
    match name {
        "times" | "times-top" => {
            assert!(app.prefs.clock);
            assert_eq!(
                &clocks[..6],
                [
                    some("10:40"),
                    some("10:41"),
                    some("10:42"),
                    some("09:05"),
                    some("09:06"),
                    some("10:38")
                ]
            );
            assert_eq!(days[0], some("20 Aralık 2026"));
            assert_eq!(days[3], some("21 Aralık 2026"));
            assert!(days.iter().filter(|d| d.is_some()).count() == 2, "{days:?}");
            assert_eq!(footers[6], some("1dk 54sn sürdü · 10:40"));
        }
        "times-steps" => {
            let a = t.docs[6].attempt.as_ref().unwrap();
            assert_eq!(clock::step_start(a, &a.steps[0]), some("10:38"));
        }
        "times-stopped" => {
            let a = t.docs[8].attempt.as_ref().unwrap();
            assert_eq!(clock::turn_footer(a), some("9sn sürdü · 10:41"));
        }
        "times-tools" => {
            assert!(t.docs[10].raw.is_empty());
            assert!(t.docs[10].attempt.as_ref().unwrap().failure.is_none());
            assert_eq!(footers[10], some("12sn sürdü · 10:42"));
        }
        "times-off" => assert!(!app.prefs.clock),
        "times-settings" => assert!(app.prefs.clock),
        _ => {}
    }
}

fn snap(app: &mut App, name: &'static str) -> Task<Msg> {
    check(app, name);
    shot(app, name)
}

fn finished_turn(app: &mut App) {
    let t = app.tab();
    t.turn += 1;
    t.begin_attempt(
        "Raporu tabloya dök ve testleri yeniden çalıştır.".into(),
        None,
    );
    let d = t.docs.last_mut().unwrap();
    d.think("Rapor tablosu ve test çıktısı incelendi.", None);
    d.append(
        "| İş | Sonuç |\n|---|---|\n| Gece testleri | Geçti |\n| Yedekleme | Geçti |\n\nTestleri yeniden çalıştırdım, sonuç aynı.",
    );
    let a = t.attempt().unwrap();
    a.step(&tool());
    let start = Instant::now()
        .checked_sub(Duration::from_secs(TURN_SECONDS))
        .unwrap();
    a.start = start;
    for s in &mut a.steps {
        s.start = start + Duration::from_secs(STEP_OFFSET);
    }
    a.finish(false, true, false);
    t.response = None;
    pin(t, "2026-12-21T07:38:06Z", "2026-12-21T07:40:00Z");
}

fn stopped_turn(app: &mut App) {
    let t = app.tab();
    t.turn += 1;
    t.begin_attempt("Dağıtımı başlat.".into(), None);
    t.docs
        .last_mut()
        .unwrap()
        .append("Dağıtım betiği hazırlanıyor");
    let a = t.attempt().unwrap();
    a.start = Instant::now()
        .checked_sub(Duration::from_secs(STOPPED_SECONDS))
        .unwrap();
    a.finish(false, true, true);
    t.response = None;
    pin(t, "2026-12-21T07:41:30Z", "2026-12-21T07:41:39Z");
}

/// A turn that only ran a tool: finished, no answer text.
fn tools_turn(app: &mut App) {
    let t = app.tab();
    t.turn += 1;
    t.begin_attempt("Testleri bir kez daha çalıştır.".into(), None);
    let a = t.attempt().unwrap();
    a.step(&tool());
    a.start = Instant::now()
        .checked_sub(Duration::from_secs(TOOLS_SECONDS))
        .unwrap();
    a.finish(false, false, false);
    t.response = None;
    pin(t, "2026-12-21T07:42:00Z", "2026-12-21T07:42:12Z");
}

/// Scroll up just enough that the top of the last answer (its progress and
/// step rows) is in view; where the whole answer fits, stay at the bottom.
fn answer_top(app: &App) -> Task<Msg> {
    let t = app.current();
    let below = t.heights.after(t.docs.len() - 2);
    operation::scroll_to(
        "messages",
        scrollable::AbsoluteOffset {
            x: 0.,
            y: (below - t.viewport).max(0.),
        },
    )
}

/// The list is anchored at the bottom, so offsets count up from the end.
fn top() -> Task<Msg> {
    operation::scroll_to(
        "messages",
        scrollable::AbsoluteOffset {
            x: 0.,
            y: TOP_OFFSET,
        },
    )
}

pub fn run(app: &mut App) -> Task<Msg> {
    let msg = match app.visual.stage {
        0 => {
            history(app);
            finished_turn(app);
            Msg::Latest
        }
        1 => return snap(app, "times"),
        2 | 3 => {
            // One more tick after the scroll so the window of visible
            // messages follows the new offset before the shot.
            app.visual.stage += 1;
            return if app.visual.stage == 3 {
                top()
            } else {
                Task::none()
            };
        }
        4 => return snap(app, "times-top"),
        5 => {
            let _ = app.update(Msg::Pick("thinking".into(), "high".into()));
            let id = app.current().turn;
            let _ = app.update(Msg::Expand(id, true));
            Msg::Latest
        }
        6..=8 => {
            // Measure the expanded answer, scroll its step row into view
            // (small windows), then one more tick for the visible window.
            app.visual.stage += 1;
            return if app.visual.stage == 8 {
                answer_top(app)
            } else {
                Task::none()
            };
        }
        9 => return snap(app, "times-steps"),
        10 => {
            let _ = app.update(Msg::Pick("thinking".into(), "medium".into()));
            stopped_turn(app);
            Msg::Latest
        }
        11 => return snap(app, "times-stopped"),
        12 => {
            tools_turn(app);
            Msg::Latest
        }
        13 => return snap(app, "times-tools"),
        14 => {
            let _ = app.update(crate::preferences::Set::Clock(false).into());
            Msg::Latest
        }
        15 => return snap(app, "times-off"),
        16 => {
            let _ = app.update(crate::preferences::Set::Clock(true).into());
            Msg::Preferences(crate::app::SettingsTab::Look)
        }
        17 => return snap(app, "times-settings"),
        _ => Msg::Quit,
    };
    app.visual.stage += 1;
    app.update(msg)
}
