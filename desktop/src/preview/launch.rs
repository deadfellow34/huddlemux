//! Starts the browser of the preview and ends it. It has no window and a folder of its
//! own, so it knows no logins, cookies or extensions of the user. The folder goes when the
//! browser ends. After a crash the next start takes it away.
use super::find::Found;
use huddlemux_core::system::{self, Lock};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const FOLDER: &str = "preview";
/// The browser writes here where it listens. A web page cannot get there. A program of this
/// computer can: whoever finds the port may ask the browser for the path.
const PLACE: &str = "DevToolsActivePort";
/// A cold start on a slow disk takes long.
const PATIENCE: Duration = Duration::from_secs(25);

/// What it is started with, besides its folder and the scale of the window.
const FLAGS: [&str; 26] = [
    "--headless=new",
    // The system picks a free port. The browser listens on this computer only.
    "--remote-debugging-port=0",
    "--remote-debugging-address=127.0.0.1",
    "--no-first-run",
    "--no-default-browser-check",
    // Started by an administrator, Edge would go on in another process.
    "--do-not-de-elevate",
    // It asks nobody for anything and talks to nobody by itself.
    "--deny-permission-prompts",
    "--disable-background-networking",
    "--disable-breakpad",
    "--disable-client-side-phishing-detection",
    "--disable-component-extensions-with-background-pages",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-domain-reliability",
    "--disable-extensions",
    "--disable-search-engine-choice-screen",
    "--disable-sync",
    "--metrics-recording-only",
    "--mute-audio",
    "--password-store=basic",
    "--use-mock-keychain",
    "--disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication,msEdgeSidebarV2,msEdgeUpdateLaunchServicesPreferredVersion",
    // Without a window it would think that nobody looks. The preview freezes it by itself.
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
    "--force-color-profile=srgb",
    "--hide-crash-restore-bubble",
];

/// A folder that lasts as long as its browser. The lock tells other windows that it is in use.
struct Profile {
    dir: PathBuf,
    lock: Option<Lock>,
}
impl Profile {
    fn new(base: &Path) -> Result<Self, String> {
        system::private(base).map_err(|e| e.to_string())?;
        for n in 0..100 {
            let name = format!("{}-{n}", std::process::id());
            let Ok(lock) = system::lock(&base.join(format!("{name}.lock")), false) else {
                continue;
            };
            let dir = base.join(name);
            clear(&dir);
            if !dir.exists() && system::private(&dir).is_ok() {
                return Ok(Self {
                    dir,
                    lock: Some(lock),
                });
            }
        }
        Err("no free folder".into())
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        clear(&self.dir);
        self.lock = None;
        if !self.dir.exists() {
            let _ = fs::remove_file(self.dir.with_extension("lock"));
        }
    }
}
/// Windows lets go of the files of a program only a moment after its end.
fn clear(dir: &Path) {
    for _ in 0..20 {
        match fs::remove_dir_all(dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(100))
            }
            _ => return,
        }
    }
}
fn base() -> Result<PathBuf, String> {
    Ok(system::own()?.join(FOLDER))
}
/// Takes away what windows left that are gone without a word.
pub fn sweep() {
    if let Ok(base) = base() {
        sweep_in(&base)
    }
}
fn sweep_in(base: &Path) {
    for entry in fs::read_dir(base).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|kind| kind != "lock") {
            continue;
        }
        // Somebody holds the lock of a folder that is in use.
        let Ok(lock) = system::lock(&path, false) else {
            continue;
        };
        let dir = path.with_extension("");
        // On Windows the browser has ended with its window. Elsewhere it is told to.
        if let Some((port, way)) = read_place(&dir)
            && let Ok((_, mut mouth)) = super::socket::connect(port, &way)
        {
            let _ = mouth.text(r#"{"id":1,"method":"Browser.close"}"#);
            std::thread::sleep(Duration::from_millis(300))
        }
        clear(&dir);
        drop(lock);
        if !dir.exists() {
            let _ = fs::remove_file(&path);
        }
    }
}
/// The port and the path, once the file is complete.
fn read_place(profile: &Path) -> Option<(u16, String)> {
    let text = fs::read_to_string(profile.join(PLACE)).ok()?;
    place(&text)
}
fn place(text: &str) -> Option<(u16, String)> {
    let (port, path) = text.split_once('\n')?;
    let port = port.trim().parse().ok().filter(|port| *port > 0)?;
    let path = path.trim();
    let id = path.strip_prefix("/devtools/browser/")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    (id.len() >= 32 && id.len() < 100 && id.chars().all(plain)).then(|| (port, path.to_owned()))
}

