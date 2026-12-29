use crate::menu;
use std::{
    fs,
    io::{self, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{GUID, HSTRING, Interface},
};
use winreg::{RegKey, RegValue, enums::*};

const CLI: &[u8] = include_bytes!(env!("HUDDLEMUX_CLI"));
const GUI: &[u8] = include_bytes!(env!("HUDDLEMUX_DESKTOP"));
const CREATE_NO_WINDOW: u32 = 0x08000000;

mod closing;
mod processes;
mod selection;
pub use selection::Mode;
use selection::Selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageStatus {
    Pending,
    Active,
    Done,
    Skipped,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Stage {
    pub title: &'static str,
    pub detail: String,
    pub status: StageStatus,
    pub elapsed_ms: Option<u128>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Ok,
    Warn,
    Err,
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub elapsed: String,
    pub level: LogLevel,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct InstallSummary {
    pub headline: String,
    pub detail: String,
    pub log_path: String,
    pub elapsed: Duration,
    pub can_launch: bool,
}

#[derive(Clone, Debug)]
pub struct EnvInfo {
    pub root: String,
    pub free_bytes: Option<u64>,
    pub has_gui: bool,
    pub has_cli: bool,
    pub has_legacy: bool,
    has_legacy_alias: bool,
    cli_version: Option<String>,
    gui_version: Option<String>,
    running_procs: Vec<PathBuf>,
}

impl Default for EnvInfo {
    fn default() -> Self {
        Self {
            root: root().map_or("Kullanıcı klasörü bulunamadı".into(), |p| {
                p.display().to_string()
            }),
            free_bytes: None,
            has_gui: false,
            has_cli: false,
            has_legacy: false,
            has_legacy_alias: false,
            cli_version: None,
            gui_version: None,
            running_procs: Vec::new(),
        }
    }
}

impl EnvInfo {
    fn selected(&self, mode: Mode) -> Selection {
        Selection::new(mode, self.has_cli, self.has_gui).with_legacy_alias(self.has_legacy_alias)
    }
    pub fn cli_install_bytes(&self) -> usize {
        self.selected(Mode::Cli).cli_names().len() * CLI.len()
    }
    pub fn includes_gui(&self, mode: Mode) -> bool {
        self.selected(mode).gui && mode != Mode::Remove
    }
    pub fn needed(&self, mode: Mode) -> u64 {
        self.selected(mode).needed(CLI.len(), GUI.len())
    }
    pub fn running_for(&self, mode: Mode) -> Vec<String> {
        let targets = self.selected(mode).targets(Path::new(&self.root));
        self.running_procs
            .iter()
            .filter(|image| selection::matches_image(&targets, image))
            .filter_map(|image| image.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    }
}

pub fn cli_bytes() -> usize {
    CLI.len()
}

pub fn gui_bytes() -> usize {
    GUI.len()
}

pub fn format_mb(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub struct ProgressState {
    pub percent: f32,
    pub current_label: String,
    pub stages: Vec<Stage>,
    pub logs: Vec<LogEntry>,
    pub finished: Option<Result<InstallSummary, String>>,
}

impl ProgressState {
    pub fn new(mode: Mode) -> Self {
        let remove = mode == Mode::Remove;
        let stages = vec![
            Stage {
                title: "Disk ve klasör izni",
                detail: "Hedef konum ve boş alan doğrulanıyor".into(),
                status: StageStatus::Pending,
                elapsed_ms: None,
            },
            Stage {
                title: "Çalışan süreçler",
                detail: "Açık Huddlemux uygulamaları kontrol ediliyor".into(),
                status: StageStatus::Pending,
                elapsed_ms: None,
            },
            Stage {
                title: if remove {
                    "Kaldırılacak dosyalar"
                } else {
                    "Dosya hazırlama & doğrulama"
                },
                detail: if remove {
                    "Kurulu bileşenler işaretleniyor".into()
                } else {
                    "İkili dosyalar geçici alana yazılıyor".into()
                },
                status: StageStatus::Pending,
                elapsed_ms: None,
            },
            Stage {
                title: if remove {
                    "Dosyaları kaldırma"
                } else {
                    "Atomik yerleştirme"
                },
                detail: "Yedekli ve geri alınabilir geçiş".into(),
                status: StageStatus::Pending,
                elapsed_ms: None,
            },
            Stage {
                title: "CLI sürüm kontrolü",
                detail: "huddlemux --version doğrulaması".into(),
                status: StageStatus::Pending,
                elapsed_ms: None,
            },
            Stage {
                title: "PATH ve kısayollar",
                detail: "Kullanıcı PATH ve klasör menüsü".into(),
                status: StageStatus::Pending,
                elapsed_ms: None,
            },
            Stage {
                title: "Temizlik ve günlük",
                detail: "Eski sürümlerin temizliği ve setup.log".into(),
                status: StageStatus::Pending,
                elapsed_ms: None,
            },
        ];
        Self {
            percent: 0.02,
            current_label: "Kurulum hazırlanıyor…".into(),
            stages,
            logs: Vec::new(),
            finished: None,
        }
    }

    pub fn full_log_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "Huddlemux Kurulum Günlüğü (v{})\r\n",
            env!("CARGO_PKG_VERSION")
        ));
        for entry in &self.logs {
            let tag = match entry.level {
                LogLevel::Info => "INFO",
                LogLevel::Ok => " OK ",
                LogLevel::Warn => "WARN",
                LogLevel::Err => "ERR ",
            };
            out.push_str(&format!("[{}] [{}] {}\r\n", entry.elapsed, tag, entry.text));
        }
        out
    }
}

struct Reporter {
    shared: Option<Arc<Mutex<ProgressState>>>,
    started: Instant,
    stage_started: Instant,
}

impl Reporter {
    fn new(shared: Option<Arc<Mutex<ProgressState>>>) -> Self {
        let now = Instant::now();
        Self {
            shared,
            started: now,
            stage_started: now,
        }
    }

    fn log(&self, level: LogLevel, msg: impl Into<String>) {
        let Some(shared) = &self.shared else { return };
        let ms = self.started.elapsed().as_millis();
        let elapsed = format!("{:02}.{:03}s", ms / 1000, ms % 1000);
        if let Ok(mut st) = shared.lock() {
            st.logs.push(LogEntry {
                elapsed,
                level,
                text: msg.into(),
            });
        }
    }

    fn start_stage(&mut self, idx: usize, pct: f32, detail: impl Into<String>) {
        self.stage_started = Instant::now();
        let Some(shared) = &self.shared else { return };
        let detail = detail.into();
        if let Ok(mut st) = shared.lock() {
            st.percent = pct;
            if let Some(stage) = st.stages.get_mut(idx) {
                stage.status = StageStatus::Active;
                stage.detail = detail.clone();
                st.current_label = format!("{} — {}", stage.title, detail);
            }
        }
    }

    fn bump(&self, pct: f32, label: Option<String>) {
        let Some(shared) = &self.shared else { return };
        if let Ok(mut st) = shared.lock() {
            st.percent = st.percent.max(pct);
            if let Some(l) = label {
                st.current_label = l;
            }
        }
    }

    fn finish_stage(&self, idx: usize, status: StageStatus, detail: impl Into<String>, pct: f32) {
        let elapsed_ms = self.stage_started.elapsed().as_millis();
        let Some(shared) = &self.shared else { return };
        if let Ok(mut st) = shared.lock() {
            st.percent = st.percent.max(pct);
            if let Some(stage) = st.stages.get_mut(idx) {
                stage.status = status;
                stage.detail = detail.into();
                stage.elapsed_ms = Some(elapsed_ms);
            }
        }
    }

    fn fail_active(&self, detail: impl Into<String>) {
        let elapsed_ms = self.stage_started.elapsed().as_millis();
        let Some(shared) = &self.shared else { return };
        let detail = detail.into();
        if let Ok(mut st) = shared.lock() {
            st.current_label = format!("Kurulum durdu: {detail}");
            for stage in &mut st.stages {
                if stage.status == StageStatus::Active {
                    stage.status = StageStatus::Failed;
                    stage.detail = detail.clone();
                    stage.elapsed_ms = Some(elapsed_ms);
                }
            }
        }
    }
}

fn folder(id: &GUID) -> io::Result<PathBuf> {
    // SAFETY: the known-folder string is allocated by the shell and freed once after copying.
    unsafe {
        let ptr = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let path = ptr.to_string();
        CoTaskMemFree(Some(ptr.0.cast()));
        Ok(PathBuf::from(path.map_err(io::Error::other)?))
    }
}

pub fn root() -> io::Result<PathBuf> {
    Ok(folder(&FOLDERID_LocalAppData)?.join("Programs"))
}

pub fn gui(root: &Path) -> PathBuf {
    root.join(r"Huddlemux Desktop\huddlemux-desktop.exe")
}

// Both executables carry the ProductVersion string from packaging/stamp.rs.
// Read their resources without launching either installed program.
fn product_version(path: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let path = HSTRING::from(path);
    // SAFETY: the UTF-16 inputs and aligned output buffer remain live throughout.
    // VerQueryValueW returns a borrowed string inside the version information.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 || size > 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        let key = windows::core::w!(r"\StringFileInfo\041F04B0\ProductVersion");
        let mut ptr = std::ptr::null_mut();
        let mut len = 0;
        if !VerQueryValueW(data.as_ptr().cast(), key, &mut ptr, &mut len).as_bool() || ptr.is_null()
        {
            return None;
        }
        let units = std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize);
        let raw = String::from_utf16(units).ok()?;
        let version = raw.trim_end_matches('\0').split('+').next()?;
        semver::Version::parse(version).ok()?;
        Some(version.into())
    }
}

