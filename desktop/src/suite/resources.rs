//! On-demand host snapshots. PID samples never control the lifetime of a worker.
use super::{Act, App, Dialog, El, Ink, Look, Msg, Task, blocking, extra, glyph, press, small};
use crate::{app::Tab, kit, preferences::Set, view::cut};
use huddlemux_core::{sysinfo, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, container, row, space},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const PREVIEW: usize = 6;

/// Keep a small presentation model instead of the entire SSH JSON response.
/// A snapshot is ranked only once, even when chat tokens keep arriving.
struct Process {
    name: String,
    kib: u64,
    cpu: String,
}
struct Report {
    load: String,
    ram: Option<u64>,
    disk: Option<u64>,
    total: u64,
    rows: Vec<Process>,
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
                    name: format!("{label} · {pid}"),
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

fn memory(kib: u64) -> String {
    if kib > 0 && kib < 1024 {
        format!("{kib} KiB")
    } else {
        format!("{} MiB", kib / 1024)
    }
}

fn metric<'a>(label: &'static str, value: String, ink: iced::Color, c: Ink) -> El<'a> {
    container(
        column![
            small(label, c.muted),
            crate::lang::text(value).size(15).color(ink)
        ]
        .spacing(3),
    )
    .padding([7, 10])
    .width(Fill)
    .style(move |_| crate::theme::surface(c.sunken, c.edge.scale_alpha(0.48), 8.))
    .into()
}
fn percent(value: &str) -> String {
    if crate::lang::english() {
        value.to_owned()
    } else if let Some(n) = value.strip_suffix('%') {
        format!("%{}", n.replace('.', ","))
    } else {
        value.to_owned()
    }
}
fn process_row<'a>(p: &Process, total: u64, wide: bool, c: Ink) -> El<'a> {
    let share = 100. * p.kib as f64 / total.max(1) as f64;
    let bar = wide.then(|| container(crate::details::gauge(share, c.mint, c.edge)).width(100));
    row![
        crate::fit::own(&p.name).size(13.).color(c.fg).width(Fill),
        bar,
        container(small(memory(p.kib), c.fg)).align_right(94),
        container(small(percent(&p.cpu), c.muted)).align_right(62)
    ]
    .spacing(9)
    .align_y(Center)
    .into()
}

// Reserved preference values beyond the set of supported fixed intervals.
const ECONOMY: u8 = 251;
const BALANCED: u8 = 252;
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
    revision: u64,
    hosts: BTreeMap<String, Option<Result<Report, String>>>,
    expanded: BTreeSet<String>,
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
fn msg(action: Action) -> Msg {
    Act::Resources(action).into()
}

