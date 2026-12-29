//! On-demand host snapshots. PID samples never control the lifetime of a worker.
use super::{Act, App, El, Ink, Msg, Task, blocking, small};
use crate::{kit, preferences::Set, view::cut};
use huddlemux_core::{sysinfo, time};
use iced::{
    Alignment::Center,
    widget::{column, row},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

pub(super) const PREVIEW: usize = 6;

/// Keep a small presentation model instead of the entire SSH JSON response.
/// A snapshot is ranked only once, even when chat tokens keep arriving.
pub(super) struct Process {
    pub(super) name: String,
    pub(super) pid: u64,
    pub(super) kib: u64,
    pub(super) cpu: String,
}
pub(super) struct Report {
    pub(super) load: String,
    pub(super) ram: Option<u64>,
    pub(super) disk: Option<u64>,
    pub(super) total: u64,
    pub(super) rows: Vec<Process>,
}
impl Report {
    fn read(value: Value) -> Self {
        let mut rows: Vec<_> = value["processes"]
            .as_array()
            .into_iter()
            .flatten()
            .take(256)
            .map(|p| {
                let label = cut(p["label"].as_str().unwrap_or("—"), 48);
                let pid = p["pid"].as_u64().unwrap_or(0);
                let cpu = p["cpu"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 12)
                    .map_or_else(|| "—".into(), |s| format!("{s}%"));
                Process {
                    name: label,
                    pid,
                    kib: p["rss"].as_u64().unwrap_or_default().min(1 << 44),
                    cpu,
                }
            })
            .collect();
        rows.sort_by_key(|p| std::cmp::Reverse(p.kib));
        Self {
            load: cut(value["load"].as_str().unwrap_or(""), 24),
            ram: value["ram_pct"].as_u64().filter(|n| *n <= 100),
            disk: value["disk_free_gb"].as_u64(),
            total: value["total_rss_kib"]
                .as_u64()
                .unwrap_or_default()
                .max(rows.iter().map(|p| p.kib).sum()),
            rows,
        }
    }
}

pub(super) fn percent(value: &str) -> String {
    if crate::lang::english() {
        value.to_owned()
    } else if let Some(n) = value.strip_suffix('%') {
        format!("%{}", n.replace('.', ","))
    } else {
        value.to_owned()
    }
}

// Reserved preference values beyond the set of supported fixed intervals.
const ECONOMY: u8 = 251;
pub(super) const BALANCED: u8 = 252;
const PERFORMANCE: u8 = 253;
const AUTO: u8 = 254;

pub(crate) fn profiles<'a>(selected: u8, c: Ink) -> El<'a> {
    let custom = matches!(selected, 1 | 5 | 10);
    let interval = if custom { selected } else { 5 };
    let choose = |(id, label)| (label, selected == id, Set::IdleMinutes(id).into());
    column![
        row![
            small("Boştaki asistanları otomatik kapat", c.fg),
            kit::switch(
                selected != 0,
                Set::IdleMinutes(if selected == 0 { BALANCED } else { 0 }).into(),
                c
            )
        ]
        .spacing(10)
        .align_y(Center),
        (selected != 0).then(|| kit::pills(
            [
                (ECONOMY, "Tasarruf"),
                (BALANCED, "Dengeli"),
                (PERFORMANCE, "Performans"),
                (AUTO, "Otomatik"),
                (interval, "Özel süre"),
            ]
            .map(choose),
            c
        )),
        custom.then(|| kit::pills([(1, "1 dk"), (5, "5 dk"), (10, "10 dk")].map(choose), c))
    ]
    .spacing(8)
    .into()
}
pub(crate) fn profile_hint(mode: u8) -> String {
    match mode {
        0 => "Boştaki asistanlar otomatik kapanmaz.".into(),
        ECONOMY => "Boştaki asistan 30 saniye sonra kapanır.".into(),
        BALANCED => "Boştaki asistan 2 dakika, sık kullanılıyorsa 5 dakika sonra kapanır.".into(),
        PERFORMANCE => "Boştaki asistan 10 dakika, sık kullanılıyorsa 30 dakika sonra kapanır.".into(),
        AUTO => "RAM %85 ve üstünde 30 sn, %65 altında 5–15 dk, diğer durumlarda 2–5 dk. Sık kullanılan asistan daha uzun açık kalır.".into(),
        n => format!("Boştaki asistan {n} dakika sonra kapanır."),
    }
}

fn delay(mode: u8, frequent: bool, ram: Option<u8>) -> Duration {
    let seconds = match mode {
        ECONOMY => 30,
        PERFORMANCE => {
            if frequent {
                1800
            } else {
                600
            }
        }
        AUTO if ram.is_some_and(|r| r >= 85) => 30,
        AUTO if ram.is_some_and(|r| r < 65) => {
            if frequent {
                900
            } else {
                300
            }
        }
        AUTO | BALANCED => {
            if frequent {
                300
            } else {
                120
            }
        }
        n => u64::from(n) * 60,
    };
    Duration::from_secs(seconds)
}

/// How long a chat on another computer keeps its assistant, in seconds. That computer
/// measures its own memory, so the automatic choice is the balanced one there.
pub(crate) fn rest(mode: u8) -> u64 {
    const HALF_A_DAY: u64 = 12 * 60 * 60;
    match mode {
        0 => HALF_A_DAY,
        mode => delay(mode, false, None).as_secs(),
    }
}

#[derive(Default)]
pub struct State {
    pub(super) revision: u64,
    pub(super) hosts: BTreeMap<String, Option<Result<Report, String>>>,
    pub(super) expanded: BTreeSet<String>,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Loaded(u64, String, Result<Value, String>),
    Release(String),
    Released(Result<u64, String>),
    Pressure(Option<u8>),
    Toggle(String),
}
pub(super) fn msg(action: Action) -> Msg {
    Act::Resources(action).into()
}

impl App {
    pub(crate) fn idle_sweep(&mut self) -> Task<Msg> {
        let mode = self.prefs.idle_minutes;
        if mode == AUTO
            && self
                .tabs
                .iter()
                .any(|t| t.releasable(Duration::from_secs(30)))
        {
            return blocking(sysinfo::sample_ram_pct, |pct| msg(Action::Pressure(pct)));
        }
        if mode != AUTO && mode != 0 {
            self.release_by_profile(mode, None);
        }
        Task::none()
    }
    fn release_by_profile(&mut self, mode: u8, ram: Option<u8>) {
        let now = time::now();
        for t in &mut self.tabs {
            if t.worker.is_none() || t.busy {
                continue;
            }
            // Measure recent activity at the end of the last turn. The selected
            // idle delay must not shorten just because the clock keeps advancing.
            let idle = t
                .worker_idle_since
                .map_or(0, |at| at.elapsed().as_secs() as i64);
            let since = now.saturating_sub(idle).saturating_sub(15 * 60);
            let frequent = mode >= BALANCED
                && t.docs
                    .iter()
                    .rev()
                    .take(32)
                    .filter(|d| d.user && d.at.is_some_and(|at| at >= since))
                    .take(3)
                    .count()
                    >= 3;
            t.release_idle_worker(delay(mode, frequent, ram));
        }
    }
    pub(super) fn resources_act(&mut self, a: Action) -> Task<Msg> {
        match a {
            Action::Pressure(pct) => {
                if self.prefs.idle_minutes == AUTO {
                    self.release_by_profile(AUTO, pct);
                }
            }
            Action::Release(k) => {
                let Some(link) = self
                    .ssh
                    .links
                    .get(&k)
                    .filter(|l| l.write && l.knows("release-idle-v1") && !l.pipe.closed())
                else {
                    return Task::none();
                };
                let pipe = link.pipe.clone();
                let req = json!({"op":"release-idle-v1","project":link.root});
                return blocking(
                    move || {
                        pipe.suite_request(req).and_then(|(_, v)| {
                            v["released"]
                                .as_u64()
                                .ok_or_else(|| "Geçersiz yanıt.".into())
                        })
                    },
                    |res| msg(Action::Released(res)),
                );
            }
            Action::Released(res) => {
                let note = match res {
                    Ok(n) => crate::toast::Toast::new(format!("{n} boştaki asistan kapatıldı.")),
                    Err(e) => crate::toast::Toast::error(e),
                };
                return Task::batch([self.toast(note), self.resources_act(Action::Open)]);
            }
            Action::Toggle(key) => {
                let expanded = &mut self.extra.suite.resources.expanded;
                if !expanded.remove(&key) {
                    expanded.insert(key);
                }
            }
            Action::Loaded(rev, key, res) => {
                let state = &mut self.extra.suite.resources;
                if state.revision == rev {
                    state.hosts.insert(key, Some(res.map(Report::read)));
                }
            }
            Action::Open => {
                let dir = self
                    .tabs
                    .iter()
                    .find(|t| t.ssh.is_none() && t.id == self.current().id)
                    .or_else(|| self.tabs.iter().find(|t| t.ssh.is_none()))
                    .map_or_else(|| ".".into(), |t| t.chat.cwd.clone());
                let state = &mut self.extra.suite.resources;
                state.hosts.clear();
                state.revision = state.revision.wrapping_add(1);
                let rev = state.revision;
                state.hosts.insert(String::new(), None);
                let mut tasks = vec![blocking(
                    move || {
                        serde_json::from_str(&sysinfo::process_report(&dir))
                            .map_err(|e| e.to_string())
                    },
                    move |res| msg(Action::Loaded(rev, String::new(), res)),
                )];
                for (k, link) in &self.ssh.links {
                    if link.pipe.closed() || !link.knows("v20") {
                        continue;
                    }
                    let pipe = link.pipe.clone();
                    let req = json!({"op":"health","processes":true,"project":link.root});
                    let key = k.clone();
                    state.hosts.insert(key.clone(), None);
                    tasks.push(blocking(
                        move || pipe.suite_request(req).map(|(_, v)| v),
                        move |res| msg(Action::Loaded(rev, key.clone(), res)),
                    ));
                }
                state.expanded.retain(|k| state.hosts.contains_key(k));
                return Task::batch(tasks);
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn total_includes_rows_outside_the_preview() {
        let rows = vec![json!({"rss":1}); 256];
        let report = Report::read(json!({"processes":rows,"total_rss_kib":400}));
        assert_eq!(report.total, 400);
    }
    #[test]
    fn a_report_is_ranked_once_and_only_the_latest_snapshot_is_shown() {
        let mut app = App::new().0;
        let state = &mut app.extra.suite.resources;
        state.revision = 2;
        let snapshot = json!({"processes":[
            {"label":"Codex","pid":44,"rss":4096,"cpu":"0.4"},
            {"label":"AGY","pid":45,"rss":8192,"cpu":""},
            {"label":"Git","pid":46,"rss":512}
        ]});
        let _ = app.resources_act(Action::Loaded(2, String::new(), Ok(snapshot)));
        let _ = app.resources_act(Action::Loaded(1, String::new(), Err("stale".into())));
        let report = app.extra.suite.resources.hosts[""]
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(report.total, 12800);
        assert_eq!(report.rows[0].name, "AGY");
        assert_eq!(report.rows[0].cpu, "—");
        assert_eq!(report.rows[2].kib, 512);
    }
    #[test]
    fn host_expansion_is_independent_and_process_rows_fit_small_windows() {
        let mut app = App::new().0;
        let size = iced::Size::new(550., 750.);
        let _ = app.update(Msg::Size(size));
        let _ = app.slash("/resources");
        let rev = app.extra.suite.resources.revision;
        let rows = (1..=9)
            .map(|id| json!({"pid":id,"label":format!("Program {id}"),"rss":id*1024,"cpu":"0.1"}))
            .collect::<Vec<_>>();
        let _ = app.resources_act(Action::Loaded(
            rev,
            String::new(),
            Ok(json!({"processes":rows})),
        ));
        let mut w = crate::testing::Window::of(size);
        let name = w.spot(&app, "Program 9").unwrap();
        let ram = w.spot(&app, "9,0 MB").unwrap();
        assert!(name.x + name.width <= ram.x && ram.x + ram.width < size.width);
        assert!(w.spot(&app, "Program 1").is_none());
        let _ = app.resources_act(Action::Toggle("other".into()));
        assert!(w.spot(&app, "Program 1").is_none());
        w.settle_on(&mut app, "Tüm programlar (9)");
        assert!(w.spot(&app, "Program 1").is_some());
    }
    #[test]
    fn another_computer_hears_how_long_an_idle_assistant_stays() {
        let all = [0, 1, 5, ECONOMY, BALANCED, PERFORMANCE, AUTO].map(rest);
        assert_eq!(all, [43200, 60, 300, 30, 120, 600, 120]);
    }
    #[test]
    fn memory_pressure_and_recent_activity_change_only_profile_delays() {
        assert_eq!(delay(AUTO, true, Some(88)).as_secs(), 30);
        assert_eq!(delay(AUTO, true, Some(62)).as_secs(), 900);
        assert_eq!(delay(BALANCED, false, None).as_secs(), 120);
        assert_eq!(delay(PERFORMANCE, true, None).as_secs(), 1800);
        assert_eq!(delay(5, true, Some(99)).as_secs(), 300);
        assert!(profile_hint(5).contains("5 dakika"));
        assert!(profile_hint(AUTO).contains("30 sn"));
        assert!(!profile_hint(0).contains("dakika"));
    }
}

/// Isolates rebuilding the panel's widgets. Excludes renderer, layout, network and IO.
#[cfg(test)]
#[test]
#[ignore = "offline panel benchmark"]
fn rebuild_panels() {
    use huddlemux_core::archive::ledger::{Ledger, Turn};
    use std::{hint::black_box, time::Instant};
    let mut app = App::new().0;
    let mut ledger = Ledger::default();
    for n in 0..5000 {
        let mut turn = Turn::default();
        turn.stats.tokens.total = (n * 19) % 173;
        ledger.stats.tokens.total += turn.stats.tokens.total;
        ledger.turns.push(turn);
    }
    app.tab().book.told = Some(Box::new(ledger));
    let snapshot = json!({"load":"1.22","ram_pct":87,"disk_free_gb":128,"processes":(0..256).map(|i| json!({"label":"Codex","cpu":"1.3","pid":i+1,"rss":(i*37%173+1)*1024})).collect::<Vec<_>>()});
    let _ = app.resources_act(Action::Loaded(0, String::new(), Ok(snapshot)));
    for case in ["resources", "details", "folded"] {
        if case == "folded" {
            app.prefs.details_folded = ["chat", "tools", "hotspots", "spent", "context"]
                .map(String::from)
                .into();
        }
        let draw = || {
            if case == "resources" {
                app.suite_card(super::DialogKind::Resources, app.ink())
            } else {
                app.details_panel(app.ink())
            }
        };
        black_box(draw());
        let start = Instant::now();
        for _ in 0..100 {
            black_box(draw());
        }
        println!(
            "panel={case} builds=100 elapsed_us={}",
            start.elapsed().as_micros()
        );
    }
}
