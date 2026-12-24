//! Which shell runs a line, chosen by the user from those that this computer has. The
//! choice stands in a file of Ortak: the window, the terminal and whoever is connected over
//! SSH use the same. The file holds a name from the lists below and never a path, so nobody
//! who writes it can bring a program of their own.
use crate::{
    jobs::starts,
    json::{self, quote},
    system,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::RwLock,
};

/// What a host says about itself that lets one choose, and the name of the request.
pub const FEATURE: &str = "shell";
const FILE: &str = "shell";
/// The key in the file and the name for people. The first one that is there is not the
/// usual one: without a choice everything stays as it was.
const WINDOWS: [(&str, &str); 5] = [
    ("pwsh", "PowerShell 7"),
    ("powershell", "Windows PowerShell"),
    ("cmd", "Komut İstemi"),
    ("bash", "Git Bash"),
    ("wsl", "WSL"),
];
const UNIX: [(&str, &str); 4] = [
    ("zsh", "zsh"),
    ("bash", "bash"),
    ("fish", "fish"),
    ("sh", "sh"),
];

/// A shell that is here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    pub id: &'static str,
    pub name: &'static str,
    pub exe: PathBuf,
}
fn known(windows: bool) -> &'static [(&'static str, &'static str)] {
    if windows { &WINDOWS } else { &UNIX }
}
/// The places where a shell of Windows can be. `var` reads the environment.
fn places(id: &str, var: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    let path = var("PATH").unwrap_or_default();
    let path: Vec<_> = env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .collect();
    let system = var("SystemRoot").map(|root| root.join("System32"));
    let programs = ["ProgramFiles", "ProgramW6432"].into_iter().filter_map(var);
    let in_system = |rest: &str| system.iter().map(|dir| dir.join(rest)).collect::<Vec<_>>();
    match id {
        "pwsh" => {
            let own = programs.map(|dir| dir.join("PowerShell/7/pwsh.exe"));
            path.iter().map(|d| d.join("pwsh.exe")).chain(own).collect()
        }
        "powershell" => in_system("WindowsPowerShell/v1.0/powershell.exe"),
        "cmd" => in_system("cmd.exe"),
        "wsl" => in_system("wsl.exe"),
        // The one in System32 is WSL and not Git.
        "bash" => {
            let own = programs.map(|dir| dir.join("Git/bin/bash.exe"));
            let mine = var("LOCALAPPDATA").map(|dir| dir.join("Programs/Git/bin/bash.exe"));
            let beside = path.iter().filter(|dir| dir.join("git.exe").is_file());
            let beside = beside.filter_map(|dir| Some(dir.parent()?.join("bin/bash.exe")));
            own.chain(mine).chain(beside).collect()
        }
        _ => Vec::new(),
    }
}
#[cfg(windows)]
fn has_linux() -> bool {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            hkey: isize,
            subkey: *const u16,
            name: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut u16,
            bytes: *mut u32,
        ) -> i32;
    }
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Lxss");
    let name = wide("DefaultDistribution");
    // SAFETY: both names end with a zero, and nothing is asked for but whether it is there.
    let status = unsafe {
        RegGetValueW(
            0x80000001u32 as i32 as isize,
            key.as_ptr(),
            name.as_ptr(),
            2,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    status == 0
}
#[cfg(not(windows))]
fn has_linux() -> bool {
    false
}
fn find(id: &str) -> Option<PathBuf> {
    if !cfg!(windows) {
        let dirs = ["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"];
        let mut all = dirs.iter().map(|dir| Path::new(dir).join(id));
        return all.find(|p| starts(p, false));
    }
    // wsl.exe comes with Windows, a Linux in it does not.
    if id == "wsl" && !has_linux() {
        return None;
    }
    let var = |name: &str| env::var_os(name).map(PathBuf::from);
    places(id, &var).into_iter().find(|p| starts(p, true))
}
/// All that this computer has.
pub fn listed() -> Vec<Shell> {
    let known = known(cfg!(windows)).iter();
    let here = |&(id, name): &(&'static str, &'static str)| {
        let exe = find(id)?;
        Some(Shell { id, name, exe })
    };
    known.filter_map(here).collect()
}
#[cfg(not(test))]
fn own() -> Result<PathBuf, String> {
    system::own()
}
/// Tests see and change nothing of the user.
#[cfg(test)]
fn own() -> Result<PathBuf, String> {
    let home = tests::HOME.with(|home| home.borrow().clone());
    home.ok_or_else(|| "Bu testte seçim yok.".into())
}
fn kept() -> Option<&'static (&'static str, &'static str)> {
    let text = fs::read_to_string(own().ok()?.join(FILE)).ok()?;
    let known = known(cfg!(windows));
    known.iter().find(|(id, _)| *id == text.trim())
}
/// The shell that was chosen, as long as it is here.
pub fn chosen() -> Option<Shell> {
    let &(id, name) = kept()?;
    let exe = find(id)?;
    Some(Shell { id, name, exe })
}
/// What a view needs in every frame, without a look at the disk.
static NOW: RwLock<Option<&'static str>> = RwLock::new(None);
/// Looks which one counts. For the start and after a choice.
pub fn look() -> Option<&'static str> {
    let now = chosen().map(|shell| shell.id);
    if let Ok(mut kept) = NOW.write() {
        *kept = now
    }
    now
}
/// The key of the chosen one as of the last look.
pub fn now() -> Option<&'static str> {
    NOW.read().ok().and_then(|now| *now)
}
/// Keeps a choice. An empty name takes it back.
pub fn choose(id: &str) -> Result<(), String> {
    if !id.is_empty() && find_known(id).is_none() {
        return Err("Bu kabuk bu bilgisayarda bulunamadı.".into());
    }
    let dir = own()?;
    system::private(&dir)
        .and_then(|()| system::atomic(&dir.join(FILE), id.as_bytes()))
        .map_err(|e| format!("Kabuk seçimi kaydedilemedi. {e}"))?;
    look();
    Ok(())
}
fn find_known(id: &str) -> Option<PathBuf> {
    known(cfg!(windows))
        .iter()
        .find(|(known, _)| *known == id)?;
    find(id)
}
/// What a window over SSH is told.
pub(crate) fn told() -> String {
    let all = listed().into_iter();
    let all = all.map(|s| format!("[{},{}]", quote(s.id), quote(s.name)));
    format!(
        r#"{{"now":{},"all":[{}]}}"#,
        quote(chosen().map_or("", |shell| shell.id)),
        all.collect::<Vec<_>>().join(",")
    )
}
/// A request of such a window: with "set" it chooses one here.
pub(crate) fn answer(v: &json::Value<'_>) -> Result<String, String> {
    if v["set"].exists() {
        choose(v["set"].text())?
    }
    Ok(told())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;
    thread_local! {
        pub static HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }
    #[cfg(unix)]
    pub(crate) fn at(name: &str, does: impl FnOnce()) {
        let dir = env::temp_dir().join(format!("ortak-shell-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        HOME.set(Some(dir.clone()));
        does();
        HOME.set(None);
        fs::remove_dir_all(dir).unwrap()
    }
    #[cfg(unix)]
    #[test]
    fn a_choice_is_kept_and_a_file_brings_no_program() {
        at("keep", || {
            assert_eq!(chosen(), None);
            assert!(listed().iter().any(|s| s.id == "sh"));
            choose("sh").unwrap();
            assert_eq!(chosen().unwrap().exe, Path::new("/bin/sh"));
            for wrong in ["/tmp/kötü", "../sh", "powershell", "SH", "sh -c x"] {
                assert!(choose(wrong).is_err(), "{wrong}");
                fs::write(own().unwrap().join(FILE), wrong).unwrap();
                assert_eq!(chosen(), None, "{wrong}");
            }
            choose("").unwrap();
            assert_eq!(chosen(), None);
            let told = answer(&json::parse(br#"{"op":"shell","set":"sh"}"#).unwrap()).unwrap();
            assert!(told.starts_with(r#"{"now":"sh","all":["#) && told.contains(r#"["sh","sh"]"#));
        })
    }
    #[test]
    fn shells_of_windows_are_looked_for_where_they_are_installed() {
        let root = env::temp_dir().join(format!("ortak-shells-{}", std::process::id()));
        let git = root.join("Araçlar/Git/cmd");
        fs::create_dir_all(&git).unwrap();
        fs::write(git.join("git.exe"), "").unwrap();
        let var = |name: &str| match name {
            "PATH" => Some(
                env::join_paths([root.join("bin"), git.clone()])
                    .unwrap()
                    .into(),
            ),
            "SystemRoot" => Some(root.join("Windows")),
            "ProgramFiles" => Some(root.join("Program Files")),
            _ => None,
        };
        let has = |id: &str, place: &str| places(id, &var).contains(&root.join(place));
        assert!(has("pwsh", "bin/pwsh.exe") && has("pwsh", "Program Files/PowerShell/7/pwsh.exe"));
        assert!(has("cmd", "Windows/System32/cmd.exe"));
        assert!(has("bash", "Program Files/Git/bin/bash.exe"));
        assert!(has("bash", "Araçlar/Git/bin/bash.exe"));
        assert!(
            !places("bash", &var)
                .iter()
                .any(|p| p.starts_with(root.join("Windows")))
        );
        assert!(places("zsh", &var).is_empty());
        fs::remove_dir_all(root).unwrap()
    }
}