const TARGET: &str = env!("CARGO_PKG_VERSION");
const DOWNGRADE: &str = "Eski sürüme dön";

impl EnvInfo {
    fn components(&self, mode: Mode) -> [(&'static str, bool, bool, Option<&str>); 2] {
        let selected = self.selected(mode);
        [
            (
                "Masaüstü",
                selected.gui,
                self.has_gui,
                self.gui_version.as_deref(),
            ),
            (
                "CLI",
                selected.cli,
                self.has_cli,
                self.cli_version.as_deref(),
            ),
        ]
    }

    pub fn plan(&self, mode: Mode) -> [String; 2] {
        self.components(mode)
            .map(|(name, active, installed, version)| {
                let old = if installed {
                    version.unwrap_or("sürüm bilinmiyor")
                } else {
                    "yok"
                };
                let target = if !active {
                    old
                } else if mode == Mode::Remove {
                    "yok"
                } else {
                    TARGET
                };
                let action = component_action(mode, active, installed, version);
                format!("{name} · {old} → {target} · {action}")
            })
    }

    /// What an update that Huddlemux itself has started renews: all that is installed. None
    /// when there is nothing, or something newer: then the user looks at the page and decides.
    pub fn renewal(&self) -> Option<Mode> {
        let mode = match (self.has_gui, self.has_cli) {
            (true, true) => Mode::Both,
            (true, false) => Mode::Gui,
            _ => return None,
        };
        (self.action(mode) != DOWNGRADE).then_some(mode)
    }
    pub fn action(&self, mode: Mode) -> &'static str {
        let parts = self.components(mode);
        if mode == Mode::Remove {
            "Kaldır"
        } else if parts.iter().any(|&(_, active, exists, ver)| {
            component_action(mode, active, exists, ver) == DOWNGRADE
        }) {
            DOWNGRADE
        } else if mode == Mode::Repair && (self.has_gui || self.has_cli) {
            "Onar"
        } else if parts.iter().any(|&(_, active, exists, _)| active && exists) {
            "Güncelle"
        } else {
            "Kur"
        }
    }
}