fn session(t: &Tab, c: Ink) -> El<'_> {
    let status = if t.waiting() {
        "Onay bekliyor".to_owned()
    } else if t.busy {
        "Çalışıyor".to_owned()
    } else if let Some(at) = t.worker_idle_since {
        let n = at.elapsed().as_secs() / 60;
        format!("Boşta · {n} dk")
    } else {
        "Bekliyor".to_owned()
    };
    row![
        crate::fit::own(format!("{} · {}", t.chat.connection.label(), t.label()))
            .size(13.)
            .width(Fill)
            .color(c.fg),
        small(
            status,
            if t.waiting() {
                c.gold
            } else if t.busy {
                c.success
            } else {
                c.muted
            }
        )
    ]
    .align_y(Center)
    .into()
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
                    Ok(n) => crate::toast::Toast::new(format!("Kapatılan uzak oturum sayısı: {n}")),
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
    pub(super) fn resources_card(&self, c: Ink) -> El<'_> {
        let state = &self.extra.suite.resources;
        let mut body = iced::widget::Column::new();
        let wide = self.width >= 620.;
        for (key, response) in &state.hosts {
            let local = key.is_empty();
            let name = if local {
                "Yerel bilgisayar".to_owned()
            } else if let Some(link) = self.ssh.links.get(key) {
                format!("SSH · {}", link.profile.name)
            } else {
                continue;
            };
            let report = response.as_ref().and_then(|r| r.as_ref().ok());
            let total = report
                .filter(|r| !r.rows.is_empty())
                .map(|r| kit::badge(format!("RSS · {}", memory(r.total)), c.mint));
            let title = row![
                glyph(if local { "computer" } else { "server" }, c.muted, 16.),
                crate::fit::fit(name)
                    .size(14.)
                    .font(crate::theme::weight(iced::font::Weight::Semibold))
                    .color(c.fg)
                    .width(Fill),
                total
            ]
            .spacing(8)
            .align_y(Center);
            let mut host = column![title].spacing(10);
            match response {
                None => host = host.push(small("Bekleniyor…", c.muted)),
                Some(Err(e)) => host = host.push(small(e, c.red)),
                Some(Ok(report)) => {
                    let load = &report.load;
                    let ram = report.ram;
                    let disk = report.disk;
                    let metrics = row![
                        (!load.is_empty()).then(|| metric(
                            if load.ends_with('%') { "CPU" } else { "Yük" },
                            percent(load),
                            c.fg,
                            c
                        )),
                        ram.map(|n| metric(
                            "RAM",
                            if crate::lang::english() {
                                format!("{n}%")
                            } else {
                                format!("%{n}")
                            },
                            if n >= 85 { c.gold } else { c.fg },
                            c
                        )),
                        disk.map(|n| metric(
                            "Boş disk",
                            format!("{n} GiB"),
                            if n < 10 { c.red } else { c.fg },
                            c
                        )),
                    ]
                    .spacing(6);
                    if !load.is_empty() || ram.is_some() || disk.is_some() {
                        host = host.push(metrics);
                    }
                    let n = report.rows.len();
                    if n == 0 {
                        host = host.push(small("Süreç ölçümü alınamadı.", c.muted));
                    } else {
                        let expanded = state.expanded.contains(key);
                        let limit = if expanded { n } else { PREVIEW };
                        let heading = row![
                            small("Süreç · PID", c.muted),
                            space().width(Fill),
                            container(small("Bellek", c.muted)).align_right(94),
                            container(small("CPU", c.muted)).align_right(62)
                        ]
                        .spacing(9)
                        .align_y(Center);
                        host = host.push(heading).push(crate::view::line(c)).extend(
                            report
                                .rows
                                .iter()
                                .take(limit)
                                .map(|p| process_row(p, report.total, wide, c)),
                        );
                        if n > PREVIEW {
                            host = host.push(kit::press_small(
                                if expanded {
                                    "Daha az göster"
                                } else {
                                    "Tüm süreçler"
                                },
                                Look::Outline,
                                Some(msg(Action::Toggle(key.clone()))),
                            ));
                        }
                    }
                }
            }
            let mut sessions = self
                .tabs
                .iter()
                .filter(|t| {
                    t.ssh
                        .as_ref()
                        .map_or(local && t.worker.is_some(), |s| s.space == *key)
                })
                .peekable();
            if sessions.peek().is_some() {
                host = host
                    .push(crate::view::line(c))
                    .push(kit::heading("Sohbetler", c))
                    .extend(sessions.map(|t| session(t, c)));
            }
            if local {
                let can_release = self.tabs.iter().any(|t| t.releasable(Duration::ZERO));
                host = host.push(press(
                    "Boştaki asistanları kapat",
                    Look::Outline,
                    can_release.then_some(Msg::ReleaseIdle),
                ));
            } else if self
                .ssh
                .links
                .get(key)
                .is_some_and(|l| l.write && l.knows("release-idle-v1") && !l.pipe.closed())
            {
                host = host.push(press(
                    "Bu bağlantıdaki boşta kalanları kapat",
                    Look::Outline,
                    Some(msg(Action::Release(key.clone()))),
                ));
            }
            body = body.push(
                container(host)
                    .padding(14)
                    .width(Fill)
                    .style(move |_| crate::theme::surface(c.panel, c.edge, 12.)),
            );
        }
        body = body.push(small(
            "Yalnızca Huddlemux ve alt süreçleri. CPU tek çekirdeğe göre ölçülür.",
            c.muted,
        ));
        let settings = column![
            kit::heading("Yerel kaynak profili", c),
            profiles(self.prefs.idle_minutes, c),
            small(profile_hint(self.prefs.idle_minutes), c.muted)
        ]
        .spacing(8);
        body = body.push(
            container(settings)
                .padding(14)
                .width(Fill)
                .style(move |_| crate::theme::surface(c.panel, c.edge, 12.)),
        );
        let ready = state.hosts.values().all(Option::is_some);
        self.dialog(
            Dialog {
                title: super::DialogKind::Resources.title().into(),
                sign: glyph("server", c.fg, 18.),
                body,
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, ready.then_some(msg(Action::Open))),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 720.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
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
        assert_eq!(report.rows[0].name, "AGY · 45");
        assert_eq!(report.rows[0].cpu, "—");
        assert_eq!(memory(report.rows[2].kib), "512 KiB");
    }
    #[test]
    fn host_expansion_is_independent_and_process_rows_fit_small_windows() {
        let mut app = App::new().0;
        let size = iced::Size::new(550., 750.);
        let _ = app.update(Msg::Size(size));
        let _ = app.slash("/resources");
        let rev = app.extra.suite.resources.revision;
        let rows = (1..=9)
            .map(|id| json!({"pid":id,"label":"Codex","rss":id*1024,"cpu":"0.1"}))
            .collect::<Vec<_>>();
        let _ = app.resources_act(Action::Loaded(
            rev,
            String::new(),
            Ok(json!({"processes":rows})),
        ));
        let mut w = crate::testing::Window::of(size);
        let name = w.spot(&app, "Codex · 9").unwrap();
        let ram = w.spot(&app, "9 MiB").unwrap();
        assert!(name.x + name.width <= ram.x && ram.x + ram.width < size.width);
        assert!(w.spot(&app, "Codex · 1").is_none());
        let _ = app.resources_act(Action::Toggle("other".into()));
        assert!(w.spot(&app, "Codex · 1").is_none());
        w.settle_on(&mut app, "Tüm süreçler");
        assert!(w.spot(&app, "Codex · 1").is_some());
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
                app.resources_card(app.ink())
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
