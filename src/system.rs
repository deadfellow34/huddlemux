//! Local executables, per-user private files, and OS-owned session locks.
use crate::{connection::Connection, model::Provider};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};
mod shared;
mod storage;
pub use shared::{hold, record, text};
pub(crate) use storage::cache as cache_dir;
pub use storage::enable_storage_migration;

pub fn own() -> Result<PathBuf, String> {
    storage::data()
}
pub fn private(path: &Path) -> io::Result<()> {
    let mut d = fs::DirBuilder::new();
    d.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        d.mode(0o700);
    }
    d.create(path)
}
fn options() -> OpenOptions {
    let mut o = OpenOptions::new();
    o.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o
}
/// The program that runs here, to start it a second time. On Linux an update takes its file
/// away from under it, and only the system still leads there. On a Mac the path leads to the
/// new version.
pub fn program() -> io::Result<PathBuf> {
    let path = env::current_exe()?;
    #[cfg(target_os = "linux")]
    if !path.exists() {
        return Ok("/proc/self/exe".into());
    }
    Ok(path)
}
pub const HELD: &str = "Oturum kilitli. Diğer Huddlemux penceresindeki konuşmayı kapat.";
/// A file that nobody else may use while this lives.
///
/// A program that another thread is starting has a copy of every open file for
/// a moment. As long as one is open the lock stays, so it is given back by name.
#[derive(Debug)]
pub struct Lock(File, u64);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
impl Lock {
    /// The chat it is for, as `takeover` names it.
    pub fn key(&self) -> u64 {
        self.1
    }
}
/// Who holds it may read and write the file.
impl std::ops::Deref for Lock {
    type Target = File;
    fn deref(&self) -> &File {
        &self.0
    }
}
pub fn lock(path: &Path, wait: bool) -> Result<Lock, String> {
    let f = options()
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| format!("Kilit açılamadı. {e}"))?;
    if wait {
        f.lock().map_err(|e| e.to_string())?
    } else {
        f.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => HELD.to_owned(),
            fs::TryLockError::Error(e) => format!("Kilit açılamadı. {e}"),
        })?
    }
    Ok(Lock(f, 0))
}
/// The same for somebody who cannot wait for ever, as the thread of a window: whoever holds it
/// for longer than this hangs.
pub fn lock_within(path: &Path, limit: Duration) -> Result<Lock, String> {
    let start = Instant::now();
    loop {
        match lock(path, false) {
            Err(e) if e == HELD && start.elapsed() < limit => {
                thread::sleep(Duration::from_millis(5))
            }
            other => return other,
        }
    }
}
pub fn session_lock(c: Connection, id: &str) -> Result<Lock, String> {
    session_lock_in(&own()?, c, id)
}
/// Whether Huddlemux has ever worked on this chat here. Its lock stays behind.
pub fn worked_on(c: Connection, id: &str) -> bool {
    let key = crate::takeover::key(c, id);
    let lock = |own: PathBuf| own.join("locks").join(format!("{key:016x}.lock"));
    own().is_ok_and(|own| lock(own).is_file())
}
/// The same for the data folder of a given home.
pub(crate) fn session_lock_in(own: &Path, c: Connection, id: &str) -> Result<Lock, String> {
    let dir = own.join("locks");
    private(&dir).map_err(|e| e.to_string())?;
    let key = crate::takeover::key(c, id);
    let mut lock = lock(&dir.join(format!("{key:016x}.lock")), false)?;
    lock.1 = key;
    Ok(lock)
}
/// Replaces a file of the user or of a project. It keeps its rights, a link goes on pointing
/// to the same file, and a new one is as open to others as the user has it.
pub fn overwrite(path: &Path, bytes: &[u8]) -> io::Result<()> {
    overwrite_if(path, bytes, &|| true)
}
/// The same, if it still is as somebody has seen it when the new one is ready.
pub(crate) fn overwrite_if(path: &Path, bytes: &[u8], same: &dyn Fn() -> bool) -> io::Result<()> {
    let real = match fs::symlink_metadata(path) {
        Ok(_) => path.canonicalize()?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(e) => return Err(e),
    };
    let rights = fs::metadata(&real).ok().map(|m| m.permissions());
    if rights.as_ref().is_some_and(fs::Permissions::readonly) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut name = real.file_name().unwrap_or_default().to_owned();
    let nth = crate::cache::hash((std::time::SystemTime::now(), std::process::id()));
    name.push(format!(".tmp-{nth:x}"));
    let tmp = real.with_file_name(name);
    let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        // Before it holds anything: the old one may be for nobody else to read.
        if let Some(rights) = rights {
            f.set_permissions(rights)?
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if !same() {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        fs::rename(&tmp, &real)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub fn atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension(format!(
        "tmp-{}-{:x}",
        std::process::id(),
        crate::cache::hash(std::time::SystemTime::now())
    ));
    let mut f = options().create_new(true).open(&tmp)?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
/// A file of ours that nobody can read any more is kept beside the new one: some of it may
/// still be saved by hand. An empty one has nothing to keep.
pub fn keep_damaged(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.iter().all(u8::is_ascii_whitespace) || crate::json::parse(bytes).is_some() {
        return Ok(());
    }
    let beside = path.with_extension(format!("damaged-{}", crate::time::now()));
    fs::copy(path, beside)
        .map(|_| ())
        .map_err(|e| format!("Bozuk dosya saklanamadı. {e}"))
}
pub fn valid(path: &Path) -> bool {
    if !path.is_absolute() || !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !path
            .metadata()
            .is_ok_and(|s| s.permissions().mode() & 0o111 != 0)
        {
            return false;
        }
    }
    #[cfg(windows)]
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    true
}
pub fn version(p: Provider, cwd: &Path) -> Result<String, String> {
    let path = crate::discovery::resolve(p, cwd)?;
    crate::acp::probe(&path, cwd, &["--version"]).map(|s| s.chars().take(100).collect())
}
pub fn choose(p: Provider, path: &Path) -> Result<(), String> {
    if !valid(path) {
        return Err(
            "Mutlak çalıştırılabilir program yolu seç. Windows’ta gerçek .exe gerekli.".into(),
        );
    }
    let dir = own()?.join("programs");
    private(&dir).map_err(|e| e.to_string())?;
    atomic(
        &dir.join(p.bin()),
        path.to_str().ok_or("Geçersiz program yolu.")?.as_bytes(),
    )
    .map_err(|e| e.to_string())
}
pub fn resolve(p: Provider, cwd: &Path) -> Result<PathBuf, String> {
    crate::discovery::resolve(p, cwd).map(|s| s.exe)
}
pub fn reset(p: Provider) -> Result<(), String> {
    let f = own()?.join("programs").join(p.bin());
    if f.exists() {
        fs::remove_file(f).map_err(|e| e.to_string())?
    }
    Ok(())
}
/// Replace an invalid manual override only on explicit repair.
pub fn repair(p: Provider, cwd: &Path) -> Result<PathBuf, String> {
    let r = crate::discovery::discover(p, cwd);
    let spec = r.selected.as_ref().ok_or_else(|| r.message(p))?;
    if r.stale && spec.entry == crate::discovery::Entry::Native {
        choose(p, &spec.exe)?
    }
    Ok(spec.exe.clone())
}
/// Where npm puts the program of Claude Code on Windows: into the package that is named in
/// `claude.cmd`, or into the one for this processor when its setup did not run.
pub(crate) fn npm_claude(prefix: &Path, arm: bool) -> Vec<PathBuf> {
    let modules = prefix.join("node_modules");
    let package = modules.join("@anthropic-ai/claude-code");
    let arch = if arm { "arm64" } else { "x64" };
    let native = format!("@anthropic-ai/claude-code-win32-{arch}/claude.exe");
    vec![
        package.join("bin/claude.exe"),
        package.join("node_modules").join(&native),
        modules.join(native),
    ]
}
pub(crate) fn npm_codex(prefix: &Path, arm: bool) -> Vec<PathBuf> {
    let (arch, triple) = if arm {
        ("arm64", "aarch64-pc-windows-msvc")
    } else {
        ("x64", "x86_64-pc-windows-msvc")
    };
    let modules = prefix.join("node_modules");
    let package = modules.join("@openai/codex");
    let native = format!("@openai/codex-win32-{arch}");
    [
        package.join("node_modules").join(&native),
        modules.join(native),
        package,
    ]
    .into_iter()
    .flat_map(|p| {
        let vendor = p.join("vendor").join(triple);
        [vendor.join("bin/codex.exe"), vendor.join("codex/codex.exe")]
    })
    .collect()
}

pub fn background(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}
pub fn local(cmd: &mut Command, cwd: &Path) {
    background(cmd).current_dir(cwd).env("PWD", cwd);
    crate::accounts::leave(cmd);
    for (name, _) in env::vars_os() {
        let n = name.to_string_lossy().to_ascii_uppercase();
        if n.ends_with("_API_KEY")
            || matches!(
                n.as_str(),
                "ANTHROPIC_AUTH_TOKEN"
                    | "GOOGLE_APPLICATION_CREDENTIALS"
                    | "GOOGLE_GENAI_USE_VERTEXAI"
                    | "AWS_SECRET_ACCESS_KEY"
                    | "AZURE_OPENAI_KEY"
                    | "OPENAI_BASE_URL"
                    | "ANTHROPIC_BASE_URL"
                    | "GEMINI_API_KEY"
                    | "GOOGLE_API_KEY"
            )
        {
            cmd.env_remove(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_is_given_back_although_a_starting_program_has_a_copy() {
        let path = env::temp_dir().join(format!("ortak-lock-{}", std::process::id()));
        let held = lock(&path, false).unwrap();
        assert!(lock(&path, false).is_err());
        let copy = held.0.try_clone().unwrap();
        drop(held);
        let next = lock(&path, false);
        drop(copy);
        assert!(next.is_ok());
        // Closing the copy does not take the new lock away.
        assert!(lock(&path, false).is_err());
        drop(next);
        fs::remove_file(path).unwrap()
    }
    #[test]
    fn whoever_cannot_wait_for_ever_gives_up_on_a_lock_after_a_while() {
        let path = env::temp_dir().join(format!("ortak-within-{}", std::process::id()));
        let held = lock(&path, false).unwrap();
        let limit = Duration::from_millis(60);
        let start = Instant::now();
        assert_eq!(lock_within(&path, limit).unwrap_err(), HELD);
        assert!(start.elapsed() >= limit);
        let later = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            drop(held)
        });
        assert!(lock_within(&path, Duration::from_secs(20)).is_ok());
        later.join().unwrap();
        fs::remove_file(path).unwrap()
    }
    #[cfg(windows)]
    #[test]
    fn windows_repairs_missing_choice_and_preserves_manual_override() {
        use std::process::Command;
        const KEY: &str = "ORTAK_WINDOWS_DISCOVERY_FIXTURE";
        if let Some(dir) = env::var_os(KEY) {
            let root = PathBuf::from(dir);
            let cwd = root.join("project");
            let npm = root.join("Türkçe Npm");
            let file = npm_codex(&npm, cfg!(target_arch = "aarch64")).remove(0);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::create_dir_all(&cwd).unwrap();
            fs::copy(env::current_exe().unwrap(), &file).unwrap();
            let name = if cfg!(target_arch = "aarch64") {
                "@openai/codex-win32-arm64"
            } else {
                "@openai/codex-win32-x64"
            };
            fs::write(
                file.ancestors().nth(4).unwrap().join("package.json"),
                format!(r#"{{"name":"{name}","version":"1.0"}}"#),
            )
            .unwrap();
            fs::write(npm.join("codex.cmd"), "exit 42").unwrap();
            fs::copy(&file, cwd.join("codex.exe")).unwrap();
            let agy = root.join("local/agy/bin/agy.exe");
            fs::create_dir_all(agy.parent().unwrap()).unwrap();
            fs::copy(&file, &agy).unwrap();
            let profile = crate::connection::Profile::Antigravity;
            assert_eq!(resolve(Provider::Acp(profile), &cwd).unwrap(), agy);
            let package = npm.join("node_modules/@anthropic-ai/claude-code");
            let claude = package.join("bin").join("claude.exe");
            fs::create_dir_all(claude.parent().unwrap()).unwrap();
            fs::copy(&file, &claude).unwrap();
            let name = r#"{"name":"@anthropic-ai/claude-code","version":"1.0"}"#;
            fs::write(package.join("package.json"), name).unwrap();
            fs::write(npm.join("claude.cmd"), "exit 42").unwrap();
            let found = resolve(Provider::Claude, &cwd).unwrap();
            assert!(found.ends_with("bin/claude.exe") && found.starts_with(&npm));
            let claude = root.join(".local/bin/claude.exe");
            fs::create_dir_all(claude.parent().unwrap()).unwrap();
            fs::copy(&file, &claude).unwrap();
            assert_eq!(resolve(Provider::Claude, &cwd).unwrap(), claude);
            let alt = root.join("bad.exe");
            fs::write(&alt, b"MZbad header").unwrap();
            assert!(!crate::discovery::native_exe(&alt));
            let custom = root.join("elle seçilen.exe");
            fs::copy(&file, &custom).unwrap();
            choose(Provider::Codex, &custom).unwrap();
            assert_eq!(repair(Provider::Codex, &cwd).unwrap(), custom);
            fs::remove_file(&custom).unwrap();
            assert_eq!(repair(Provider::Codex, &cwd).unwrap(), file);
            assert_eq!(resolve(Provider::Codex, &cwd).unwrap(), file);
            return;
        }
        let root = env::temp_dir().join(format!("ortak-discover-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "system::tests::windows_repairs_missing_choice_and_preserves_manual_override",
            ])
            .env_remove("HOME")
            .env_remove("CODEX_HOME")
            .env(KEY, &root)
            .env("USERPROFILE", &root)
            .env("ORTAK_HOME", root.join(".ortak"))
            .env("PATH", root.join("project"))
            .env("APPDATA", root.join("data"))
            .env("LOCALAPPDATA", root.join("local"))
            .env("NPM_CONFIG_PREFIX", root.join("Türkçe Npm"))
            .status()
            .unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(status.success())
    }
    #[test]
    fn claude_npm_native_layouts() {
        assert_eq!(
            npm_claude(Path::new("npm"), false),
            [
                "npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
                "npm/node_modules/@anthropic-ai/claude-code/node_modules/@anthropic-ai/claude-code-win32-x64/claude.exe",
                "npm/node_modules/@anthropic-ai/claude-code-win32-x64/claude.exe",
            ]
            .map(PathBuf::from)
        );
    }
    #[test]
    fn codex_npm_native_layouts() {
        let roots = npm_codex(Path::new("npm"), false);
        assert!(roots.contains(&PathBuf::from("npm/node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe")));
        assert!(roots.contains(&PathBuf::from(
            "npm/node_modules/@openai/codex/vendor/x86_64-pc-windows-msvc/codex/codex.exe"
        )));
        assert!(
            npm_codex(Path::new("npm"), true)
                .iter()
                .all(|p| p.ends_with("codex.exe") && p.to_string_lossy().contains("aarch64"))
        );
    }
}