fn component_action(
    mode: Mode,
    active: bool,
    installed: bool,
    version: Option<&str>,
) -> &'static str {
    if !active || (!installed && mode == Mode::Remove) {
        "Değişmez"
    } else if mode == Mode::Remove {
        "Kaldır"
    } else if !installed {
        "Kur"
    } else if version
        .and_then(|v| semver::Version::parse(v).ok())
        .is_some_and(|v| v > semver::Version::parse(TARGET).unwrap())
    {
        DOWNGRADE
    } else if mode == Mode::Repair {
        "Onar"
    } else {
        "Güncelle"
    }
}

/// Whether the menu of a folder offers the installed program. An update leaves it as it is.
pub fn in_menu() -> bool {
    root().is_ok_and(|root| menu::offers(&RegKey::predef(HKEY_CURRENT_USER), &gui(&root)))
}

/// Probe the current Windows installation environment (called asynchronously on startup).
pub fn probe_env() -> EnvInfo {
    let mut info = EnvInfo::default();
    if let Ok(root_dir) = root() {
        info.root = root_dir.display().to_string();
        let desktop = gui(&root_dir);
        let cli = root_dir.join(r"Huddlemux CLI\bin\huddlemux.exe");
        let old_gui = root_dir.join(r"Ortak Desktop\ortak-desktop.exe");
        let old_cli = root_dir.join(r"Ortak CLI\bin\ortak.exe");
        info.has_gui = desktop.exists();
        info.has_cli = cli.exists();
        info.has_legacy = old_gui.exists() || old_cli.exists();
        info.has_legacy_alias = old_cli.is_file() || cli.with_file_name("ortak.exe").is_file();
        let mut free = 0u64;
        // SAFETY: live UTF-16 path and valid output pointer.
        let got = unsafe {
            GetDiskFreeSpaceExW(
                &HSTRING::from(root_dir.as_path()),
                Some(&mut free),
                None,
                None,
            )
        };
        if got.is_ok() {
            info.free_bytes = Some(free);
        }
        info.cli_version = product_version(&cli);
        info.gui_version = product_version(&desktop);
        info.running_procs = processes::images(&info.selected(Mode::Both).targets(&root_dir));
    }
    info
}

fn check_folder(target: &Path, remove: bool) -> io::Result<()> {
    let dir = target.parent().ok_or_else(|| io::Error::other("folder"))?;
    if target.is_symlink() || dir.is_symlink() {
        return Err(io::Error::other("link"));
    }
    if target.try_exists()? {
        let info = fs::metadata(target)?;
        if !info.is_file() || info.permissions().readonly() {
            return Err(io::Error::from_raw_os_error(5));
        }
    } else if remove {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".huddlemux-write-check-{}", std::process::id()));
    drop(fs::File::create_new(&probe)?);
    fs::remove_file(probe)
}

fn shortcut(tmp: &Path, target: &Path) -> io::Result<()> {
    // SAFETY: this worker initializes an STA and releases the COM objects before uninitializing.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(target))?;
            link.SetWorkingDirectory(&HSTRING::from(target.parent().unwrap()))?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(tmp), true)?;
            Ok(())
        })();
        CoUninitialize();
        result
    }
}