pub struct Browser {
    child: Child,
    pub port: u16,
    pub path: String,
    /// Ends all of its processes with ours, also when ours crashes.
    #[cfg(windows)]
    _job: Option<job::Job>,
    // Dropped last: the folder can go only when the program is gone.
    _profile: Profile,
}
impl Browser {
    /// `at`: another place for its folder, for tests.
    pub fn start(found: &Found, at: Option<&Path>, scale: f32) -> Result<Self, String> {
        let base = at.map_or_else(base, |at| Ok(at.to_owned()))?;
        let profile = Profile::new(&base)?;
        let mut order = Command::new(&found.exe);
        system::local(&mut order, &base);
        let mut folder = std::ffi::OsString::from("--user-data-dir=");
        folder.push(&profile.dir);
        let child = order
            .args(FLAGS)
            .arg(format!("--force-device-scale-factor={scale:.4}"))
            .arg(folder)
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let _job = job::Job::around(&child);
        #[cfg(windows)]
        if _job.is_none() {
            log::warn!("preview: the browser would outlive a crash of the window")
        }
        let mut browser = Self {
            child,
            port: 0,
            path: String::new(),
            #[cfg(windows)]
            _job,
            _profile: profile,
        };
        (browser.port, browser.path) = browser.listens()?;
        Ok(browser)
    }
    fn listens(&mut self) -> Result<(u16, String), String> {
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            if let Some(place) = read_place(&self._profile.dir) {
                return Ok(place);
            }
            if let Ok(Some(code)) = self.child.try_wait() {
                return Err(format!("it ended at once: {code}"));
            }
            std::thread::sleep(Duration::from_millis(25))
        }
        Err("it does not listen".into())
    }
    /// It was told to end. It gets a moment for that.
    pub fn end(mut self) {
        let end = Instant::now() + Duration::from_secs(2);
        while Instant::now() < end && matches!(self.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20))
        }
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        // Nothing happens to one that has ended already.
        let _ = self.child.kill();
        let _ = self.child.wait();
        #[cfg(windows)]
        drop(self._job.take())
    }
}

#[cfg(windows)]
mod job {
    use std::{
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::Child,
    };
    use windows::Win32::{
        Foundation::HANDLE,
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
    };

    /// Windows ends everything in it when the last handle is closed, and it closes ours
    /// also after a crash.
    pub struct Job(#[allow(dead_code)] OwnedHandle);
    impl Job {
        pub fn around(child: &Child) -> Option<Self> {
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: no name and no attributes; the new handle is owned here alone. The limits
            // live through the call, and the size is theirs.
            unsafe {
                let job = CreateJobObjectW(None, None).ok()?;
                let own = Self(OwnedHandle::from_raw_handle(job.0));
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    size_of_val(&limits) as u32,
                )
                .ok()?;
                AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())).ok()?;
                Some(own)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_where_it_listens() {
        let id = "4d1f9a37-1c2b-4c55-9d1a-7e61f1a2b3c4";
        let text = format!("50123\n/devtools/browser/{id}");
        assert_eq!(
            place(&text),
            Some((50123, format!("/devtools/browser/{id}")))
        );
        for text in [
            "50123",
            "50123\n",
            "0\n/devtools/browser/4d1f9a37-1c2b-4c55-9d1a-7e61f1a2b3c4",
            "50123\n/devtools/browser/kisa",
            "50123\n/devtools/browser/4d1f9a37-1c2b-4c55-9d1a-7e61f1a2b3c4 HTTP/1.1\r\nX: y",
            "x\n/devtools/browser/4d1f9a37-1c2b-4c55-9d1a-7e61f1a2b3c4",
        ] {
            assert_eq!(place(text), None, "{text}");
        }
    }

    #[test]
    fn a_folder_in_use_stays_and_a_left_one_goes() {
        let base = tempfile::tempdir().unwrap();
        let used = Profile::new(base.path()).unwrap();
        let left = base.path().join("999999-0");
        fs::create_dir_all(left.join("Default")).unwrap();
        fs::write(base.path().join("999999-0.lock"), "").unwrap();
        fs::write(base.path().join("other.txt"), "x").unwrap();
        sweep_in(base.path());
        assert!(used.dir.is_dir() && !left.exists());
        assert!(!base.path().join("999999-0.lock").exists());
        assert!(base.path().join("other.txt").exists());
        let dir = used.dir.clone();
        drop(used);
        assert!(!dir.exists() && !dir.with_extension("lock").exists());
    }

    #[test]
    fn it_never_uses_what_belongs_to_the_user() {
        assert!(FLAGS.contains(&"--remote-debugging-port=0"));
        assert!(FLAGS.contains(&"--remote-debugging-address=127.0.0.1"));
        let bad = [
            "--no-sandbox",
            "--remote-allow-origins",
            "--disable-web-security",
            "--profile",
        ];
        assert!(
            FLAGS
                .iter()
                .all(|flag| bad.iter().all(|bad| !flag.starts_with(bad)))
        );
    }
}
