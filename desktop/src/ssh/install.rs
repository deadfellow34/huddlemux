//! Puts the terminal app on the computer that is connected to, where it is missing or
//! older than this window. Nothing happens before a press on “Kur” or “Güncelle”.
//!
//! Two commands go there, with the options and the key of the connection itself: one asks
//! for the system, the other is a fixed script that takes the program on its stdin. Lines
//! are made of our own constants, a length and our own version. Nothing that the other
//! side said, and no name of a computer, a user or a folder, ever stands in one.
//!
//! What a hostile computer can do with this: nothing it could not do before. It gets a
//! program that everybody can download, and it answers with words that are only compared,
//! or shown after `clean` and cut. Its output, and the time it may be silent, are limited.
mod click;
mod page;
#[cfg(test)]
pub(super) mod tests;

use super::{
    once::{self, End, PULSE, STOPPED},
    transport::{self, Cancel},
    *,
};
use huddlemux_core::system;
pub(super) use page::hint;
pub use page::{Event, Install};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
    sync::{atomic::AtomicUsize, mpsc},
    thread,
    time::Duration,
};

// `STOCK`: the programs that packaging/far.rs has packed into this one.
include!(concat!(env!("OUT_DIR"), "/far.rs"));

/// The version of this window and of the programs in it.
const OURS: &str = env!("HUDDLEMUX_VERSION");
const PROBE: &str = "uname -sm";
const UNIX: &str = include_str!("install/unix.sh");
const WINDOWS: &str = include_str!("install/windows.ps1");
/// More than the script has to say.
const OUTPUT: u64 = 64 * 1024;
const PIECE: usize = 32 * 1024;
/// Until the script says a word. PowerShell takes its time when it is started first.
const START: Duration = Duration::from_secs(40);
/// Without an answer and without a byte that goes on. What OpenSSH has taken already may
/// still be on its way over a slow line.
const QUIET: Duration = Duration::from_secs(120);

const BOUND: &str = "Bu bilgisayarın anahtarı orada dosya kurmaya izin vermiyor, yalnızca Huddlemux’u çalıştırabiliyor olabilir. Huddlemux’u orada kendin kur.";
const SILENT: &str = "Uzak bilgisayar kurulum sırasında yanıt vermedi. Yarım kalan kopya kullanılmaz, yeniden deneyebilirsin.";
const CUT: &str =
    "Bağlantı kurulum sırasında koptu. Yarım kalan kopya kullanılmaz, yeniden deneyebilirsin.";
const FAILED: &str =
    "Kurulum orada tamamlanamadı. Yeniden dene ya da Huddlemux’u orada kendin kur.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum System {
    Mac,
    Linux,
    Windows,
}
pub(super) struct Program {
    pub system: System,
    pub size: usize,
    pub packed: &'static [u8],
}
impl Program {
    fn unpack(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::with_capacity(self.size);
        let packed = flate2::read::DeflateDecoder::new(self.packed);
        let all = packed.take(self.size as u64 + 1).read_to_end(&mut bytes);
        match all {
            Ok(n) if n == self.size => Ok(bytes),
            _ => {
                Err("Huddlemux’un içindeki kurulum dosyası bozuk. Huddlemux’u yeniden kur.".into())
            }
        }
    }
}

/// A script as one line, without its remarks.
fn flat(script: &str) -> String {
    let lines = script.lines().map(str::trim);
    let lines = lines.filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines.collect::<Vec<_>>().join(" ")
}
/// What the shell of the other computer is given to run.
fn line(system: System, size: usize) -> String {
    if system != System::Windows {
        return format!("sh -c '{}' huddlemux-kur {size} {OURS}", flat(UNIX));
    }
    let script = powershell(size);
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    // Without `None` PowerShell itself would read the program as if it were text.
    let options = "-NoProfile -NonInteractive -InputFormat None -OutputFormat Text";
    let mut line = format!("powershell {options} -EncodedCommand ");
    huddlemux_core::picture::encode(&bytes, &mut line);
    line
}
fn powershell(size: usize) -> String {
    format!("$n={size};$w='{OURS}';{}", flat(WINDOWS))
}
/// What the first command found. A shell of Windows does not know it.
fn told_system(end: &End) -> Result<System, String> {
    let out = String::from_utf8_lossy(&end.out);
    for line in out.lines().rev() {
        let words: Vec<_> = line.split_whitespace().collect();
        return match words.as_slice() {
            ["Darwin", "arm64"] => Ok(System::Mac),
            ["Linux", "x86_64" | "amd64"] => Ok(System::Linux),
            [name, _]
                if ["MINGW", "MSYS", "CYGWIN"]
                    .iter()
                    .any(|n| name.starts_with(n)) =>
            {
                Ok(System::Windows)
            }
            [name, _] if name.starts_with(|c: char| c.is_ascii_uppercase()) => Err(other(line)),
            // The shell may say something of its own before.
            _ => continue,
        };
    }
    let err = String::from_utf8_lossy(&end.err).to_lowercase();
    match end.code {
        Some(code) if code != 255 && err.contains("uname") => Ok(System::Windows),
        // A key that is only good for the bridge runs the bridge whatever is asked.
        Some(code) if code != 255 => Err(BOUND.into()),
        _ => Err(transport::diagnose(&end.err).into()),
    }
}
fn other(system: &str) -> String {
    let system: String = clean(system).chars().take(40).collect();
    format!(
        "Orada {system} var, Huddlemux’un bu sistem için hazır dosyası yok. Mac’te Apple Silicon, Linux ve Windows’ta x64 gerekir."
    )
}

