//! Waits for one command of the shell. It ends with its whole process group when somebody stops
//! it or when it takes too long.
use super::{Jobs, Path, Plan};
use std::{
    process::ExitStatus,
    sync::mpsc::{Receiver, RecvTimeoutError},
    thread,
    time::Duration,
};

/// How long a check, a hook or a comparison may take.
pub const LONGEST: Duration = Duration::from_secs(900);
const KEPT: usize = 8000;

pub struct Ended {
    pub status: ExitStatus,
    pub took: Duration,
    /// What it wrote last, as far as it is kept.
    pub text: String,
}
impl Ended {
    /// The end of what it wrote, fit for a page.
    pub fn tail(&self, most: usize) -> &str {
        let from = self.text.char_indices().rev().nth(most.max(1) - 1);
        &self.text[from.map_or(0, |(i, _)| i)..]
    }
    /// The answer to a window that asked for a check.
    pub fn encode(&self) -> String {
        let output = crate::json::quote(&crate::stream::visible(self.tail(KEPT)));
        let (ok, code) = (self.status.success(), self.status.code().unwrap_or(-1));
        format!(r#"{{"ok":{ok},"code":{code},"output":{output}}}"#)
    }
}
/// Why a command has not come to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cut {
    Stopped,
    Late,
    Failed(String),
}

/// `stop` ends it with a word, or when its other side is gone.
pub fn run(
    dir: &Path,
    line: &str,
    stop: Option<&Receiver<()>>,
    limit: Duration,
) -> Result<Ended, Cut> {
    let mut jobs = Jobs::default();
    let plan = Plan::new(dir, &format!("!{line}")).map_err(Cut::Failed)?;
    if stop.is_some_and(|stop| stopped(stop, Duration::ZERO)) {
        return Err(Cut::Stopped);
    }
    jobs.run(plan).map_err(Cut::Failed)?;
    // Dropping a job that runs ends its process group.
    let mut job = jobs.jobs.pop().ok_or(Cut::Stopped)?;
    loop {
        if let Some(status) = job.poll_status().map_err(Cut::Failed)? {
            let took = job.finished.unwrap_or_else(|| job.started.elapsed());
            let text = job.text();
            return Ok(Ended { status, took, text });
        }
        let since = job.started.elapsed();
        if since >= limit {
            return Err(Cut::Late);
        }
        // A short command is measured well, and a long one costs next to nothing.
        let pause = (since / 100).clamp(Duration::from_millis(1), Duration::from_millis(25));
        match stop {
            Some(stop) if stopped(stop, pause) => return Err(Cut::Stopped),
            Some(_) => {}
            None => thread::sleep(pause),
        }
    }
}
fn stopped(stop: &Receiver<()>, pause: Duration) -> bool {
    !matches!(stop.recv_timeout(pause), Err(RecvTimeoutError::Timeout))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Instant};

    #[test]
    fn a_command_ends_by_itself_or_with_all_it_has_started() {
        let dir = std::env::temp_dir();
        let run = |line: &str, stop: Option<&Receiver<()>>, limit| run(&dir, line, stop, limit);
        let end = run("printf '%200000sTAIL' x; exit 37", None, LONGEST).unwrap();
        assert_eq!(end.status.code(), Some(37));
        assert!(end.tail(6000).len() == 6000 && end.tail(6000).ends_with("TAIL"));
        let answer = end.encode();
        let answer = crate::json::parse(answer.as_bytes()).unwrap();
        assert!(!answer["ok"].yes() && answer["output"].text().ends_with("TAIL"));
        assert_eq!(answer["code"].number::<i32>(), Some(37));
        let nothing = run("exit 0", None, LONGEST).unwrap().encode();
        assert_eq!(nothing, r#"{"ok":true,"code":0,"output":""}"#);

        let started = Instant::now();
        let late = run("sleep 30 & wait", None, Duration::from_millis(100));
        assert_eq!(late.err(), Some(Cut::Late));
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            tx.send(())
        });
        let ended = run("sleep 30 & wait", Some(&rx), LONGEST);
        assert_eq!(ended.err(), Some(Cut::Stopped));
        // Nobody can stop it any more, so it does not begin.
        assert_eq!(
            run("sleep 30", Some(&rx), LONGEST).err(),
            Some(Cut::Stopped)
        );
        assert!(started.elapsed() < Duration::from_secs(20));
    }
}
