//! Keep the SSH request loop responsive during a build. Jobs belong to this
//! connection and project. Polls only collect a result and never start a command.
use super::{HashMap, Path, PathBuf, quote, random_code};
use crate::jobs::{Job, Jobs, Plan};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type Outcome = Result<String, String>;

struct Pending {
    last: Instant,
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
    fn spawn(job: Job, command: String) -> Result<Self, String> {
        let (cancel, stop) = mpsc::channel();
        let (tx, result) = mpsc::channel();
        thread::Builder::new()
            .spawn(move || {
                let dir = job.dir.clone();
                let outcome = wait(job, Some(&stop));
                drop(stop);
                // A metrics lock must not delay revocation or result collection.
                match outcome {
                    Ok((body, ms, ok)) => {
                        let _ = tx.send(Ok(body));
                        let _ = crate::intelligence::record_build_sample(&dir, &command, ms, ok);
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            last: Instant::now(),
            cancel,
            result,
        })
    }
}

#[derive(Default)]
pub(super) struct Checks(HashMap<String, Pending>);

impl Checks {
    pub(super) fn revoke(&mut self) {
        self.0.clear();
    }

    pub(super) fn start(&mut self, dir: PathBuf, command: String) -> Outcome {
        self.0
            .retain(|_, check| check.last.elapsed() < Duration::from_secs(3600));
        if self.0.len() >= 4 {
            return Err("Doğrulama sırası dolu.".into());
        }
        let key = random_code()?;
        let job = launch(&dir, &command)?;
        self.0.insert(key.clone(), Pending::spawn(job, command)?);
        Ok(format!(r#"{{"check":{}}}"#, quote(&key)))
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

fn launch(dir: &Path, cmd_line: &str) -> Result<Job, String> {
    let mut jobs = Jobs::default();
    jobs.run(Plan::new(dir, &format!("!{cmd_line}"))?)?;
    jobs.jobs
        .pop()
        .ok_or_else(|| "Doğrulama işlemi kapandı.".into())
}

fn wait(mut job: Job, stop: Option<&mpsc::Receiver<()>>) -> Result<(String, u64, bool), String> {
    let interval = Duration::from_millis(25);
    let status = loop {
        if let Some(status) = job.poll_status()? {
            break status;
        }
        if let Some(stop) = stop {
            if !matches!(
                stop.recv_timeout(interval),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                // Dropping the still-running Job terminates its process group.
                return Err("Doğrulama işlemi kapandı.".into());
            }
        } else {
            thread::sleep(interval);
        }
    };
    let ms = job.started.elapsed().as_millis() as u64;
    let ok = status.success();
    let code = status.code().unwrap_or(-1);
    // Job keeps only the most recent 128 KiB of stdout and stderr combined.
    let text = job.text();
    let start = text.char_indices().rev().nth(7999).map_or(0, |(i, _)| i);
    let body = format!(
        r#"{{"ok":{ok},"code":{code},"output":{}}}"#,
        quote(&crate::stream::visible(&text[start..]))
    );
    Ok((body, ms, ok))
}

pub(super) fn run(dir: &Path, cmd_line: &str) -> Outcome {
    let (body, ms, ok) = wait(launch(dir, cmd_line)?, None)?;
    let _ = crate::intelligence::record_build_sample(dir, cmd_line, ms, ok);
    Ok(body)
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
    #[test]
    fn output_is_bounded_and_the_real_exit_code_is_preserved() {
        let dir = std::env::temp_dir();
        let job = launch(&dir, "printf '%200000sTAIL' x; exit 37").unwrap();
        let (body, _, ok) = wait(job, None).unwrap();
        let response = crate::json::parse(body.as_bytes()).unwrap();
        assert!(!ok && !response["ok"].yes());
        assert_eq!(response["code"].number::<i32>(), Some(37));
        let output = response["output"].text();
        assert_eq!(output.chars().count(), 8000);
        assert!(output.ends_with("TAIL"));
        let (body, _, ok) = wait(launch(&dir, "exit 0").unwrap(), None).unwrap();
        assert!(ok);
        assert_eq!(body, r#"{"ok":true,"code":0,"output":""}"#);
    }

    #[cfg(unix)]
    #[test]
    fn revoking_or_dropping_a_connection_reaps_the_running_check() {
        for revoke in [true, false] {
            let mut checks = Checks::default();
            let dir = std::env::temp_dir();
            let cmd = "exec sleep 30";
            let job = launch(&dir, cmd).unwrap();
            let pid = job.child.as_ref().unwrap().id();
            checks
                .0
                .insert("job".into(), Pending::spawn(job, cmd.into()).unwrap());
            if revoke {
                checks.revoke();
                assert!(checks.poll("job").is_err());
            } else {
                drop(checks);
            }
            let status = std::process::Command::new("/bin/kill")
                .args(["-0", &pid.to_string()])
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(!status.success());
        }
    }
}
