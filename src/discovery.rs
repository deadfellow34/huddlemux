//! File-only discovery. Scanning never evaluates shell wrappers or invokes providers.
use crate::{
    json,
    model::{Provider, home},
    system,
};
use std::{
    collections::HashSet,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Native,
    Node(PathBuf),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub exe: PathBuf,
    pub source: &'static str,
    pub entry: Entry,
    target: PathBuf,
    helpers: Vec<PathBuf>,
}
impl LaunchSpec {
    #[cfg(all(test, unix))]
    pub(crate) fn given(exe: &Path) -> Self {
        Self {
            exe: exe.into(),
            source: "manual",
            entry: Entry::Native,
            target: exe.canonicalize().unwrap(),
            helpers: Vec::new(),
        }
    }
    pub fn command(&self, cwd: &Path) -> Result<Command, String> {
        if check(&self.exe, cwd, self.source)? != self.target {
            return Err("Program hedefi değişti. Yeniden tara.".into());
        }
        let mut cmd = Command::new(&self.exe);
        system::local(&mut cmd, cwd);
        if let Entry::Node(script) = &self.entry {
            if !script.is_file() || script.canonicalize().ok().as_ref() != Some(script) {
                return Err("Paket girişi değişti.".into());
            }
            cmd.env_remove("NODE_OPTIONS")
                .env_remove("NODE_PATH")
                .arg(script);
        }
        if !self.helpers.is_empty() {
            let mut path = self.helpers.clone();
            if path.iter().any(|d| {
                d.is_symlink()
                    || !d
                        .canonicalize()
                        .is_ok_and(|p| local(&p) && trusted(&p, cwd))
            }) {
                return Err("Yardımcı program dizini değişti.".into());
            }
            path.extend(
                env::split_paths(&env::var_os("PATH").unwrap_or_default())
                    .filter(|p| p.is_absolute()),
            );
            cmd.env(
                "PATH",
                env::join_paths(path).map_err(|_| "Yardımcı program yolu geçersiz.")?,
            );
        }
        Ok(cmd)
    }
}
#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub source: &'static str,
    pub reason: &'static str,
}
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub selected: Option<LaunchSpec>,
    pub candidates: Vec<Candidate>,
    pub stale: bool,
}
impl Report {
    pub fn message(&self, p: Provider) -> String {
        if self.candidates.iter().any(|c| c.reason == "wrapper") {
            return format!(
                "{} başlatıcısı bulundu, hedef doğrulanamadı. Resmî kurulumu veya Program seç’i kullan.",
                p.bin()
            );
        }
        format!(
            "Program bulunamadı. {} kur veya Bağlantılar bölümünden programı seç.",
            p.bin()
        )
    }
    pub fn json(&self, p: Provider) -> String {
        let mut seen = HashSet::new();
        let rows = self
            .candidates
            .iter()
            .filter(|c| seen.insert((c.source, c.reason)))
            .map(|c| {
                format!(
                    r#"{{"source":"{}","reason":"{}","valid":{}}}"#,
                    c.source,
                    c.reason,
                    c.reason == "ok"
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"provider":"{}","found":{},"stale":{},"candidates":[{}]}}"#,
            p.bin(),
            self.selected.is_some(),
            self.stale,
            rows
        )
    }
}
fn local(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(path.components().next(),Some(Component::Prefix(c)) if matches!(c.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    !path.to_string_lossy().starts_with("//")
}
fn trusted(path: &Path, cwd: &Path) -> bool {
    let Ok(project) = cwd.canonicalize() else {
        return cwd.as_os_str().is_empty();
    };
    if project.parent().is_none() || !path.starts_with(&project) {
        return true;
    }
    let Some(root) = home().and_then(|h| Path::new(&h).canonicalize().ok()) else {
        return false;
    };
    project == root
        && (path.parent() == Some(root.as_path())
            || [
                ".local/bin",
                ".local/share/claude",
                ".cargo/bin",
                ".opencode/bin",
                "bin",
                ".nvm/versions/node",
                ".volta",
                ".npm-global",
                ".codex/packages",
                "AppData/Local",
                "AppData/Roaming/npm",
                ".bun/bin",
                "scoop",
            ]
            .iter()
            .any(|p| path.starts_with(root.join(p))))
}
fn check(path: &Path, cwd: &Path, source: &str) -> Result<PathBuf, &'static str> {
    if !local(path) {
        return Err("not_local");
    }
    if source != "manual" && !trusted(path, cwd) {
        return Err("project");
    }
    if !system::valid(path) {
        return Err(if path.is_symlink() {
            "broken_link"
        } else {
            "missing_or_not_executable"
        });
    }
    let target = path.canonicalize().map_err(|_| "unreadable")?;
    if !local(&target) {
        return Err("not_local");
    }
    if source != "manual" && !trusted(&target, cwd) {
        return Err("project");
    }
    #[cfg(windows)]
    if !native_exe(&target) {
        return Err("architecture_or_format");
    }
    Ok(target)
}
#[cfg(windows)]
pub(crate) fn native_exe(path: &Path) -> bool {
    use std::io::{Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut head = [0; 64];
    if file.read_exact(&mut head).is_err() || &head[0..2] != b"MZ" {
        return false;
    }
    let offset = u32::from_le_bytes(head[60..64].try_into().unwrap());
    if offset > 1024 * 1024
        || file.seek(SeekFrom::Start(offset as u64)).is_err()
        || file.read_exact(&mut head).is_err()
        || &head[..4] != b"PE\0\0"
    {
        return false;
    }
    let machine = u16::from_le_bytes([head[4], head[5]]);
    machine == 0x8664 || (cfg!(target_arch = "aarch64") && machine == 0xaa64)
}
#[cfg(windows)]
fn registry_paths() -> Vec<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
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
    let mut dirs = Vec::new();
    for (hive, sub) in [
        (0x80000001u32, "Environment"),
        (
            0x80000002u32,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
    ] {
        let sub: Vec<_> = sub.encode_utf16().chain([0]).collect();
        let mut buf = vec![0u16; 32768];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: both input strings are NUL-terminated. RegGetValueW receives
        // capacity in bytes and expands REG_EXPAND_SZ in the supplied buffer.
        let status = unsafe {
            RegGetValueW(
                hive as i32 as isize,
                sub.as_ptr(),
                [80, 97, 116, 104, 0].as_ptr(),
                6,
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                &mut size,
            )
        };
        if status == 0 {
            let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            dirs.extend(env::split_paths(&OsString::from_wide(&buf[..n])));
        }
    }
    dirs
}
pub fn dirs() -> Vec<(PathBuf, &'static str)> {
    let mut all = Vec::new();
    #[cfg(windows)]
    all.extend(registry_paths().into_iter().map(|p| (p, "registry")));
    all.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()).map(|p| (p, "PATH")));
    let mut roots = home().map(PathBuf::from).into_iter().collect::<Vec<_>>();
    #[cfg(windows)]
    roots.extend(env::var_os("USERPROFILE").map(PathBuf::from));
    for root in roots.drain(..) {
        for dir in [
            ".local/bin",
            ".opencode/bin",
            ".cargo/bin",
            "bin",
            ".bun/bin",
            "scoop/shims",
            "AppData/Roaming/npm",
            ".codex/packages/standalone/current/bin",
            ".volta/bin",
            ".npm-global/bin",
        ] {
            all.push((root.join(dir), "user"))
        }
        for dir in [
            root.join(".nvm/versions/node"),
            root.join(".volta/tools/image/node"),
        ] {
            if !local(&dir) || dir.is_symlink() {
                continue;
            }
            if let Ok(contents) = fs::read_dir(dir) {
                let mut versions: Vec<_> = contents
                    .take(32)
                    .flatten()
                    .map(|e| e.path().join("bin"))
                    .collect();
                versions.sort();
                all.extend(versions.into_iter().rev().map(|p| (p, "node-version")))
            }
        }
    }
    for (key, paths) in [
        ("CODEX_HOME", &["packages/standalone/current/bin"][..]),
        ("NPM_CONFIG_PREFIX", &["", "bin"]),
        ("VOLTA_HOME", &["bin"]),
    ] {
        if let Some(root) = env::var_os(key).map(PathBuf::from) {
            for part in paths {
                all.push((root.join(part), "config"))
            }
        }
    }
    #[cfg(windows)]
    for (key, paths) in [
        (
            "LOCALAPPDATA",
            &[
                "Programs/OpenAI/Codex/bin",
                "OpenAI/Codex/bin",
                "agy/bin",
                "Microsoft/WinGet/Links",
                "pnpm",
                "Programs/codex",
            ][..],
        ),
        ("APPDATA", &["npm"]),
        ("ProgramFiles", &["nodejs", "Tailscale"]),
    ] {
        if let Some(root) = env::var_os(key).map(PathBuf::from) {
            for part in paths {
                all.push((root.join(part), "windows"))
            }
        }
    }
    #[cfg(unix)]
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        all.push((dir.into(), "system"))
    }
    let mut seen = HashSet::new();
    all.retain(|(d, _)| {
        local(d)
            && seen.insert(if cfg!(windows) {
                d.to_string_lossy().to_lowercase()
            } else {
                d.to_string_lossy().into_owned()
            })
    });
    all.truncate(256);
    all
}