fn user_path(bin: &Path, remove: bool, drop_also: Option<&Path>) -> io::Result<bool> {
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey("Environment")?;
    let read = || match k.get_raw_value("Path") {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    let original = read()?;
    let mut val = original
        .as_ref()
        .map(|v| RegValue {
            vtype: v.vtype.clone(),
            bytes: v.bytes.clone(),
        })
        .unwrap_or(RegValue {
            vtype: REG_EXPAND_SZ,
            bytes: vec![].into(),
        });
    if !matches!(val.vtype, REG_EXPAND_SZ | REG_SZ) || val.bytes.len() % 2 != 0 {
        return Err(io::Error::other("path-type"));
    }
    let utf: Vec<_> = val
        .bytes
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let old = String::from_utf16(&utf).map_err(|_| io::Error::other("path-format"))?;
    let dir = bin.to_str().ok_or(io::Error::other("path-format"))?;
    let extra = drop_also.and_then(|p| p.to_str());
    let mut found = false;
    let old = old.trim_end_matches('\0');
    if old.contains('\0') {
        return Err(io::Error::other("path-format"));
    }
    let mut new = old
        .split(';')
        .filter(|s| {
            let trimmed = s.trim().trim_matches('"').trim_end_matches('\\');
            if extra.is_some_and(|e| trimmed.eq_ignore_ascii_case(e)) {
                return false;
            }
            if trimmed.eq_ignore_ascii_case(dir) {
                let keep = !remove && !found;
                found = true;
                keep
            } else {
                true
            }
        })
        .collect::<Vec<_>>()
        .join(";");
    if !remove && !found {
        if !new.is_empty() && !new.ends_with(';') {
            new.push(';')
        }
        new.push_str(dir);
    }
    if old == new {
        return Ok(false);
    }
    val.bytes = new
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>()
        .into();
    if read()? != original {
        return Err(io::Error::other("concurrent-update"));
    }
    k.set_raw_value("Path", &val)?;
    let text: Vec<_> = std::ffi::OsStr::new("Environment")
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: constant system message, string lives through the synchronous broadcast.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(text.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
    Ok(true)
}

/// What Huddlemux Desktop writes so that Windows shows its notifications, below
/// HKEY_CURRENT_USER and in the local app data. A test in
/// desktop/src/notify/toast.rs compares the names with its own.
const NOTIFY_KEYS: [&str; 2] = [
    r"Software\Classes\AppUserModelId\com.github.deadfellow34.huddlemux",
    r"Software\Classes\CLSID\{B5C95E1B-FC1F-40AF-8522-AC6820013438}",
];
const LEGACY_NOTIFY_KEY: &str = r"Software\Classes\AppUserModelId\com.github.deadfellow34.ortak";
const NOTIFY_ICON: &str = r"Huddlemux\huddlemux.png";
const LEGACY_NOTIFY_ICON: &str = r"Ortak\ortak.png";

/// Not worth an error: without the program the rest does nothing.
fn forget_notifications() {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    for key in NOTIFY_KEYS {
        let _ = user.delete_subkey_all(key);
    }
    let _ = user.delete_subkey_all(LEGACY_NOTIFY_KEY);
    if let Ok(dir) = folder(&FOLDERID_LocalAppData) {
        let _ = fs::remove_file(dir.join(NOTIFY_ICON));
        let _ = fs::remove_file(dir.join(LEGACY_NOTIFY_ICON));
    }
}

/// Where Huddlemux Desktop writes that it starts with Windows, and where the task manager
/// says something to that. A test in desktop/src/shell/startup.rs compares the names.
const STARTUP_KEYS: [&str; 2] = [
    r"Software\Microsoft\Windows\CurrentVersion\Run",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
];
const STARTUP_NAME: &str = "Huddlemux";
const LEGACY_STARTUP_NAME: &str = "Ortak";

fn forget_startup() {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    for key in STARTUP_KEYS {
        if let Ok(key) = user.open_subkey_with_flags(key, KEY_SET_VALUE) {
            let _ = key.delete_value(STARTUP_NAME);
            let _ = key.delete_value(LEGACY_STARTUP_NAME);
        }
    }
}

/// Retire legacy program files only. The app owns data migration.
fn retire_legacy(root: &Path, desktop: &Path, use_cli: bool, use_gui: bool, rep: &Reporter) {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let mut cleaned = 0usize;
    if use_cli {
        let old_cli = root.join(r"Ortak CLI\bin\ortak.exe");
        if fs::remove_file(&old_cli).is_ok() {
            cleaned += 1;
            rep.log(LogLevel::Info, "Önceki CLI kurulumu kaldırıldı.");
        }
        if let Some(dir) = old_cli.parent() {
            let _ = fs::remove_dir(dir);
            if let Some(parent) = dir.parent() {
                let _ = fs::remove_dir(parent);
            }
        }
    }
    if use_gui {
        let old_gui = root.join(r"Ortak Desktop\ortak-desktop.exe");
        if fs::remove_file(&old_gui).is_ok() {
            cleaned += 1;
            rep.log(LogLevel::Info, "Önceki masaüstü kurulumu kaldırıldı.");
        }
        if let Some(dir) = old_gui.parent() {
            let _ = fs::remove_dir(dir);
        }
        if let Ok(programs) = folder(&FOLDERID_Programs)
            && fs::remove_file(programs.join("Ortak Desktop.lnk")).is_ok()
        {
            cleaned += 1;
        }
        let _ = user.delete_subkey_all(LEGACY_NOTIFY_KEY);
        if let Ok(dir) = folder(&FOLDERID_LocalAppData) {
            let _ = fs::remove_file(dir.join(LEGACY_NOTIFY_ICON));
        }
        // Migrate Windows startup entry from Ortak to Huddlemux if it was enabled.
        if let Ok(run) = user.open_subkey_with_flags(STARTUP_KEYS[0], KEY_READ | KEY_SET_VALUE)
            && run.get_value::<String, _>(LEGACY_STARTUP_NAME).is_ok()
        {
            let line = format!("\"{}\" --startup", desktop.display());
            // Preserve the opaque Task Manager state, including disabled entries.
            let approved = user.open_subkey_with_flags(STARTUP_KEYS[1], KEY_READ | KEY_SET_VALUE);
            let migrate = || -> io::Result<()> {
                if run.get_raw_value(STARTUP_NAME).is_ok() {
                    return Ok(());
                }
                match &approved {
                    Ok(key) => match key.get_raw_value(LEGACY_STARTUP_NAME) {
                        Ok(state) => {
                            if key.get_raw_value(STARTUP_NAME).is_err() {
                                key.set_raw_value(STARTUP_NAME, &state)?;
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                        Err(e) => return Err(e),
                    },
                    Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                    Err(e) => return Err(io::Error::from(e.kind())),
                }
                run.set_value(STARTUP_NAME, &line)
            };
            if migrate().is_err() {
                rep.log(LogLevel::Warn, "Windows başlangıç tercihi taşınamadı.");
                return;
            }
            let _ = run.delete_value(LEGACY_STARTUP_NAME);
            if let Ok(said) = approved {
                let _ = said.delete_value(LEGACY_STARTUP_NAME);
            }
            rep.log(
                LogLevel::Info,
                "Windows başlangıç kaydı Huddlemux’a taşındı.",
            );
        }
    }
    if cleaned > 0 {
        rep.log(
            LogLevel::Ok,
            format!("Önceki sürümden {cleaned} öğe kaldırıldı. Kullanıcı verileri korundu."),
        );
    }
}

struct Change {
    dest: PathBuf,
    stage: PathBuf,
    backup: PathBuf,
    prev: Option<Vec<u8>>,
    bytes: Option<Vec<u8>>,
    moved: bool,
    placed: bool,
}

impl Change {
    fn prepare(
        dest: PathBuf,
        remove: bool,
        payload: Option<&[u8]>,
        gui: &Path,
        retry_locks: bool,
    ) -> io::Result<Self> {
        let dir = dest.parent().unwrap();
        fs::create_dir_all(dir)?;
        if dest.is_symlink() || dir.is_symlink() {
            return Err(io::Error::other("link"));
        }
        let prev = if dest.try_exists()? {
            let mut attempts = if retry_locks { 10 } else { 1 };
            loop {
                match fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(0)
                    .open(&dest)
                {
                    Ok(guard) => {
                        drop(guard);
                        break;
                    }
                    Err(e) if attempts > 1 => {
                        attempts -= 1;
                        thread::sleep(Duration::from_millis(150));
                        let _ = e;
                    }
                    Err(e) => return Err(e),
                }
            }
            Some(fs::read(&dest)?)
        } else {
            None
        };
        let tag = format!(
            ".huddlemux-{}-{}",
            std::process::id(),
            dest.file_name().unwrap().to_string_lossy()
        );
        let stage = dir.join(format!("{tag}.tmp.lnk"));
        let backup = dir.join(format!("{tag}.previous"));
        if backup.try_exists()? || stage.try_exists()? {
            return Err(io::Error::other("staging"));
        }
        let mut change = Self {
            dest,
            stage,
            backup,
            prev,
            bytes: None,
            moved: false,
            placed: false,
        };
        if !remove {
            match payload {
                Some(bytes) => {
                    let mut f = fs::File::create_new(&change.stage)?;
                    f.write_all(bytes)?;
                    f.sync_all()?;
                    drop(f);
                    if fs::read(&change.stage)? != bytes {
                        return Err(io::Error::other("verify"));
                    }
                }
                None => shortcut(&change.stage, gui)?,
            }
            change.bytes = Some(fs::read(&change.stage)?);
        }
        Ok(change)
    }

    fn apply(&mut self) -> io::Result<()> {
        if let Some(before) = &self.prev {
            if fs::read(&self.dest)? != *before {
                return Err(io::Error::other("changed"));
            }
            fs::rename(&self.dest, &self.backup)?;
            self.moved = true;
        }
        if self.bytes.is_some() {
            fs::hard_link(&self.stage, &self.dest)?;
            self.placed = true;
        }
        Ok(())
    }

    fn rollback(&self) -> io::Result<()> {
        if self.placed && self.dest.try_exists()? {
            if fs::read(&self.dest)? != *self.bytes.as_ref().unwrap() {
                return Err(io::Error::other("Hedef değişti"));
            }
            fs::remove_file(&self.dest)?;
        }
        if self.moved {
            if self.dest.try_exists()? {
                return Err(io::Error::other("Hedef dolu"));
            }
            fs::rename(&self.backup, &self.dest)?;
        }
        match &self.prev {
            Some(old) if fs::read(&self.dest)? != *old => {
                Err(io::Error::other("İçerik doğrulanamadı"))
            }
            None if self.dest.try_exists()? => Err(io::Error::other("Yeni dosya kaldı")),
            _ => Ok(()),
        }
    }
}

impl Drop for Change {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.stage);
    }
}

/// `folders`: the menu of a folder offers Huddlemux.
fn transaction(
    mode: Mode,
    folders: bool,
    auto_close: bool,
    phase: &mut &'static str,
    rep: &mut Reporter,
) -> io::Result<()> {
    let root = root()?;
    fs::create_dir_all(&root)?;
    let bin = root.join(r"Huddlemux CLI\bin");
    let legacy_bin = root.join(r"Ortak CLI\bin");
    let cli = bin.join("huddlemux.exe");
    let desktop = gui(&root);
    let link = folder(&FOLDERID_Programs)?.join("Huddlemux Desktop.lnk");
    let selected = Selection::new(mode, cli.try_exists()?, desktop.try_exists()?);
    let selected = selected.with_legacy_alias(
        selected.cli
            && (bin.join("ortak.exe").try_exists()?
                || legacy_bin.join("ortak.exe").try_exists()?),
    );
    let Selection {
        cli: use_cli,
        gui: use_gui,
        remove,
        ..
    } = selected;

    rep.log(
        LogLevel::Info,
        format!(
            "Hedef kök: {} · Kip: {mode:?} (CLI: {}, Masaüstü: {})",
            root.display(),
            if use_cli { "evet" } else { "hayır" },
            if use_gui { "evet" } else { "hayır" }
        ),
    );

    // Check required space and directory writes before asking any application to close.
    *phase = "Boş alan ve yazma izni";
    rep.start_stage(0, 0.08, "Disk alanı ve yazma izinleri denetleniyor…");
    let mut free = 0;
    // SAFETY: a live UTF-16 path and one valid output pointer.
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(root.as_path()), Some(&mut free), None, None)?;
    }
    let needed = selected.needed(CLI.len(), GUI.len());
    rep.log(
        LogLevel::Info,
        format!(
            "Boş disk alanı: {} (gereken: {})",
            format_mb(free),
            format_mb(needed)
        ),
    );
    if free < needed {
        return Err(io::Error::from_raw_os_error(112));
    }
    let targets = selected.targets(&root);
    for target in &targets {
        let legacy = target.starts_with(root.join("Ortak Desktop"))
            || target.starts_with(root.join("Ortak CLI"));
        check_folder(target, remove || legacy)?;
    }
    if use_gui {
        check_folder(&link, remove)?;
    }
    rep.finish_stage(
        0,
        StageStatus::Done,
        format!("{} boş alan hazır", format_mb(free)),
        0.16,
    );
    *phase = "Çalışan süreçler";
    if auto_close {
        rep.start_stage(
            1,
            0.20,
            "Seçili uygulamaların kaydedip kapanması bekleniyor…",
        );
        processes::close(&targets, rep)?;
        rep.finish_stage(
            1,
            StageStatus::Done,
            "Seçili dosyalar kullanıma hazır",
            0.26,
        );
    } else {
        rep.finish_stage(1, StageStatus::Skipped, "Sessiz kipte atlandı", 0.26);
    }

    // Stage 2: Stage & byte-verify all target files.
    let mut changes = Vec::new();
    rep.start_stage(
        2,
        0.30,
        if remove {
            "Kaldırılacak dosyalar hazırlanıyor…"
        } else {
            "Dosyalar yazılıyor ve byte-byte doğrulanıyor…"
        },
    );
    *phase = "CLI dosyası";
    if use_cli {
        for label in selected.cli_names() {
            let dest = bin.join(label);
            rep.log(
                LogLevel::Info,
                if remove {
                    format!("Kaldırmaya hazırlanıyor: {}", dest.display())
                } else {
                    format!(
                        "Hazırlanıyor: {label} ({}) → {}",
                        format_mb(CLI.len() as u64),
                        dest.display()
                    )
                },
            );
            changes.push(Change::prepare(
                dest,
                remove,
                Some(CLI),
                &desktop,
                auto_close,
            )?);
        }
        rep.bump(0.42, Some("CLI dosyaları doğrulandı".into()));
    }
    if use_gui {
        *phase = "Huddlemux Desktop dosyası";
        rep.log(
            LogLevel::Info,
            if remove {
                format!("Kaldırmaya hazırlanıyor: {}", desktop.display())
            } else {
                format!(
                    "Hazırlanıyor: huddlemux-desktop.exe ({}) → {}",
                    format_mb(GUI.len() as u64),
                    desktop.display()
                )
            },
        );
        changes.push(Change::prepare(
            desktop.clone(),
            remove,
            Some(GUI),
            &desktop,
            auto_close,
        )?);
        rep.bump(0.56, Some("Huddlemux Desktop doğrulandı".into()));
        *phase = "Başlat menüsü kısayolu";
        rep.log(
            LogLevel::Info,
            if remove {
                format!("Başlat kısayolu kaldırılacak: {}", link.display())
            } else {
                format!("Başlat menüsü kısayolu hazırlanıyor: {}", link.display())
            },
        );
        changes.push(Change::prepare(link, remove, None, &desktop, auto_close)?);
    }
    rep.finish_stage(
        2,
        StageStatus::Done,
        format!("{} dosya hazırlandı ve doğrulandı", changes.len()),
        0.62,
    );

    // Stage 3..5: Transactional swap + CLI verification + PATH & Explorer menu.
    let result = (|| {
        *phase = "Dosyaları değiştirme";
        rep.start_stage(
            3,
            0.66,
            if remove {
                "Dosyalar kaldırılıyor…"
            } else {
                "Dosyalar atomik olarak yerleştiriliyor…"
            },
        );
        for file in &mut changes {
            file.apply()?;
            rep.log(
                LogLevel::Ok,
                if remove {
                    format!("Kaldırıldı: {}", file.dest.display())
                } else {
                    format!("Yerleştirildi: {}", file.dest.display())
                },
            );
        }
        rep.finish_stage(
            3,
            StageStatus::Done,
            if remove {
                "Bileşenler kaldırıldı"
            } else {
                "Tüm dosyalar yerleştirildi"
            },
            0.76,
        );

        if use_cli {
            if !remove {
                *phase = "CLI sürüm kontrolü";
                rep.start_stage(4, 0.78, "huddlemux --version çalıştırılıyor…");
                let output = Command::new(&cli)
                    .arg("--version")
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()?;
                let told = String::from_utf8_lossy(&output.stdout);
                let told_trim = told.trim();
                // The commit behind the plus can be another one.
                let version = told_trim.split('+').next();
                if !output.status.success()
                    || version != Some(concat!("huddlemux ", env!("CARGO_PKG_VERSION")))
                {
                    return Err(io::Error::other("version"));
                }
                rep.log(LogLevel::Ok, format!("CLI doğrulandı: {told_trim}"));
                rep.finish_stage(4, StageStatus::Done, told_trim.to_owned(), 0.84);
            } else {
                rep.finish_stage(4, StageStatus::Skipped, "Kaldırma kipinde atlandı", 0.84);
            }
        } else {
            rep.finish_stage(4, StageStatus::Skipped, "CLI seçili değil", 0.84);
        }

        rep.start_stage(5, 0.86, "PATH ve kısayollar güncelleniyor…");
        let mut path_notes = Vec::new();
        if use_gui && !remove {
            *phase = "Klasör menüsü";
            let user = RegKey::predef(HKEY_CURRENT_USER);
            menu::withdraw(&user);
            if folders {
                menu::offer(&user, &desktop)?;
                rep.log(
                    LogLevel::Ok,
                    "Klasör sağ tık menüsü kaydedildi (“Huddlemux’ta aç”).",
                );
                path_notes.push("Sağ tık menüsü açık");
            } else {
                rep.log(LogLevel::Info, "Klasör sağ tık menüsü kapalı bırakıldı.");
                path_notes.push("Sağ tık menüsü kapalı");
            }
        }
        if use_cli {
            *phase = "Kullanıcı PATH kaydı";
            let changed = user_path(&bin, remove, Some(&legacy_bin))?;
            if changed {
                rep.log(
                    LogLevel::Ok,
                    if remove {
                        format!("PATH kaydı temizlendi: {}", bin.display())
                    } else {
                        format!("Kullanıcı PATH’ine eklendi: {}", bin.display())
                    },
                );
                path_notes.push("PATH güncellendi");
            } else {
                rep.log(
                    LogLevel::Info,
                    format!("Kullanıcı PATH zaten güncel: {}", bin.display()),
                );
                path_notes.push("PATH güncel");
            }
        }
        rep.finish_stage(
            5,
            StageStatus::Done,
            if path_notes.is_empty() {
                "Tamamlandı".into()
            } else {
                path_notes.join(" · ")
            },
            0.93,
        );
        Ok(())
    })();

    if result.is_err() {
        rep.log(
            LogLevel::Warn,
            "Hata oluştu — önceki dosyalar geri yükleniyor (rollback)…",
        );
        let mut failures = Vec::new();
        if matches!(*phase, "Klasör menüsü" | "Kullanıcı PATH kaydı") {
            failures.push("Windows PATH ve klasör menüsü kayıtları kısmen değişmiş olabilir. Onarımdan sonra bu iki ayarı kontrol et.".into());
        }
        for f in changes.iter().rev() {
            if let Err(reason) = f.rollback() {
                failures.push(format!(
                    "{} ({reason}) · Yedek: {}",
                    f.dest.display(),
                    if f.moved {
                        f.backup.display().to_string()
                    } else {
                        "yok".into()
                    }
                ));
            }
        }
        if !failures.is_empty() {
            *phase = ROLLBACK;
            let message = format!(
                "{}\nUygulamaları kapat, yedekleri koru ve “Kurulu bileşenleri onar” seçeneğini çalıştır.",
                failures.join("\n")
            );
            rep.log(LogLevel::Err, message.clone());
            return Err(io::Error::other(message));
        }
        rep.log(LogLevel::Info, "Önceki dosyalar doğrulandı.");
    } else {
        rep.start_stage(6, 0.95, "Yedekler ve eski kayıtlar temizleniyor…");
        for f in changes {
            if f.moved {
                let _ = fs::remove_file(&f.backup);
            }
        }
        retire_legacy(&root, &desktop, use_cli, use_gui, rep);
        if remove {
            forget_notifications();
            forget_startup();
            menu::withdraw(&RegKey::predef(HKEY_CURRENT_USER));
            rep.log(
                LogLevel::Ok,
                "Bildirim, başlangıç ve klasör menüsü kayıtları temizlendi.",
            );
        }
        rep.finish_stage(6, StageStatus::Done, "Kurulum tamamlandı", 1.0);
    }
    result
}

