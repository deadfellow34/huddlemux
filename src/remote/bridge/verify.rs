//! Keep the SSH request loop responsive during a build. Jobs belong to this
//! connection and project. Polls only collect a result and never start a command.
use super::{HashMap, Path, PathBuf, quote, random_code, roads::Work};
use crate::{
    intelligence::{bench, record_build_sample},
    jobs::wait::{self, Cut, Ended},
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// Hooks and comparisons run beside the requests as well, and `verify_stop` ends one.
pub const FEATURE: &str = "background-checks-v1";

type Outcome = Result<String, String>;
type Stop = mpsc::Receiver<()>;

struct Pending {
    last: Instant,
    work: thread::JoinHandle<()>,
    cancel: mpsc::Sender<()>,
    result: mpsc::Receiver<Outcome>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        // Revoke and disconnect must reap the process tree before returning.
        // The worker closes the cancel receiver before publishing any result.
        if self.cancel.send(()).is_ok() {
            let _ = self.result.recv();
        }
    }
}

impl Pending {
    /// `after` keeps what only this computer wants to know. Its lock must not delay the end of
    /// a check or the collection of its result.
    fn spawn<T: 'static>(
        work: impl FnOnce(&Stop) -> (Outcome, T) + Send + 'static,
        after: impl FnOnce(T) + Send + 'static,
    ) -> Result<Self, String> {
        let (cancel, stop) = mpsc::channel();
        let (tx, result) = mpsc::channel();
        let work = thread::Builder::new()
            .spawn(move || {
                let (outcome, rest) = work(&stop);
                drop(stop);
                let _ = tx.send(outcome);
                after(rest)
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            last: Instant::now(),
            work,
            cancel,
            result,
        })
    }
    fn check(dir: PathBuf, command: String) -> Result<Self, String> {
        let place = dir.clone();
        let line = command.clone();
        Self::spawn(
            move |stop| told(wait::run(&place, &line, Some(stop), wait::LONGEST)),
            move |sample| keep(&dir, &command, sample),
        )
    }
}
/// The answer, and how long the command took if it came to its end.
fn told(end: Result<Ended, Cut>) -> (Outcome, Option<(u64, bool)>) {
    match end {
        Ok(end) => {
            let sample = (end.took.as_millis() as u64, end.status.success());
            (Ok(end.encode()), Some(sample))
        }
        Err(Cut::Stopped) => (Err("Doğrulama durduruldu.".into()), None),
        Err(Cut::Late) => (Err("Komut 15 dakikada bitmedi ve durduruldu.".into()), None),
        Err(Cut::Failed(why)) => (Err(why), None),
    }
}
fn keep(dir: &Path, command: &str, sample: Option<(u64, bool)>) {
    if let Some((ms, ok)) = sample {
        // Only the comparison with the next run lacks it. The check itself has its result.
        let _ = record_build_sample(dir, command, ms, ok);
    }
}

/// Passes a stop on to work that looks at a flag.
fn heed(stop: &Stop, work: Work) -> Outcome {
    let flag = AtomicBool::new(false);
    thread::scope(|all| {
        let work = all.spawn(|| work(&flag));
        while !work.is_finished() {
            let pause = stop.recv_timeout(Duration::from_millis(20));
            if !matches!(pause, Err(mpsc::RecvTimeoutError::Timeout)) {
                flag.store(true, Ordering::Relaxed);
                break;
            }
        }
        let failed = |_| Err("Doğrulama işlemi kapandı.".into());
        work.join().unwrap_or_else(failed)
    })
}

#[derive(Default)]
pub(super) struct Checks(HashMap<String, Pending>);

impl Checks {
    /// One of them is not over. A commit that is cut off is worse than one nobody waits for.
    pub(super) fn running(&self) -> bool {
        self.0.values().any(|check| !check.work.is_finished())
    }
    pub(super) fn revoke(&mut self) {
        self.0.clear();
    }