fn manifest(dir: &Path, name: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(dir.join("package.json"))
        .ok()?
        .take(128 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    let value = json::parse(&bytes)?;
    if value["name"].text() != name || value["version"].text().is_empty() {
        return None;
    }
    Some(bytes)
}
fn package(p: Provider) -> Option<(&'static str, &'static str)> {
    match p {
        Provider::Codex => Some(("@openai/codex", "bin/codex.js")),
        Provider::Claude => Some(("@anthropic-ai/claude-code", "cli.js")),
        _ => None,
    }
}
fn node_spec(
    p: Provider,
    dir: &Path,
    dirs: &[(PathBuf, &'static str)],
    cwd: &Path,
) -> Option<LaunchSpec> {
    let (name, entry) = package(p)?;
    let modules = if cfg!(windows) {
        dir.join("node_modules")
    } else {
        dir.parent()?.join("lib/node_modules")
    };
    let root = modules.join(name);
    if !root.is_dir() || root.is_symlink() {
        return None;
    }
    let bytes = manifest(&root, name)?;
    let meta = json::parse(&bytes)?;
    let declared = meta["bin"][p.bin()].text();
    let bin = declared.strip_prefix("./").unwrap_or(declared);
    if bin != entry {
        return None;
    }
    let script = root.join(entry).canonicalize().ok()?;
    if !script.starts_with(root.canonicalize().ok()?) || !local(&script) || !trusted(&script, cwd) {
        return None;
    }
    let node = format!("node{}", env::consts::EXE_SUFFIX);
    let target = std::iter::once(dir)
        .chain(dirs.iter().map(|(p, _)| p.as_path()))
        .find_map(|dir| check(&dir.join(&node), cwd, "npm").ok())?;
    Some(LaunchSpec {
        exe: target.clone(),
        target,
        entry: Entry::Node(script),
        source: "npm-js",
        helpers: vec![],
    })
}
pub fn discover(p: Provider, cwd: &Path) -> Report {
    let mut report = Report::default();
    let dirs = dirs();
    let mut push = |path: PathBuf, source: &'static str| {
        let result = check(&path, cwd, source);
        let reason = match result {
            Ok(target) => {
                if report.selected.is_none() {
                    let mut helpers = Vec::new();
                    if source == "npm-native"
                        && let Some(base) = target.parent().and_then(Path::parent)
                    {
                        for d in ["path", "bin"] {
                            let dir = base.join(d);
                            if dir.is_dir() && !dir.is_symlink() && trusted(&dir, cwd) {
                                helpers.push(dir)
                            }
                        }
                    }
                    report.selected = Some(LaunchSpec {
                        exe: path.clone(),
                        target,
                        entry: Entry::Native,
                        source,
                        helpers,
                    });
                }
                "ok"
            }
            Err(e) => {
                if source == "manual" {
                    report.stale = true
                }
                e
            }
        };
        report.candidates.push(Candidate {
            path,
            source,
            reason,
        });
    };
    if let Ok(base) = system::own()
        && let Ok(v) = fs::read_to_string(base.join("programs").join(p.bin()))
    {
        push(v.into(), "manual");
    }
    for (dir, source) in &dirs {
        let path = dir.join(format!("{}{}", p.bin(), env::consts::EXE_SUFFIX));
        #[cfg(unix)]
        if path.is_symlink()
            && path
                .canonicalize()
                .is_ok_and(|p| p.extension().is_some_and(|s| s == "js"))
        {
            continue;
        }
        push(path, source);
        #[cfg(windows)]
        if p == Provider::Codex {
            for path in system::npm_codex(dir, cfg!(target_arch = "aarch64")) {
                let Some(root) = path.ancestors().nth(4) else {
                    continue;
                };
                if !path.is_file() {
                    continue;
                }
                let name = if root.ends_with("codex") {
                    "@openai/codex"
                } else if cfg!(target_arch = "aarch64") {
                    "@openai/codex-win32-arm64"
                } else {
                    "@openai/codex-win32-x64"
                };
                if manifest(root, name).is_some()
                    && root
                        .canonicalize()
                        .ok()
                        .zip(path.canonicalize().ok())
                        .is_some_and(|(root, exe)| exe.starts_with(root))
                {
                    push(path, "npm-native")
                }
            }
        }
    }
    for (dir, source) in &dirs {
        if report.selected.is_none()
            && let Some(spec) = node_spec(p, dir, &dirs, cwd)
        {
            report.candidates.push(Candidate {
                path: spec.exe.clone(),
                source: spec.source,
                reason: "ok",
            });
            report.selected = Some(spec);
        }
        for suffix in ["cmd", "ps1"] {
            let path = dir.join(format!("{}.{suffix}", p.bin()));
            if path.is_file() {
                report.candidates.push(Candidate {
                    path,
                    source,
                    reason: "wrapper",
                })
            }
        }
    }
    report
}
/// Explicit local diagnostics only. Use the same trust check and bounded
/// subprocess as the provider version check. Never execute in the project.
pub fn cli_version(project: &Path) -> Option<String> {
    let cwd = PathBuf::from(home()?);
    let name = if cfg!(windows) {
        "huddlemux.exe"
    } else {
        "huddlemux"
    };
    let spec = dirs().into_iter().find_map(|(dir, source)| {
        let exe = dir.join(name);
        let target = check(&exe, &cwd, source).ok()?;
        if !project.as_os_str().is_empty()
            && (!trusted(&target, project) || !trusted(&exe, project))
        {
            return None;
        }
        Some(LaunchSpec {
            exe,
            source,
            entry: Entry::Native,
            target,
            helpers: vec![],
        })
    })?;
    let result = crate::acp::probe(&spec, &cwd, &["--version"]).ok()?;
    cli_banner(&result).map(str::to_owned)
}

fn cli_banner(raw: &str) -> Option<&str> {
    let v = raw.trim().strip_prefix("huddlemux ")?;
    (v.len() <= 48
        && v.as_bytes().first()?.is_ascii_digit()
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c)))
    .then_some(v)
}

#[test]
fn cli_version_requires_a_single_huddlemux_banner() {
    assert_eq!(cli_banner("huddlemux 0.22.0-rc.1\n"), Some("0.22.0-rc.1"));
    assert_eq!(cli_banner("another 1.2.3"), None);
    assert_eq!(cli_banner("huddlemux 1\nextra"), None);
}

pub fn resolve(p: Provider, cwd: &Path) -> Result<LaunchSpec, String> {
    let report = discover(p, cwd);
    report.selected.clone().ok_or_else(|| report.message(p))
}