const ROLLBACK: &str = "Geri yükleme doğrulanamadı";

fn write_setup_log(mode: Mode, phase: &str, code: i32) -> String {
    let record = format!("{mode:?} · {phase} · kod {code}\r\n");
    folder(&FOLDERID_LocalAppData)
        .into_iter()
        .chain([std::env::temp_dir()])
        .find_map(|dir| {
            let dir = dir.join(r"Huddlemux\Logs");
            fs::create_dir_all(&dir).ok()?;
            let file = dir.join("setup.log");
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&file)
                .ok()?
                .write_all(record.as_bytes())
                .ok()?;
            Some(file)
        })
        .map_or("Günlük yazılamadı".into(), |p| p.display().to_string())
}

fn failure_detail(phase: &str, result: &io::Result<()>) -> String {
    match result {
        Err(e) if phase == ROLLBACK => format!("{phase}\n{e}"),
        _ => phase.into(),
    }
}

fn error_message(phase: &str, code: i32, log: &str) -> String {
    let reason = match code {
        5 | 32 | 33 => {
            "Dosya kilitli veya yazma izni yok. Çalışan görevler zorla kapatılmadı. Görev bitince tekrar dene."
        }
        112 => "Yeterli disk alanı yok. Yer açıp yeniden dene.",
        _ => "Paketi ve klasörün yazma iznini kontrol edip yeniden dene.",
    };
    format!("Kurulum durdu · {phase} (kod {code})\n{reason}\nGünlük: {log}")
}

