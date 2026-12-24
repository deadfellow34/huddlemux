//! One command on the other computer, after a press of the user. It takes the way of the
//! connection with the same options, so it can do no more than whoever could type it there
//! with the same key.
use super::{
    Profile,
    transport::{self, Cancel, Fault},
};
use huddlemux_core::{model::clean, system};
use serde_json::Value;
use std::{
    io::{self, Read},
    process::{Command, Stdio},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

/// More than the longest list of folders needs.
const OUTPUT: u64 = 1024 * 1024;
/// The first look at a long history takes its time.
const PATIENCE: Duration = Duration::from_secs(120);
pub(super) const PULSE: Duration = Duration::from_millis(80);
/// So many folders can be open on a computer. Their ids fit into one line on Windows.
const MOST: usize = 256;

const BOUND: &str = "Bu bilgisayarın anahtarı orada yalnızca açık klasörleri kullanabiliyor. Başka bir klasörü açmak için orada, o klasörde huddlemux remote allow çalıştır.";
const LATE: &str = "Uzak bilgisayardan yanıt gelmedi. Birazdan yeniden dene.";
pub(super) const STOPPED: &str = "Vazgeçildi.";
const ODD: &str = "Klasör listesi okunamadı. Listeyi yenile.";

pub(super) enum Order {
    Folders,
    /// The ids of the folders to open.
    Allow(Vec<String>),
}
/// An id of a folder. It is the only thing from the other side that goes into a command.
pub(super) fn sound(id: &str) -> bool {
    (8..=24).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}
impl Order {
    /// What stands behind the name of the program.
    fn words(&self) -> Result<String, String> {
        let Self::Allow(ids) = self else {
            return Ok("remote folders".into());
        };
        if ids.is_empty() || ids.len() > MOST || !ids.iter().all(|id| sound(id)) {
            return Err(ODD.into());
        }
        Ok(format!("remote allow --id {}", ids.join(" ")))
    }
}
/// The line of JSON that the other side answers with.
pub(super) fn run(p: &Profile, order: &Order, stop: &Cancel) -> Result<Value, String> {
    let words = order.words()?;
    find(stop, |program| {
        let line = format!("{program} {words}");
        wait(transport::command(p, &line)?, stop)
    })
}
/// The answer of the program, wherever it lies. `call` runs the line with it.
fn find(stop: &Cancel, mut call: impl FnMut(&str) -> Result<End, String>) -> Result<Value, String> {
    match transport::seek(stop, |program| judge(&call(program)?)) {
        Ok((answer, _)) => Ok(answer),
        // A key that is good for the bridge only runs the bridge whatever is asked, and the
        // bridge has nothing to say to nobody.
        Err(reason) if transport::shut(&reason) => Err(BOUND.into()),
        Err(reason) => Err(reason),
    }
}

pub(super) struct End {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}
pub(super) fn wait(mut cmd: Command, stop: &Cancel) -> Result<End, String> {
    let cmd = system::background(cmd.stdin(Stdio::null()));
    let mut child = cmd
        .spawn()
        .map_err(|_| "Sistem OpenSSH istemcisi başlatılamadı.")?;
    let out = child.stdout.take().map(|pipe| read(pipe, OUTPUT));
    let err = child.stderr.take().map(|pipe| read(pipe, 8192));
    let since = Instant::now();
    let code = loop {
        if let Ok(Some(status)) = child.try_wait() {
            break status.code();
        }
        let stopped = stop.load(Ordering::Acquire);
        if stopped || since.elapsed() > PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if stopped { STOPPED } else { LATE }.into());
        }
        thread::sleep(PULSE)
    };
    let all = |reader: Option<thread::JoinHandle<Vec<u8>>>| {
        reader.and_then(|r| r.join().ok()).unwrap_or_default()
    };
    Ok(End {
        code,
        out: all(out),
        err: all(err),
    })
}
/// Reads on when it has enough, or the other side would wait for ever.
pub(super) fn read(
    mut pipe: impl Read + Send + 'static,
    limit: u64,
) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut data = Vec::new();
        let _ = pipe.by_ref().take(limit).read_to_end(&mut data);
        let _ = io::copy(&mut pipe, &mut io::sink());
        data
    })
}
fn judge(end: &End) -> Result<Value, Fault> {
    // The shell over there may say something of its own before.
    let text = String::from_utf8_lossy(&end.out);
    let mut lines = text.lines().rev();
    let ours = |line: &str| serde_json::from_str::<Value>(line.trim()).ok();
    if let Some(v) = lines.find_map(|l| ours(l).filter(|v| v["v"] == 1)) {
        return match v["error"].as_str() {
            Some(e) => Err(Fault::Told(clean(e).chars().take(280).collect())),
            None => Ok(v),
        };
    }
    Err(Fault::of(end.code, &end.err))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(code: i32, out: &str, err: &str) -> Result<Value, String> {
        find(&Cancel::default(), |_| {
            Ok(End {
                code: Some(code),
                out: out.into(),
                err: err.into(),
            })
        })
    }
    #[test]
    fn only_ids_of_hex_digits_go_into_the_command() {
        let words = |ids: &[&str]| {
            let ids = ids.iter().map(|id| id.to_string()).collect();
            Order::Allow(ids).words().ok()
        };
        assert_eq!(Order::Folders.words().unwrap(), "remote folders");
        assert_eq!(
            words(&["00ff00ff00ff00ff", "0123456789abcdef"]).unwrap(),
            "remote allow --id 00ff00ff00ff00ff 0123456789abcdef"
        );
        for wrong in [
            "",
            "abc",
            "00ff00ff; rm -rf ~",
            "$(id)00000000",
            "/home/deniz/magaza",
            "--id00000000",
            "00ff00ff00ff00f\n",
            "00ff00ff00ff00ff00ff00ff00ff",
        ] {
            assert_eq!(words(&["00ff00ff00ff00ff", wrong]), None, "{wrong:?}");
        }
        assert_eq!(words(&[]), None);
        assert_eq!(words(&vec!["00ff00ff00ff00ff"; MOST + 1]), None);
        // The longest line still fits into the command line of Windows.
        let longest = words(&vec!["0123456789abcdef01234567"; MOST]).unwrap();
        assert!(longest.len() < 8000);
    }
    #[test]
    fn what_stood_in_the_way_is_told_apart() {
        let line = r#"{"v":1,"folders":[]}"#;
        assert!(end(0, &format!("Hoş geldin\n{line}\n"), "").is_ok());
        let refused = end(1, r#"{"v":1,"error":"Liste değişti."}"#, "");
        assert_eq!(refused.unwrap_err(), "Liste değişti.");
        // The bridge ran instead, or a script that lets nothing else through.
        assert_eq!(end(0, "", "").unwrap_err(), BOUND);
        assert_eq!(end(1, "", "not allowed").unwrap_err(), BOUND);
        // An older program does not know the command.
        let old = "ortak · Paylaşım için etkileşimli terminal gerekli.";
        assert!(transport::outdated(&end(1, "", old).unwrap_err()));
        let missing = end(127, "", "zsh:1: komut bulunamadı: ortak").unwrap_err();
        assert!(transport::missing(&missing));
        // Only this one is about the way there.
        let late = end(255, "", "Connection timed out").unwrap_err();
        assert!(late.contains("yanıt vermedi"), "{late}");
    }
    #[cfg(unix)]
    #[test]
    fn a_command_ends_when_nobody_waits_for_it_any_more() {
        let shell = |line: &str| {
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", line])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            cmd
        };
        let stop = Cancel::default();
        let end = wait(shell("echo bir; echo iki >&2; exit 3"), &stop).unwrap();
        assert_eq!(
            (end.code, end.out.as_slice(), end.err.as_slice()),
            (Some(3), b"bir\n".as_slice(), b"iki\n".as_slice())
        );
        stop.store(true, Ordering::Release);
        let since = Instant::now();
        assert_eq!(wait(shell("exec sleep 30"), &stop).err().unwrap(), STOPPED);
        assert!(since.elapsed().as_secs() < 10);
    }
}