/// The three numbers of `0.12.0`, `huddlemux 0.18.0+3ec39be` or `ortak 0.12.0+3ec39be`.
fn number(version: &str) -> Option<([u32; 3], bool, u32)> {
    let version = version
        .strip_prefix("huddlemux ")
        .or_else(|| version.strip_prefix("ortak "))
        .unwrap_or(version);
    let version = version.split(['+', ' ']).next()?;
    let (version, stable, rc) = if let Some((v, rc)) = version.split_once("-rc.") {
        (v, false, rc.parse().ok()?)
    } else {
        (version, true, 0)
    };
    let mut parts = version.split('.').map(|n| n.parse().ok());
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((all, stable, rc))
}
/// Whether the first of two versions is the older one. What cannot be read never is.
pub(super) fn older(one: &str, other: &str) -> bool {
    matches!((number(one), number(other)), (Some(a), Some(b)) if a < b)
}
/// The version of this window without its commit.
fn ours() -> &'static str {
    OURS.split('+').next().unwrap_or(OURS)
}

/// How far it is, for the window.
#[derive(Default)]
pub(super) struct Gauge {
    all: AtomicUsize,
    sent: AtomicUsize,
}
impl Gauge {
    fn words(&self) -> String {
        let all = self.all.load(Ordering::Acquire);
        match self.sent.load(Ordering::Acquire) {
            0 => "Uzak bilgisayara bakılıyor…".into(),
            n if n < all => format!("Huddlemux kopyalanıyor · %{}", n * 100 / all),
            _ => "Kopya orada denetleniyor…".into(),
        }
    }
}
/// It is there. `first` is an older program that a connection would still find first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    first: String,
}

