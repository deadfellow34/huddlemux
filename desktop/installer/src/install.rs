use crate::menu;
use std::{
    fs,
    io::{self, Write},
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{GUID, HSTRING},
};
use winreg::{RegKey, RegValue, enums::*};

const CLI: &[u8] = include_bytes!(env!("HUDDLEMUX_CLI"));
const GUI: &[u8] = include_bytes!(env!("HUDDLEMUX_DESKTOP"));
const CREATE_NO_WINDOW: u32 = 0x08000000;

mod change;
mod closing;
mod plan;
mod processes;
mod progress;
mod selection;
use change::Change;
pub use plan::{Deed, EnvInfo, Found, Piece, TARGET, format_mb};
use progress::Reporter;
pub use progress::{
    Failure, InstallSummary, Left, LogEntry, LogLevel, ProgressState, Stage, StageStatus,
};
pub use selection::Mode;
use selection::Selection;

pub fn cli_bytes() -> usize {
    CLI.len()
}

pub fn gui_bytes() -> usize {
    GUI.len()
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
    } else {
        info.root = "Kullanıcı klasörü bulunamadı".into();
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

pub const CHANGED: &str = "Kurulu sürüm değişti";

/// `folders`: the menu of a folder offers Huddlemux.
fn transaction(
    mode: Mode,
    folders: bool,
    auto_close: bool,
    shown: Option<&EnvInfo>,
    phase: &mut &'static str,
    rep: &mut Reporter,
) -> io::Result<()> {
    let root = root()?;
    let changed = || shown.is_some_and(|old| !old.same_install(&probe_env(), mode));
    if changed() {
        *phase = CHANGED;
        return Err(io::Error::other(CHANGED));
    }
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
    rep.start_stage(0, 0.08, "Boş yer ve yazma izni denetleniyor");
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
    rep.finish_stage(0, StageStatus::Done, 0.16);
    *phase = "Çalışan süreçler";
    if auto_close {
        rep.start_stage(1, 0.20, "Açık pencerelerin kapanması bekleniyor");
        processes::close(&targets, rep)?;
        rep.finish_stage(1, StageStatus::Done, 0.26);
    } else {
        rep.finish_stage(1, StageStatus::Skipped, 0.26);
    }

    // Stage 2: Stage & byte-verify all target files.
    let mut changes = Vec::new();
    rep.start_stage(
        2,
        0.30,
        if remove {
            "Kaldırılacak dosyalara bakılıyor"
        } else {
            "Dosyalar hazırlanıyor"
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
        rep.bump(
            0.42,
            if remove {
                "Kaldırılacak dosyalara bakılıyor"
            } else {
                "Terminal komutları hazır"
            },
        );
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
        rep.bump(
            0.56,
            if remove {
                "Kaldırılacak dosyalara bakılıyor"
            } else {
                "Masaüstü uygulaması hazır"
            },
        );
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
    rep.finish_stage(2, StageStatus::Done, 0.62);
    // Another setup may have finished while we waited for running programs.
    // From here on Change::apply also compares each file with its staged original.
    if changed() {
        *phase = CHANGED;
        return Err(io::Error::other(CHANGED));
    }

    // Stage 3..5: Transactional swap + CLI verification + PATH & Explorer menu.
    let result = (|| {
        *phase = "Dosyaları değiştirme";
        rep.start_stage(
            3,
            0.66,
            if remove {
                "Dosyalar kaldırılıyor"
            } else {
                "Dosyalar yerleştiriliyor"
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
        rep.finish_stage(3, StageStatus::Done, 0.76);

        if use_cli {
            if !remove {
                *phase = "CLI sürüm kontrolü";
                rep.start_stage(4, 0.78, "Terminal komutu deneniyor");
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
                rep.finish_stage(4, StageStatus::Done, 0.84);
            } else {
                rep.finish_stage(4, StageStatus::Skipped, 0.84);
            }
        } else {
            rep.finish_stage(4, StageStatus::Skipped, 0.84);
        }

        rep.start_stage(5, 0.86, "Kısayollar ve terminal yolu ayarlanıyor");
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
            } else {
                rep.log(LogLevel::Info, "Klasör sağ tık menüsü kapalı bırakıldı.");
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
            } else {
                rep.log(
                    LogLevel::Info,
                    format!("Kullanıcı PATH zaten güncel: {}", bin.display()),
                );
            }
        }
        rep.finish_stage(5, StageStatus::Done, 0.93);
        Ok(())
    })();

    if result.is_err() {
        rep.log(
            LogLevel::Warn,
            "Hata oluştu — önceki dosyalar geri yükleniyor (rollback)…",
        );
        let mut failures = Vec::new();
        let entries = matches!(*phase, "Klasör menüsü" | "Kullanıcı PATH kaydı");
        if entries {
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
        rep.left = Left::of(entries, failures.len() - usize::from(entries));
        if !failures.is_empty() {
            *phase = ROLLBACK;
            let message = format!(
                "{}\nUygulamaları kapat, yedekleri koru ve Seçenekler’den “Onar”ı çalıştır.",
                failures.join("\n")
            );
            rep.log(LogLevel::Err, message.clone());
            return Err(io::Error::other(message));
        }
        rep.log(LogLevel::Info, "Önceki dosyalar doğrulandı.");
    } else {
        rep.start_stage(6, 0.95, "Eski dosyalar temizleniyor");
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
        rep.finish_stage(6, StageStatus::Done, 1.0);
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
    shown: &EnvInfo,
    shared: Arc<Mutex<ProgressState>>,
) -> Result<InstallSummary, Failure> {
    let started = Instant::now();
    let mut rep = Reporter::new(Some(shared.clone()));
    let mut phase = "Hedef klasör";
    let result = transaction(mode, folders, auto_close, Some(shown), &mut phase, &mut rep);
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
            let headline = if mode == Mode::Remove {
                "Huddlemux kaldırıldı"
            } else {
                concat!("Huddlemux ", env!("CARGO_PKG_VERSION"), " hazır")
            };
            rep.log(LogLevel::Ok, headline);
            Ok(InstallSummary {
                headline,
                elapsed: started.elapsed(),
                can_launch,
            })
        }
        Err(_) => {
            let msg = error_message(&detail, code, &log_path);
            rep.log(LogLevel::Err, msg.clone());
            rep.fail_active();
            Err(Failure {
                code,
                phase,
                left: rep.left,
                text: msg,
            })
        }
    }
}

/// Unattended CLI runner (`--quiet`).
pub fn run(mode: Mode, folders: bool, auto_close: bool) -> Result<String, String> {
    let mut rep = Reporter::new(None);
    let mut phase = "Hedef klasör";
    let result = transaction(mode, folders, auto_close, None, &mut phase, &mut rep);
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
