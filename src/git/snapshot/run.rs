//! One Git command with a deadline and bounded output. It never waits forever. None of our
//! commands makes Git start a process of its own, so ending Git leaves nothing behind.
use super::{Fail, Outcome, Skip};
use crate::model::clean;
use std::{
    fs::File,
    io::{self, Read, Write},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

/// More error text than this is read but not kept, so Git cannot block on a full pipe.
const ERRORS: u64 = 4096;

#[derive(Debug)]
pub(super) struct Reply {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: String,
}
impl Reply {
    pub fn data(self) -> Outcome<Vec<u8>> {
        if self.code == Some(0) {
            return Ok(self.out);
        }
        let next = "Yeniden dene, yine olmazsa depoyu git status ile denetle.";
        let text = format!("Git işlemi başarısız. {next} {}", self.err);
        Err(Fail::Text(text.trim_end().into()))
    }
}

/// A started command. Several can run side by side. Dropping one ends its process.
#[derive(Debug)]
pub(super) struct Running {
    child: Child,
    out: Receiver<io::Result<(Vec<u8>, bool)>>,
    err: Receiver<String>,
    #[cfg(windows)]
    _tree: Tree,
}
#[cfg(windows)]
struct Tree(#[allow(dead_code)] Option<crate::process_tree::Tree>);
#[cfg(windows)]
impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tree")
    }
}

/// Output beyond `limit` bytes is an error. With `file` it goes there instead of into memory.
pub(super) fn start(
    mut cmd: Command,
    input: Vec<u8>,
    limit: u64,
    file: Option<File>,
) -> Outcome<Running> {
    let stdin = if input.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    };
    let mut child = crate::system::background(&mut cmd)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => "Git bulunamadı. Git’i kurup yeniden dene.".into(),
            _ => format!("Git açılamadı. Git kurulumunu denetle. {e}"),
        })?;
    #[cfg(windows)]
    let _tree = Tree(crate::process_tree::Tree::attach_lasting(&child));
    let (pipe, out, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (send_out, out_rx) = mpsc::channel();
    let (send_err, err_rx) = mpsc::channel();
    // From here on every early return ends the process, because dropping `running` does.
    let running = Running {
        child,
        out: out_rx,
        err: err_rx,
        #[cfg(windows)]
        _tree,
    };
    let (Some(out), Some(errors)) = (out, errors) else {
        return Err("Git çıktı akışı açılamadı. Yeniden dene.".into());
    };
    background(move || {
        let _ = send_out.send(collect(out, limit, file));
    })?;
    background(move || {
        let _ = send_err.send(complaint(errors));
    })?;
    if let Some(mut pipe) = pipe {
        // A broken pipe means that Git stopped early. Its exit code says why.
        background(move || {
            let _ = pipe.write_all(&input);
        })?;
    }
    Ok(running)
}

fn background(work: impl FnOnce() + Send + 'static) -> Outcome<()> {
    thread::Builder::new()
        .spawn(work)
        .map(drop)
        .map_err(|e| Fail::Text(format!("Git başlatılamadı. Yeniden dene. {e}")))
}

fn collect(mut pipe: impl Read, limit: u64, file: Option<File>) -> io::Result<(Vec<u8>, bool)> {
    let mut data = Vec::new();
    let mut head = pipe.by_ref().take(limit);
    let n = match file {
        Some(mut file) => io::copy(&mut head, &mut file)?,
        None => head.read_to_end(&mut data)? as u64,
    };
    // One more byte tells "exactly the limit" from "more than the limit".
    let more = n == limit && pipe.read(&mut [0])? > 0;
    Ok((data, more))
}

fn complaint(mut pipe: impl Read) -> String {
    let mut data = Vec::new();
    let _ = pipe.by_ref().take(ERRORS).read_to_end(&mut data);
    let _ = io::copy(&mut pipe, &mut io::sink());
    clean(&String::from_utf8_lossy(&data))
}

impl Running {
    pub fn finish(mut self, until: Instant) -> Outcome<Reply> {
        let left = until.saturating_duration_since(Instant::now());
        let (out, more) = match self.out.recv_timeout(left) {
            Ok(Ok(result)) => result,
            Ok(Err(e)) => {
                return Err(Fail::Text(format!(
                    "Git çıktısı okunamadı. Yeniden dene. {e}"
                )));
            }
            Err(_) => return Err(Fail::Skip(Skip::TooSlow)),
        };
        if more {
            return Err(Fail::Skip(Skip::TooManyFiles));
        }
        let status = self.exit(until)?;
        // Some callers must know whether there was a warning, so this one is not guessed.
        let left = until.saturating_duration_since(Instant::now());
        let err = self.err.recv_timeout(left.max(Duration::from_millis(200)));
        Ok(Reply {
            code: status.code(),
            out,
            err: err.map_err(|_| Fail::Skip(Skip::TooSlow))?,
        })
    }
    fn exit(&mut self, until: Instant) -> Outcome<ExitStatus> {
        let mut nap = Duration::from_micros(100);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Err(e) => {
                    return Err(Fail::Text(format!(
                        "Git işlemi izlenemedi. Yeniden dene. {e}"
                    )));
                }
                Ok(None) if Instant::now() >= until => return Err(Fail::Skip(Skip::TooSlow)),
                Ok(None) => thread::sleep(nap),
            }
            nap = (nap * 2).min(Duration::from_millis(5));
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        let _ = self.child.kill();
        // Collecting the ended process is bounded too: one that hangs in the kernel stays.
        for _ in 0..200 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

/// Runs one command to its end and returns what it printed.
pub(super) fn run(cmd: Command, input: Vec<u8>, limit: u64, until: Instant) -> Outcome<Vec<u8>> {
    start(cmd, input, limit, None)?.finish(until)?.data()
}