fn run(
    p: &Profile,
    stock: &'static [Program],
    gauge: &Arc<Gauge>,
    stop: &Cancel,
) -> Result<Done, String> {
    let system = told_system(&once::wait(transport::command(p, PROBE)?, stop)?)?;
    let program = stock.iter().find(|p| p.system == system);
    let program =
        program.ok_or("Bu Huddlemux’un içinde oradaki sistem için kurulum dosyası yok.")?;
    gauge.all.store(program.size, Ordering::Release);
    let line = line(system, program.size);
    put(
        transport::command(p, &line)?,
        program.unpack()?,
        gauge,
        stop,
    )
}
/// Runs the script and gives it the program once it asks for it.
fn put(
    mut cmd: Command,
    program: Vec<u8>,
    gauge: &Arc<Gauge>,
    stop: &Cancel,
) -> Result<Done, String> {
    let cmd = system::background(cmd.stdin(Stdio::piped()));
    let mut child = cmd
        .spawn()
        .map_err(|_| "Sistem OpenSSH istemcisi başlatılamadı.")?;
    let told = child.stdout.take().map(listen).ok_or(FAILED)?;
    let err = child.stderr.take().map(|pipe| once::read(pipe, 8192));
    // Nothing goes out before the script has said that it is ours: a restricted key runs
    // something else, which would take the bytes for a request.
    let mut waits = child.stdin.take().map(|pipe| (pipe, program));
    let mut last = (0, Instant::now());
    let end = loop {
        let heard = told.recv_timeout(PULSE);
        if stop.load(Ordering::Acquire) {
            break Err(STOPPED.into());
        }
        match heard {
            Ok(v) if v["done"] == true => {
                let first = get(&v, "first").chars().take(200).collect();
                break Ok(Done { first });
            }
            Ok(v) if v["wrong"].is_string() => break Err(wrong(&get(&v, "wrong")).into()),
            Ok(v) if v["ready"].is_string() => {
                // The one that is replaced, and the one that a connection finds first.
                let there = [get(&v, "ready"), get(&v, "found")];
                if let Some(there) = there.iter().find(|there| older(OURS, there)) {
                    break Err(newer(there));
                }
                if !there[0].is_empty() && number(&there[0]).is_none() {
                    break Err(wrong("other").into());
                }
                if let Some((pipe, program)) = waits.take() {
                    let gauge = gauge.clone();
                    thread::spawn(move || write(pipe, &program, &gauge));
                    last.1 = Instant::now()
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Err(String::new()),
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let sent = gauge.sent.load(Ordering::Acquire);
        if sent != last.0 {
            last = (sent, Instant::now())
        }
        if last.1.elapsed() > if waits.is_some() { START } else { QUIET } {
            break Err(SILENT.into());
        }
    };
    let began = waits.is_none();
    drop(waits);
    let code = close(&mut child, stop);
    let err = err.and_then(|r| r.join().ok()).unwrap_or_default();
    end.map_err(|why| match code {
        _ if !why.is_empty() => why,
        _ if began => CUT.into(),
        Some(code) if code != 255 => BOUND.into(),
        _ => transport::diagnose(&err).into(),
    })
}
/// Lets it end by itself for a moment. When OpenSSH goes, the script reads the end of its
/// stdin, finds the copy too short and takes it away.
fn close(child: &mut std::process::Child, stop: &Cancel) -> Option<i32> {
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(3) && !stop.load(Ordering::Acquire) {
        if let Ok(Some(status)) = child.try_wait() {
            return status.code();
        }
        thread::sleep(PULSE)
    }
    let _ = child.kill();
    child.wait().ok()?.code()
}
/// It has a thread of its own, for it may wait as long as the line is full. It ends when
/// OpenSSH does.
fn write(mut pipe: impl Write, program: &[u8], gauge: &Gauge) {
    for piece in program.chunks(PIECE) {
        if pipe.write_all(piece).is_err() {
            return;
        }
        gauge.sent.fetch_add(piece.len(), Ordering::AcqRel);
    }
}
/// The answers of the script, among whatever the shell over there says.
fn listen(pipe: impl Read + Send + 'static) -> mpsc::Receiver<Value> {
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
        let mut pipe = BufReader::new(pipe.take(OUTPUT));
        let mut line = Vec::new();
        while pipe.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            // A console of Windows writes in the code page of its country.
            let text = String::from_utf8_lossy(&line);
            let v = serde_json::from_str::<Value>(text.trim());
            if let Ok(v) = v
                && v["v"] == 1
                && tell.send(v).is_err()
            {
                break;
            }
            line.clear()
        }
    });
    told
}
fn newer(there: &str) -> String {
    let there = there
        .strip_prefix("huddlemux ")
        .or_else(|| there.strip_prefix("ortak "))
        .unwrap_or(there);
    let there: String = there.chars().take(24).collect();
    format!(
        "Orada daha yeni bir Huddlemux ({there}) var, bu yüzden dokunulmadı. Bu bilgisayardaki Huddlemux’u güncelle."
    )
}
/// The words for what the script could not do. But for `lost` it had changed nothing.
fn wrong(code: &str) -> &'static str {
    match code {
        "home" => "Oradaki kullanıcı klasörü doğrulanamadı. Hiçbir şey değişmedi.",
        "cpu" => "Oradaki Windows 32 bit, Huddlemux x64 ister. Hiçbir şey değişmedi.",
        "link" => {
            "Oradaki Huddlemux bir bağlantı ya da bağlantı olan bir klasörde duruyor, üzerine yazılmadı. Onu orada kendin güncelle."
        }
        "owner" => {
            "Kurulacak yerde bu hesaba ait olmayan bir dosya var, üzerine yazılmadı. Orada kendin bak."
        }
        "other" => {
            "Orada huddlemux adını taşıyan dosya Huddlemux olarak yanıt vermiyor. Başka bir program ya da bozuk bir kopya olabilir, bu yüzden üzerine yazılmadı. Onu orada kaldır ya da adını değiştir, sonra yeniden dene."
        }
        "lost" => {
            "Yeni kopya yerine konamadı, eskisi de yerine dönemedi. Orada şu an çalışan bir Huddlemux yok. Yeniden dene, önce eskisi geri konur."
        }
        "write" => {
            "Oraya yazılamadı. Boş yeri ve izinleri kontrol et, orada açık Huddlemux varsa kapat. Hiçbir şey değişmedi."
        }
        "short" => "Kopya yarım kaldı ve kullanılmadı. Yeniden dene.",
        "runs" => {
            "Kopyalanan program orada çalışmadı, sistem onun için eski olabilir. Hiçbir şey değişmedi."
        }
        _ => FAILED,
    }
}