/// Interactive GUI runner with live progress + automatic closing of running instances.
pub fn run_live(
    mode: Mode,
    folders: bool,
    auto_close: bool,
    shared: Arc<Mutex<ProgressState>>,
) -> Result<InstallSummary, String> {
    let started = Instant::now();
    let mut rep = Reporter::new(Some(shared.clone()));
    let mut phase = "Hedef klasör";
    let result = transaction(mode, folders, auto_close, &mut phase, &mut rep);
    let code = result
        .as_ref()
        .err()
        .and_then(|e| e.raw_os_error())
        .unwrap_or(i32::from(result.is_err()));
    let detail = failure_detail(phase, &result);
    let log_path = write_setup_log(mode, &detail, code);
    rep.log(LogLevel::Info, format!("Günlük kaydedildi: {log_path}"));

    match result {
        Ok(()) => {
            let can_launch =
                !matches!(mode, Mode::Cli | Mode::Remove) && root().is_ok_and(|p| gui(&p).exists());
            let (headline, detail): (String, String) = if mode == Mode::Remove {
                (
                    "Huddlemux kaldırıldı".into(),
                    "Program dosyaları kaldırıldı. Sohbetlerin ve proje ayarların korundu.".into(),
                )
            } else {
                (
                    concat!("Huddlemux ", env!("CARGO_PKG_VERSION"), " hazır").into(),
                    "Kurulum tamamlandı. Terminal komutları için yeni bir terminal penceresi açabilirsin."
                        .into(),
                )
            };
            rep.log(LogLevel::Ok, headline.clone());
            Ok(InstallSummary {
                headline,
                detail,
                log_path,
                elapsed: started.elapsed(),
                can_launch,
            })
        }
        Err(_) => {
            let msg = error_message(&detail, code, &log_path);
            rep.log(LogLevel::Err, msg.clone());
            rep.fail_active(format!("{phase} (kod {code})"));
            Err(msg)
        }
    }
}