    pub(super) fn start(&mut self, dir: PathBuf, command: String) -> Outcome {
        self.begin(|| Pending::check(dir, command))
    }
    pub(super) fn compare(&mut self, dir: PathBuf, lines: [String; 2], rounds: u32) -> Outcome {
        self.begin(|| {
            let work = move |stop: &Stop| {
                let lines = lines.each_ref().map(String::as_str);
                (bench::run(&dir, lines, rounds, Some(stop)), ())
            };
            Pending::spawn(work, |()| ())
        })
    }
    /// A commit, another branch or a merge, whose hooks can take as long as a build.
    pub(super) fn beside(&mut self, work: Work) -> Outcome {
        self.begin(|| Pending::spawn(move |stop| (heed(stop, work), ()), |()| ()))
    }
    fn begin(&mut self, pending: impl FnOnce() -> Result<Pending, String>) -> Outcome {
        self.0
            .retain(|_, check| check.last.elapsed() < Duration::from_secs(3600));
        if self.0.len() >= 4 {
            return Err("Doğrulama sırası dolu.".into());
        }
        let key = random_code()?;
        self.0.insert(key.clone(), pending()?);
        Ok(format!(r#"{{"check":{}}}"#, quote(&key)))
    }
    /// The command and all it has started are gone when this returns.
    pub(super) fn stop(&mut self, key: &str) {
        self.0.remove(key);
    }

    pub(super) fn poll(&mut self, key: &str) -> Outcome {
        let check = self.0.get_mut(key).ok_or("Doğrulama işlemi bulunamadı.")?;
        check.last = Instant::now();
        let outcome = match check.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return Ok(r#"{"pending":true}"#.into()),
            Err(mpsc::TryRecvError::Disconnected) => Err("Doğrulama işlemi kapandı.".into()),
            Ok(v) => v,
        };
        self.0.remove(key);
        outcome
    }
}

/// For windows that wait for the whole check themselves.
pub(super) fn run(dir: &Path, line: &str) -> Outcome {
    let (outcome, sample) = told(wait::run(dir, line, None, wait::LONGEST));
    keep(dir, line, sample);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_check_is_collected_once_without_blocking_the_channel() {
        let (tx, result) = mpsc::channel();
        let (cancel, stop) = mpsc::channel();
        let mut checks = Checks::default();
        checks.0.insert(
            "job".into(),
            Pending {
                last: Instant::now(),
                work: thread::spawn(|| ()),
                cancel,
                result,
            },
        );
        assert!(checks.poll("other").is_err());
        assert_eq!(checks.poll("job").unwrap(), r#"{"pending":true}"#);
        drop(stop);
        tx.send(Ok("done".into())).unwrap();
        assert_eq!(checks.poll("job").unwrap(), "done");
        assert!(checks.poll("job").is_err());
    }

    #[cfg(unix)]
    fn alive(pid: &str) -> bool {
        let mut kill = std::process::Command::new("/bin/kill");
        let kill = kill.args(["-0", pid]).stderr(std::process::Stdio::null());
        kill.status().unwrap().success()
    }
    #[cfg(unix)]
    fn soon<T>(mut look: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(found) = look() {
                return found;
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    #[test]
    fn revoking_stopping_or_dropping_a_connection_reaps_the_running_check() {
        for how in ["revoke", "stop", "drop"] {
            let id = std::process::id();
            let note = std::env::temp_dir().join(format!("huddlemux-check-{how}-{id}"));
            let line = format!("echo $$ > '{}'; exec sleep 30", note.display());
            let mut checks = Checks::default();
            let work = move |stop: &Stop| {
                let dir = std::env::temp_dir();
                told(wait::run(&dir, &line, Some(stop), wait::LONGEST))
            };
            let job = Pending::spawn(work, |_| ()).unwrap();
            checks.0.insert("job".into(), job);
            let pid = soon(|| {
                let pid = std::fs::read_to_string(&note).ok()?;
                pid.ends_with('\n').then(|| pid.trim().to_owned())
            });
            assert!(alive(&pid) && checks.running());
            match how {
                "revoke" => checks.revoke(),
                "stop" => checks.stop("job"),
                _ => drop(std::mem::take(&mut checks)),
            }
            assert!(checks.poll("job").is_err());
            assert!(!alive(&pid) && !checks.running(), "{how}");
            let _ = std::fs::remove_file(note);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_comparison_runs_beside_the_requests() {
        let mut checks = Checks::default();
        let lines = ["echo a".to_owned(), "echo a".to_owned()];
        let told = checks.compare(std::env::temp_dir(), lines, 2).unwrap();
        let key = crate::json::parse(told.as_bytes()).unwrap()["check"]
            .text()
            .to_owned();
        let done = soon(|| {
            let told = checks.poll(&key).unwrap();
            (!told.contains("pending")).then_some(told)
        });
        assert!(done.contains(r#""runs":2"#) && done.contains(r#""same_output":true"#));
    }
}
