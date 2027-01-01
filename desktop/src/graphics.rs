//! Startup diagnostics: which renderer, adapter, scale and fonts really run.
//!
//! iced drops the wgpu error when it falls back to tiny-skia, and the adapter
//! is only visible in iced_wgpu's log records. A small `log` sink keeps those
//! records until the first frame (warnings after it), a zero-size probe in
//! `layer::background` reports the renderer variant, and the result is
//! written to `desktop.log` and shown in Ayarlar > Hakkında.
pub(crate) mod repair;

use crate::app::{App, Msg, blocking};
use iced::{Task, advanced::graphics::color::GAMMA_CORRECTION};
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

/// Adapters and warnings kept for desktop.log.
const MAX_ADAPTERS: usize = 6;
const MAX_PROBLEMS: usize = 8;
const MAX_PROBLEM_CHARS: usize = 300;
const LOG_FILE: &str = "desktop.log";
const MS_PER_SECOND: f64 = 1000.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Wgpu,
    TinySkia,
}
impl Backend {
    pub fn of(renderer: &iced::Renderer) -> Self {
        match renderer {
            // The card of a blank one is on its way back.
            iced::Renderer::Primary(_) | iced::Renderer::Blank(_) => Self::Wgpu,
            iced::Renderer::Secondary(_) => Self::TinySkia,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Backend(Backend),
    Scale(f32),
    /// A desktop.log write finished: the report's sequence number and result.
    Logged(u64, Result<(), String>),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Adapter {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
}
impl Adapter {
    fn line(&self) -> String {
        let driver = [self.driver.as_str(), self.driver_info.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let mut parts = vec![
            self.name.as_str(),
            self.backend.as_str(),
            self.device_type.as_str(),
        ];
        if !driver.is_empty() {
            parts.push(&driver);
        }
        parts
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// What iced_wgpu and wgpu logged while the compositor was created.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Captured {
    pub adapter: Option<Adapter>,
    /// The raw text when `Selected:` could not be parsed.
    pub adapter_raw: Option<String>,
    pub format: Option<String>,
    pub available: Vec<Adapter>,
    pub problems: Vec<String>,
}
impl Captured {
    const EMPTY: Self = Self {
        adapter: None,
        adapter_raw: None,
        format: None,
        available: Vec::new(),
        problems: Vec::new(),
    };
    pub fn record(&mut self, level: Level, target: &str, text: &str) {
        if let Some(rest) = text.strip_prefix("Selected: ") {
            let parsed = adapters(rest).into_iter().next();
            if parsed.is_none() {
                self.adapter_raw = Some(rest.chars().take(MAX_PROBLEM_CHARS).collect());
            }
            self.adapter = parsed;
        } else if let Some(rest) = text.strip_prefix("Selected format: ") {
            self.format = Some(rest.trim().to_owned());
        } else if let Some(rest) = text.strip_prefix("Available adapters: ") {
            self.available = adapters(rest).into_iter().take(MAX_ADAPTERS).collect();
        } else if level <= Level::Warn && self.problems.len() < MAX_PROBLEMS {
            let text: String = text.chars().take(MAX_PROBLEM_CHARS).collect();
            self.problems.push(format!("{level} {target}: {text}"));
        }
    }
    /// Whether the surface format converts to sRGB, i.e. blends in linear space.
    pub fn srgb_surface(&self) -> Option<bool> {
        self.format
            .as_deref()
            .map(|f| f.split_whitespace().next().unwrap_or(f).ends_with("Srgb"))
    }
}

fn unquote(value: &str) -> String {
    let v = value.trim().trim_end_matches(',').trim();
    v.strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .map_or_else(
            || v.to_owned(),
            |v| v.replace("\\\"", "\"").replace("\\\\", "\\"),
        )
}

/// Parse every `AdapterInfo { .. }` in wgpu's `{:#?}` output.
pub fn adapters(text: &str) -> Vec<Adapter> {
    text.split("AdapterInfo {")
        .skip(1)
        .map(|block| {
            let body = block.split_once('}').map_or(block, |(b, _)| b);
            body.lines()
                .filter_map(|line| line.trim().split_once(": "))
                .fold(Adapter::default(), |a, (key, value)| match key {
                    "name" => Adapter {
                        name: unquote(value),
                        ..a
                    },
                    "backend" => Adapter {
                        backend: unquote(value),
                        ..a
                    },
                    "device_type" => Adapter {
                        device_type: unquote(value),
                        ..a
                    },
                    "driver" => Adapter {
                        driver: unquote(value),
                        ..a
                    },
                    "driver_info" => Adapter {
                        driver_info: unquote(value),
                        ..a
                    },
                    _ => a,
                })
        })
        .filter(|a| !a.name.is_empty() || !a.backend.is_empty())
        .collect()
}

struct Sink(Mutex<Captured>);
static SINK: Sink = Sink(Mutex::new(Captured::EMPTY));
static STARTED: OnceLock<Instant> = OnceLock::new();
static INSTALLED: OnceLock<Result<(), String>> = OnceLock::new();

fn relevant(level: Level, target: &str) -> bool {
    let ours = ["wgpu", "iced", "naga"]
        .iter()
        .any(|p| target.starts_with(p));
    (level <= Level::Warn && ours) || (level <= Level::Info && target.starts_with("iced_wgpu"))
}
impl Log for Sink {
    fn enabled(&self, m: &Metadata<'_>) -> bool {
        relevant(m.level(), m.target())
    }
    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let text = record.args().to_string();
        if let Ok(mut c) = self.0.lock() {
            c.record(record.level(), record.target(), &text)
        }
    }
    fn flush(&self) {}
}

/// Capture iced_wgpu's Info records until the first frame, then warnings
/// only; each desktop.log write takes every record kept so far. Info also
/// makes iced_wgpu enumerate every adapter once; the first-frame time in
/// desktop.log shows what that costs.
pub fn install() {
    STARTED.get_or_init(Instant::now);
    INSTALLED.get_or_init(|| {
        log::set_logger(&SINK)
            .map(|()| log::set_max_level(LevelFilter::Info))
            .map_err(|e| e.to_string())
    });
}
fn captured() -> Captured {
    SINK.0.lock().map(|c| c.clone()).unwrap_or_default()
}

/// The size the user chose for the interface, as bits. Tests run beside each
/// other, so each has its own.
#[cfg(not(test))]
static ZOOM: AtomicU32 = AtomicU32::new(1f32.to_bits());
#[cfg(test)]
thread_local!(static ZOOM: AtomicU32 = const { AtomicU32::new(1f32.to_bits()) });
#[cfg(not(test))]
fn with_zoom<T>(act: impl FnOnce(&AtomicU32) -> T) -> T {
    act(&ZOOM)
}
#[cfg(test)]
fn with_zoom<T>(act: impl FnOnce(&AtomicU32) -> T) -> T {
    ZOOM.with(act)
}
pub fn zoom(factor: f32) {
    with_zoom(|z| z.store(factor.to_bits(), Ordering::Relaxed))
}
/// The scale the app multiplies the OS scale with: the size of the interface,
/// and HUDDLEMUX_SCALE in visual tests.
pub fn app_scale() -> f32 {
    let zoom = f32::from_bits(with_zoom(|z| z.load(Ordering::Relaxed)));
    #[cfg(feature = "visual-test")]
    if let Ok(scale) = std::env::var("HUDDLEMUX_SCALE").or_else(|_| std::env::var("ORTAK_SCALE")) {
        return scale.parse::<f32>().unwrap_or(1.0) * zoom;
    }
    zoom
}

/// The scale of the system, as bits, once it is known.
static OS_SCALE: AtomicU32 = AtomicU32::new(0);
/// Pixels of the screen for one of the layout. Drawing that has to meet the
/// grid needs it.
pub fn scale() -> f32 {
    match OS_SCALE.load(Ordering::Relaxed) {
        0 => app_scale(),
        bits => f32::from_bits(bits) * app_scale(),
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub backend: Option<Backend>,
    pub os_scale: Option<f32>,
    pub captured: Captured,
    pub first_frame_ms: Option<u128>,
    pub fonts: crate::fonts::Resolution,
    /// How long resolving the fonts took on the UI thread.
    pub fonts_time: Option<Duration>,
    /// Sequence number of the newest desktop.log report.
    pub log_seq: u64,
    /// log::set_logger failed (another logger was installed first).
    pub capture_problem: Option<String>,
    /// desktop.log could not be written.
    pub problem: Option<String>,
}

fn decimal(v: f32) -> String {
    format!("{v:.2}").replace('.', ",")
}

/// Renderer variables a user or support may have set.
const OVERRIDES: [&str; 4] = [
    "ICED_BACKEND",
    "WGPU_BACKEND",
    "WGPU_ADAPTER_NAME",
    "WGPU_POWER_PREF",
];
fn overrides() -> Vec<String> {
    OVERRIDES
        .iter()
        .filter_map(|k| Some(format!("{k}={}", std::env::var(k).ok()?)))
        .collect()
}

impl State {
    pub fn new() -> Self {
        Self {
            capture_problem: INSTALLED
                .get()
                .and_then(|r| r.clone().err())
                .map(|e| format!("adaptör kaydı açılamadı: {e}")),
            ..Default::default()
        }
    }
    fn blending(&self) -> &'static str {
        if GAMMA_CORRECTION && self.backend == Some(Backend::Wgpu) {
            "doğrusal"
        } else {
            "web"
        }
    }
    fn renderer(&self) -> Option<String> {
        let adapter = self.captured.adapter.as_ref();
        Some(match self.backend? {
            Backend::Wgpu => match adapter {
                Some(a) => format!("wgpu {} · {}", a.backend, a.name),
                None => "wgpu".into(),
            },
            Backend::TinySkia => match adapter {
                Some(a) => format!("tiny-skia (yazılım) · wgpu denendi: {}", a.name),
                None => "tiny-skia (yazılım)".into(),
            },
        })
    }
    fn scale(&self) -> String {
        let app = app_scale();
        match self.os_scale {
            Some(os) if app != 1.0 => {
                format!("{} (sistem {})", decimal(os * app), decimal(os))
            }
            Some(os) => decimal(os),
            None => "belirleniyor".into(),
        }
    }
    /// What Ayarlar > Hakkında lists.
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        let (text, code) = crate::fonts::named(&self.fonts);
        let drawn = self.renderer().unwrap_or_else(|| "belirleniyor".into());
        let mut facts = vec![
            ("Sürüm", env!("HUDDLEMUX_VERSION").to_owned()),
            ("Sistem", system),
            ("Çizim", drawn),
            ("Ölçek", self.scale()),
            ("Yazı", text),
        ];
        facts.extend(code.map(|name| ("Kod yazısı", name)));
        facts.push(("Renk karışımı", self.blending().into()));
        let notes = overrides().into_iter().chain(crate::fonts::notes());
        let notes = notes
            .chain(repair::note())
            .chain(self.capture_problem.clone());
        facts.extend(notes.chain(self.problem.clone()).map(|note| ("Not", note)));
        facts
    }
    /// All of it in one line for desktop.log. Static facts only; timings have
    /// their own lines.
    pub fn describe(&self) -> String {
        let mut parts = vec![format!("Huddlemux Desktop · {}", env!("HUDDLEMUX_VERSION"))];
        match self.renderer() {
            Some(r) => parts.push(r),
            None => parts.push("grafik: belirleniyor".into()),
        }
        parts.push(format!("ölçek {}", self.scale()));
        parts.push(crate::fonts::label(&self.fonts));
        parts.push(format!("{} renk karışımı", self.blending()));
        parts.extend(overrides());
        parts.extend(crate::fonts::notes());
        parts.extend(self.capture_problem.clone());
        parts.extend(self.problem.clone());
        parts.join(" · ")
    }
    fn surface(&self) -> String {
        format!(
            "yüzey biçimi: {} ({}; GAMMA_CORRECTION={GAMMA_CORRECTION})",
            self.captured.format.as_deref().unwrap_or("bilinmiyor"),
            match self.captured.srgb_surface() {
                Some(true) => "sRGB: doğrusal karışım",
                Some(false) => "sRGB değil: gamma uzayında karışım",
                None => "wgpu yüzeyi yok",
            }
        )
    }
    /// Version, renderer, surface, scale and timings: the top of desktop.log.
    fn header(&self) -> Vec<String> {
        let first = self.first_frame_ms.map_or("?".into(), |v| v.to_string());
        let fonts = self.fonts_time.map_or("?".into(), |d| {
            format!("{:.1}", d.as_secs_f64() * MS_PER_SECOND)
        });
        vec![
            format!(
                "Huddlemux Desktop {} · {} · {}",
                env!("HUDDLEMUX_VERSION"),
                std::env::consts::OS,
                huddlemux_core::time::now()
            ),
            format!("özet: {}", self.describe()),
            format!(
                "grafik: {}",
                self.renderer().unwrap_or_else(|| "bilinmiyor".into())
            ),
            self.surface(),
            match self.os_scale {
                Some(os) => format!(
                    "ölçek: sistem {os:.2} × uygulama {:.2} = {:.2}",
                    app_scale(),
                    os * app_scale()
                ),
                None => format!("ölçek: sistem ? × uygulama {:.2}", app_scale()),
            },
            format!("ilk kare: {first} ms"),
            format!("yazı çözümü: {fonts} ms"),
        ]
    }
    /// The full report written to desktop.log.
    pub fn report(&self) -> String {
        let c = &self.captured;
        let adapter = c.adapter.iter().map(|a| format!("adaptör: {}", a.line()));
        let raw = c.adapter_raw.iter().map(|a| format!("adaptör (ham): {a}"));
        let available: Vec<String> = c.available.iter().map(Adapter::line).collect();
        let lines: Vec<String> = self
            .header()
            .into_iter()
            .chain(adapter)
            .chain(raw)
            .chain(section("yazı çözümü (cosmic-text):", &self.fonts.lines, ""))
            .chain(section("kullanılabilir adaptörler:", &available, "- "))
            .chain(section("uyarılar:", &c.problems, "- "))
            .collect();
        lines.join("\n") + "\n"
    }
    /// The first frame: the renderer is known, Info capture ends and the
    /// fonts are resolved (timed, since it runs on the UI thread).
    fn first_frame(&mut self, backend: Backend) {
        self.backend = Some(backend);
        self.first_frame_ms = STARTED.get().map(|t| t.elapsed().as_millis());
        log::set_max_level(LevelFilter::Warn);
        let start = Instant::now();
        self.fonts = crate::fonts::resolution();
        self.fonts_time = Some(start.elapsed());
    }
    /// The next desktop.log report, with every record captured so far.
    fn next_report(&mut self, latest: Captured) -> (u64, String) {
        self.captured = latest;
        self.log_seq += 1;
        (self.log_seq, self.report())
    }
    /// Keep the outcome of the newest write only; an older one can finish later.
    fn logged(&mut self, seq: u64, result: Result<(), String>) {
        if seq == self.log_seq {
            self.problem = result.err().map(|e| format!("günlük yazılamadı: {e}"));
        }
    }
}

/// A titled list for desktop.log; "yok" when it is empty.
fn section(title: &str, items: &[String], bullet: &str) -> Vec<String> {
    if items.is_empty() {
        return vec![format!("{title} yok")];
    }
    std::iter::once(title.to_owned())
        .chain(items.iter().map(|i| format!("  {bullet}{i}")))
        .collect()
}

/// %LOCALAPPDATA%\Huddlemux\Logs on Windows, next to setup.log; the Huddlemux home elsewhere.
pub fn log_path(
    windows: bool,
    local_app_data: Option<PathBuf>,
    home: Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    match local_app_data.filter(|p| windows && !p.as_os_str().is_empty()) {
        Some(base) => Ok(base.join("Huddlemux").join("Logs").join(LOG_FILE)),
        None => home.map(|h| h.join(LOG_FILE)),
    }
}
/// Where this process writes desktop.log.
pub fn log_file() -> Result<PathBuf, String> {
    log_path(
        cfg!(windows),
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        huddlemux_core::system::own(),
    )
}
/// Replace `path` with `text`; the folder and file are private on Unix.
fn write_to(path: &std::path::Path, text: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent() {
        huddlemux_core::system::private(dir).map_err(fail)?;
    }
    huddlemux_core::system::atomic(path, text.as_bytes()).map_err(fail)
}
/// The newest desktop.log report a write started for.
static LAST_WRITE: Mutex<u64> = Mutex::new(0);
/// Writes run on the blocking pool and may finish in any order: under
/// `last`, a report older than one already written is skipped.
fn write_newest(last: &Mutex<u64>, seq: u64, path: &Path, text: &str) -> Result<(), String> {
    let mut newest = last.lock().unwrap_or_else(PoisonError::into_inner);
    if seq <= *newest {
        return Ok(());
    }
    *newest = seq;
    write_to(path, text)
}
fn write_log(seq: u64, text: String) -> Result<(), String> {
    write_newest(&LAST_WRITE, seq, &log_file()?, &text)
}

impl App {
    pub fn graphics_event(&mut self, event: Event) -> Task<Msg> {
        if let Event::Scale(f) = event {
            OS_SCALE.store(f.to_bits(), Ordering::Relaxed)
        }
        let g = &mut self.graphics;
        match event {
            Event::Backend(b) if g.backend.is_none() => g.first_frame(b),
            Event::Backend(_) => return Task::none(),
            Event::Scale(f) if g.os_scale == Some(f) => return Task::none(),
            Event::Scale(f) => g.os_scale = Some(f),
            Event::Logged(seq, r) => {
                g.logged(seq, r);
                return Task::none();
            }
        }
        if g.backend.is_none() {
            return Task::none();
        }
        let (seq, report) = g.next_report(captured());
        blocking(
            move || write_log(seq, report),
            move |r| Msg::Graphics(Event::Logged(seq, r)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SELECTED: &str = r#"Selected: AdapterInfo {
    name: "NVIDIA GeForce RTX 3060",
    vendor: 4318,
    device: 9476,
    device_type: DiscreteGpu,
    driver: "NVIDIA",
    driver_info: "566.36",
    backend: Dx12,
}"#;

    #[test]
    fn parses_selected_adapter_debug() {
        let mut c = Captured::default();
        c.record(Level::Info, "iced_wgpu::window::compositor", SELECTED);
        let a = c.adapter.unwrap();
        assert_eq!(a.name, "NVIDIA GeForce RTX 3060");
        assert_eq!(a.backend, "Dx12");
        assert_eq!(a.device_type, "DiscreteGpu");
        assert_eq!(a.driver_info, "566.36");
        assert_eq!(
            a.line(),
            "NVIDIA GeForce RTX 3060 · Dx12 · DiscreteGpu · NVIDIA 566.36"
        );
        let mut raw = Captured::default();
        raw.record(Level::Info, "iced_wgpu", "Selected: something else");
        assert!(raw.adapter.is_none());
        assert_eq!(raw.adapter_raw.as_deref(), Some("something else"));
    }

    #[test]
    fn keeps_available_adapters_and_warnings() {
        let text = format!(
            "Available adapters: [\n    {},\n    AdapterInfo {{\n        name: \"Microsoft Basic Render Driver\",\n        device_type: Cpu,\n        backend: Dx12,\n    }},\n]",
            SELECTED.trim_start_matches("Selected: ")
        );
        let mut c = Captured::default();
        c.record(Level::Info, "iced_wgpu::window::compositor", &text);
        assert_eq!(c.available.len(), 2);
        assert_eq!(c.available[1].device_type, "Cpu");
        for i in 0..20 {
            c.record(Level::Warn, "wgpu_hal::dx12", &format!("uyarı {i}"));
        }
        assert_eq!(c.problems.len(), MAX_PROBLEMS);
        assert_eq!(c.problems[0], "WARN wgpu_hal::dx12: uyarı 0");
        c.record(Level::Info, "iced_wgpu", "Available formats: []");
        assert_eq!(c.problems.len(), MAX_PROBLEMS);
    }

    #[test]
    fn surface_format_marks_srgb() {
        let mut c = Captured::default();
        assert_eq!(c.srgb_surface(), None);
        c.record(
            Level::Info,
            "iced_wgpu",
            "Selected format: Bgra8UnormSrgb with alpha mode: Opaque",
        );
        assert_eq!(c.srgb_surface(), Some(true));
        c.record(
            Level::Info,
            "iced_wgpu",
            "Selected format: Bgra8Unorm with alpha mode: PostMultiplied",
        );
        assert_eq!(c.srgb_surface(), Some(false));
    }

    #[test]
    fn only_relevant_records_pass() {
        assert!(relevant(Level::Info, "iced_wgpu::window::compositor"));
        assert!(relevant(Level::Warn, "wgpu_core::instance"));
        assert!(relevant(Level::Error, "naga::front"));
        assert!(!relevant(Level::Info, "wgpu_core::instance"));
        assert!(!relevant(Level::Warn, "winit::platform"));
        assert!(!relevant(Level::Debug, "iced_wgpu"));
    }

    #[test]
    fn describe_rows() {
        let mut s = State::default();
        assert!(s.describe().contains("grafik: belirleniyor"));
        assert!(s.describe().contains("ölçek belirleniyor"));
        s.backend = Some(Backend::Wgpu);
        s.os_scale = Some(1.25);
        s.captured.record(Level::Info, "iced_wgpu", SELECTED);
        let row = s.describe();
        assert!(
            row.starts_with(&format!(
                "Huddlemux Desktop · {} · wgpu Dx12 · NVIDIA GeForce RTX 3060 · ölçek 1,25 · yazı ",
                env!("HUDDLEMUX_VERSION")
            )),
            "{row}"
        );
        let blend = if GAMMA_CORRECTION {
            "doğrusal renk karışımı"
        } else {
            "web renk karışımı"
        };
        assert!(row.contains(blend), "{row}");
        s.backend = Some(Backend::TinySkia);
        let row = s.describe();
        assert!(
            row.contains("tiny-skia (yazılım) · wgpu denendi: NVIDIA GeForce RTX 3060"),
            "{row}"
        );
        assert!(row.contains("web renk karışımı"), "{row}");
        s.problem = Some("günlük yazılamadı: izin yok".into());
        assert!(s.describe().ends_with("günlük yazılamadı: izin yok"));
        let report = s.report();
        assert!(report.contains("adaptör: NVIDIA GeForce RTX 3060 · Dx12"));
        assert!(report.contains("ölçek: sistem 1.25"));
        assert!(report.contains("\nyazı çözümü: ? ms\n"), "{report}");
        assert!(report.contains("\nuyarılar: yok\n"), "{report}");
        s.captured
            .record(Level::Warn, "wgpu_hal::dx12", "sürücü eski");
        assert!(
            s.report()
                .ends_with("uyarılar:\n  - WARN wgpu_hal::dx12: sürücü eski\n")
        );
    }

    #[test]
    fn every_report_takes_the_latest_records() {
        let mut s = State {
            backend: Some(Backend::Wgpu),
            ..Default::default()
        };
        let mut c = Captured::default();
        c.record(Level::Warn, "wgpu_hal::dx12", "ilk uyarı");
        let (first, report) = s.next_report(c.clone());
        assert_eq!(first, 1);
        assert!(report.contains("ilk uyarı") && !report.contains("sonraki"));
        c.record(Level::Error, "wgpu_core::device", "sonraki hata");
        let (second, report) = s.next_report(c);
        assert_eq!(second, 2);
        assert!(
            report.contains("ERROR wgpu_core::device: sonraki hata"),
            "{report}"
        );
    }

    #[test]
    fn only_the_newest_write_sets_the_problem() {
        let mut s = State {
            log_seq: 2,
            ..Default::default()
        };
        s.logged(1, Err("eski".into()));
        assert_eq!(s.problem, None);
        s.logged(2, Err("izin yok".into()));
        assert_eq!(s.problem.as_deref(), Some("günlük yazılamadı: izin yok"));
        s.logged(1, Ok(()));
        assert!(
            s.problem.is_some(),
            "an older success must not hide the error"
        );
        s.logged(2, Ok(()));
        assert_eq!(s.problem, None);
    }

    #[test]
    fn a_late_older_report_never_replaces_a_newer_one() {
        let dir =
            std::env::temp_dir().join(format!("huddlemux-graphics-seq-{}", std::process::id()));
        let path = dir.join(LOG_FILE);
        let last = Mutex::new(0);
        write_newest(&last, 2, &path, "ölçek 1,25").unwrap();
        write_newest(&last, 1, &path, "ölçek ?").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ölçek 1,25");
        write_newest(&last, 3, &path, "ölçek 1,50").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ölçek 1,50");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn log_path_prefers_localappdata_on_windows() {
        let home = || Ok(PathBuf::from("/ev/.huddlemux"));
        let local = Some(PathBuf::from("C:/Users/a/AppData/Local"));
        assert_eq!(
            log_path(true, local.clone(), home()).unwrap(),
            PathBuf::from("C:/Users/a/AppData/Local/Huddlemux/Logs/desktop.log")
        );
        assert_eq!(
            log_path(false, local, home()).unwrap(),
            PathBuf::from("/ev/.huddlemux/desktop.log")
        );
        assert_eq!(
            log_path(true, Some(PathBuf::new()), home()).unwrap(),
            PathBuf::from("/ev/.huddlemux/desktop.log")
        );
        assert!(log_path(true, None, Err("profil yok".into())).is_err());
    }

    #[test]
    fn writes_a_private_log_and_replaces_it() {
        let dir = std::env::temp_dir().join(format!("huddlemux-graphics-{}", std::process::id()));
        let path = dir.join("Logs").join(LOG_FILE);
        write_to(&path, "ilk").unwrap();
        write_to(&path, "ikinci").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ikinci");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let blocked = dir.join("dosya");
        std::fs::write(&blocked, "").unwrap();
        let err = write_to(&blocked.join(LOG_FILE), "x").unwrap_err();
        assert!(err.contains("dosya"), "{err}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