/// Unattended CLI runner (`--quiet`).
pub fn run(mode: Mode, folders: bool, auto_close: bool) -> Result<String, String> {
    let mut rep = Reporter::new(None);
    let mut phase = "Hedef klasör";
    let result = transaction(mode, folders, auto_close, &mut phase, &mut rep);
    let code = result
        .as_ref()
        .err()
        .and_then(|e| e.raw_os_error())
        .unwrap_or(i32::from(result.is_err()));
    let detail = failure_detail(phase, &result);
    let log = write_setup_log(mode, &detail, code);
    if result.is_ok() {
        return Ok(if mode == Mode::Remove {
            "Kaldırıldı. Sohbetlerin ve projelerin korundu."
        } else {
            concat!(
                "Huddlemux ",
                env!("CARGO_PKG_VERSION"),
                " kuruldu. Yeni bir terminal açarak kullanabilirsin."
            )
        }
        .into());
    }
    Err(error_message(&detail, code, &log))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_alone_drives_the_plan_and_downgrade_label() {
        let env = EnvInfo {
            has_gui: true,
            gui_version: Some("999.0.0".into()),
            ..Default::default()
        };
        assert_eq!(env.action(Mode::Both), DOWNGRADE);
        assert!(env.plan(Mode::Gui)[0].contains(DOWNGRADE));
        assert!(env.plan(Mode::Gui)[1].contains("Değişmez"));
        assert_eq!(env.action(Mode::Cli), "Kur");
    }

    #[test]
    fn an_update_renews_what_is_there_and_never_goes_back() {
        let env = |gui: Option<&str>, cli: Option<&str>| EnvInfo {
            has_gui: gui.is_some(),
            has_cli: cli.is_some(),
            gui_version: gui.map(Into::into),
            cli_version: cli.map(Into::into),
            ..Default::default()
        };
        let old = Some("0.1.0");
        assert_eq!(env(old, old).renewal(), Some(Mode::Both));
        assert_eq!(env(old, None).renewal(), Some(Mode::Gui));
        for other in [
            env(None, None),
            env(None, old),
            env(Some("999.0.0"), None),
            env(old, Some("999.0.0")),
        ] {
            assert_eq!(other.renewal(), None);
        }
    }

    #[test]
    fn rollback_reports_locked_destination_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("hm-rollback-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("app.exe");
        fs::write(&dest, b"before").unwrap();
        let mut change =
            Change::prepare(dest.clone(), false, Some(b"after"), &dest, false).unwrap();
        change.apply().unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&dest)
            .unwrap();
        assert!(change.rollback().is_err());
        assert_eq!(fs::read(&change.backup).unwrap(), b"before");
        drop(lock);
        change.rollback().unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"before");
        drop(change);
        fs::remove_dir_all(dir).unwrap();
    }
}
