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
    io::{self, Read, Write},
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
    /// The folder with this path. It goes over the input of the command: nothing that was
    /// typed stands in a line that a shell reads.
    Path(String),
}
/// An id of a folder. It is the only thing from the other side that goes into a command.
pub(super) fn sound(id: &str) -> bool {
    (8..=24).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}
impl Order {
    /// What stands behind the name of the program.
    fn words(&self) -> Result<String, String> {
        let ids = match self {
            Self::Folders => return Ok("remote folders".into()),
            Self::Path(path) if !path_like(path) => return Err(ODD.into()),
            Self::Path(_) => return Ok("remote allow --path".into()),
            Self::Allow(ids) => ids,
        };
        if ids.is_empty() || ids.len() > MOST || !ids.iter().all(|id| sound(id)) {
            return Err(ODD.into());
        }
        Ok(format!("remote allow --id {}", ids.join(" ")))
    }
}
/// The whole path of a folder on some computer, as far as this one can tell.
pub(super) fn path_like(text: &str) -> bool {
    let drive = |text: &str| {
        let b = text.as_bytes();
        b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\')
    };
    let whole = text.starts_with(['/', '~']) || drive(text);
    whole && text.len() <= 4096 && !text.chars().any(char::is_control)
}
/// The line of JSON that the other side answers with.
pub(super) fn run(p: &Profile, order: &Order, stop: &Cancel) -> Result<Value, String> {
    let words = order.words()?;
    let input = match order {
        Order::Path(path) => format!("{path}\n"),
        _ => String::new(),
    };
    find(stop, |program| {
        let line = format!("{program} {words}");
        wait_with(transport::command(p, &line)?, &input, stop)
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
pub(super) fn wait(cmd: Command, stop: &Cancel) -> Result<End, String> {
    wait_with(cmd, "", stop)
}
fn wait_with(mut cmd: Command, input: &str, stop: &Cancel) -> Result<End, String> {
    let given = if input.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    };
    let cmd = system::background(cmd.stdin(given));
    let mut child = cmd
        .spawn()
        .map_err(|_| "Sistem OpenSSH istemcisi başlatılamadı.")?;
    // One line fits into the pipe, so nothing waits here. Who does not read it has ended.
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(input.as_bytes());
    }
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
    fn a_typed_path_never_stands_in_the_command() {
        for path in ["/srv/site", "~/bir site; rm -rf ~", "C:\\Projeler\\x", "~"] {
            let order = Order::Path(path.into());
            assert_eq!(order.words().unwrap(), "remote allow --path", "{path}");
        }
        for wrong in ["", "site", "a/b", "-x", "/a\nb", "C:x"] {
            assert!(Order::Path(wrong.into()).words().is_err(), "{wrong:?}");
        }
        assert!(
            Order::Path(format!("/{}", "a".repeat(5000)))
                .words()
                .is_err()
        );
    }
    #[cfg(unix)]
    #[test]
    fn the_command_reads_the_path_from_its_input() {
        let mut cmd = Command::new("/bin/cat");
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let end = wait_with(cmd, "~/bir site\n", &Cancel::default()).unwrap();
        assert_eq!(end.out, b"~/bir site\n");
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
