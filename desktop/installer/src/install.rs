use crate::menu;
use std::{
    fs,
    io::{self, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Both,
    Cli,
    Gui,
    Repair,
    Remove,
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
fn user_path(bin: &Path, remove: bool, drop_also: Option<&Path>) -> io::Result<()> {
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
        return Ok(());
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
    Ok(())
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
/// Replaces an older Ortak installation cleanly without touching `~/.ortak`.
fn retire_legacy(root: &Path, desktop: &Path, use_cli: bool, use_gui: bool) {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if use_cli {
        let old_cli = root.join(r"Ortak CLI\bin\ortak.exe");
        let _ = fs::remove_file(&old_cli);
        if let Some(dir) = old_cli.parent() {
            let _ = fs::remove_dir(dir);
            if let Some(parent) = dir.parent() {
                let _ = fs::remove_dir(parent);
            }
        }
    }
    if use_gui {
        let old_gui = root.join(r"Ortak Desktop\ortak-desktop.exe");
        let _ = fs::remove_file(&old_gui);
        if let Some(dir) = old_gui.parent() {
            let _ = fs::remove_dir(dir);
        }
        if let Ok(programs) = folder(&FOLDERID_Programs) {
            let _ = fs::remove_file(programs.join("Ortak Desktop.lnk"));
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
            let _ = run.set_value(STARTUP_NAME, &line);
            let _ = run.delete_value(LEGACY_STARTUP_NAME);
            if let Ok(said) = user.open_subkey_with_flags(STARTUP_KEYS[1], KEY_SET_VALUE) {
                let _ = said.delete_value(LEGACY_STARTUP_NAME);
            }
        }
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
    ) -> io::Result<Self> {
        let dir = dest.parent().unwrap();
        fs::create_dir_all(dir)?;
        if dest.is_symlink() || dir.is_symlink() {
            return Err(io::Error::other("link"));
        }
        let prev = if dest.try_exists()? {
            let _guard = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(&dest)?;
            drop(_guard);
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
    fn rollback(&mut self) {
        if self.placed && fs::read(&self.dest).ok() == self.bytes {
            let _ = fs::remove_file(&self.dest);
        }
        if self.moved && !self.dest.exists() {
            let _ = fs::rename(&self.backup, &self.dest);
        }
    }
}
impl Drop for Change {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.stage);
    }
}
/// `folders`: the menu of a folder offers Huddlemux.
fn transaction(mode: Mode, folders: bool, phase: &mut &'static str) -> io::Result<()> {
    let root = root()?;
    fs::create_dir_all(&root)?;
    let bin = root.join(r"Huddlemux CLI\bin");
    let legacy_bin = root.join(r"Ortak CLI\bin");
    let cli = bin.join("huddlemux.exe");
    let hmux = bin.join("hmux.exe");
    let ortak = bin.join("ortak.exe");
    let desktop = gui(&root);
    let link = folder(&FOLDERID_Programs)?.join("Huddlemux Desktop.lnk");
    let remove = mode == Mode::Remove;
    let use_cli = mode != Mode::Gui && (mode != Mode::Repair || cli.exists() || !desktop.exists());
    let use_gui = mode != Mode::Cli && (mode != Mode::Repair || desktop.exists() || !cli.exists());
    *phase = "Boş alan ve yazma izni";
    let mut free = 0;
    // SAFETY: a live UTF-16 path and one valid output pointer.
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(root.as_path()), Some(&mut free), None, None)?;
    }
    if !remove && free < (CLI.len() + GUI.len() + 1024 * 1024) as u64 {
        return Err(io::Error::from_raw_os_error(112));
    }
    let mut changes = Vec::new();
    *phase = "CLI dosyası";
    if use_cli {
        changes.push(Change::prepare(cli.clone(), remove, Some(CLI), &desktop)?);
        changes.push(Change::prepare(hmux, remove, Some(CLI), &desktop)?);
        changes.push(Change::prepare(ortak, remove, Some(CLI), &desktop)?);
    }
    if use_gui {
        *phase = "Huddlemux Desktop dosyası";
        changes.push(Change::prepare(
            desktop.clone(),
            remove,
            Some(GUI),
            &desktop,
        )?);
        *phase = "Başlat menüsü kısayolu";
        changes.push(Change::prepare(link, remove, None, &desktop)?)
    }
    let result = (|| {
        *phase = "Dosyaları değiştirme";
        for file in &mut changes {
            file.apply()?
        }
        if use_cli {
            if !remove {
                *phase = "CLI sürüm kontrolü";
                let output = Command::new(&cli)
                    .arg("--version")
                    .creation_flags(0x08000000)
                    .output()?;
                let told = String::from_utf8_lossy(&output.stdout);
                // The commit behind the plus can be another one.
                let version = told.trim().split('+').next();
                if !output.status.success()
                    || version != Some(concat!("huddlemux ", env!("CARGO_PKG_VERSION")))
                {
                    return Err(io::Error::other("version"));
                }
            }
            *phase = "Kullanıcı PATH kaydı";
            user_path(&bin, remove, Some(&legacy_bin))?;
        }
        if use_gui && !remove {
            *phase = "Klasör menüsü";
            let user = RegKey::predef(HKEY_CURRENT_USER);
            menu::withdraw(&user);
            if folders {
                menu::offer(&user, &desktop)?
            }
        }
        Ok(())
    })();
    if result.is_err() {
        for f in changes.iter_mut().rev() {
            f.rollback()
        }
    } else {
        for f in changes {
            if f.moved {
                let _ = fs::remove_file(&f.backup);
            }
        }
        retire_legacy(&root, &desktop, use_cli, use_gui);
        if remove {
            forget_notifications();
            forget_startup();
            menu::withdraw(&RegKey::predef(HKEY_CURRENT_USER))
        }
    }
    result
}
pub fn run(mode: Mode, folders: bool) -> Result<String, String> {
    let mut phase = "Hedef klasör";
    let result = transaction(mode, folders, &mut phase);
    let code = result
        .as_ref()
        .err()
        .and_then(|e| e.raw_os_error())
        .unwrap_or(i32::from(result.is_err()));
    let record = format!("{mode:?} · {phase} · kod {code}\r\n");
    let log = folder(&FOLDERID_LocalAppData)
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
        .map_or("Günlük yazılamadı".into(), |p| p.display().to_string());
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
    let reason = match code {
        5 | 32 | 33 => {
            "Dosya açık veya yazma engellendi. Bütün Huddlemux pencerelerini ve çalışan görevleri kapat, Huddlemux saatin yanındaysa simgesinden de çık. Sonra yeniden dene. Klasör iznini kontrol et."
        }
        112 => "Yeterli disk alanı yok. Yer açıp yeniden dene.",
        _ => {
            "Paketi ve klasörün yazma iznini kontrol et. Huddlemux açıksa bütün pencerelerini kapat, saatin yanındaki simgesinden de çık ve yeniden dene."
        }
    };
    Err(format!("Kurulum durdu. {phase} · {code}\n{reason}\n{log}"))
}
