//! A disposable acceleration index. Store counters and offsets, never transcript text,
//! session IDs, working directories or executable commands. Verify before replaying.
use crate::model::{Call, Log, Tokens};
use std::{
    collections::HashMap,
    env,
    fmt::Write as _,
    fs::{self, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

/// Earlier indexes took "/clear" and notes of Claude Code for the first message of a chat, and
/// quick ones the first call for all that a chat has used. Those of version 5 do not know that
/// somebody has gone on with a chat of a program.
const VERSION: u32 = 6;
/// A program that is not updated yet writes an index of an older version at least that often.
const LEFT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub fn hash(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}
pub fn path(cx: &Path, cl: &Path) -> Option<PathBuf> {
    if env::var_os("HUDDLEMUX_NO_CACHE").is_some() || env::var_os("ORTAK_NO_CACHE").is_some() {
        return None;
    }
    Some(crate::system::cache_dir()?.join(format!("v{VERSION}-{:016x}.idx", hash((cx, cl)))))
}
/// The version of an index with this name.
fn version(name: &str) -> Option<u32> {
    let (number, rest) = name.strip_prefix('v')?.split_once('-')?;
    let (of, kind) = rest.split_once('.')?;
    let ours = of.len() == 16 && of.bytes().all(|b| b.is_ascii_hexdigit());
    (ours && matches!(kind, "idx" | "preview"))
        .then(|| number.parse().ok())
        .flatten()
}
/// Takes away the indexes beside this one that nobody reads any more. Each can be as large as
/// this one.
pub fn sweep(path: &Path) {
    let files = path.parent().and_then(|dir| fs::read_dir(dir).ok());
    for file in files.into_iter().flatten().flatten() {
        let name = file.file_name();
        let old = name.to_str().and_then(version).is_some_and(|v| v < VERSION);
        let written = || file.metadata().and_then(|m| m.modified()).ok();
        if old && written().is_some_and(|at| at.elapsed().is_ok_and(|ago| ago > LEFT)) {
            let _ = fs::remove_file(file.path());
        }
    }
}

#[derive(Default)]
pub struct Cached {
    pub positions: [u64; 4],
    pub model: String,
    pub last: i64,
    pub calls: Vec<Call>,
    pub partial: bool,
}
const LIMIT: u64 = 128 * 1024 * 1024;
pub fn load(path: &Path, preview: bool) -> Option<HashMap<u64, Cached>> {
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(LIMIT)
        .read_to_string(&mut text)
        .ok()?;
    let (body, check) = text.rsplit_once('!')?;
    if hash(body) != check.parse::<u64>().ok()? {
        return None;
    }
    let mut rows = body.lines();
    let mut map = HashMap::new();
    while let Some(row) = rows.next() {
        let mut cols = row.split('\t');
        let id = cols.next()?.parse().ok()?;
        let mut item = Cached {
            last: cols.next()?.parse().ok()?,
            model: cols.next()?.into(),
            ..Cached::default()
        };
        for pos in &mut item.positions {
            *pos = cols.next()?.parse().ok()?;
        }
        let n = cols.next()?.parse::<usize>().ok()?;
        item.partial = cols.next()? == "1";
        if preview && n > 1 {
            // The last call says how full the chat is.
            rows.nth(n - 2)?;
            item.partial = true;
        }
        for _ in 0..if preview { n.min(1) } else { n } {
            let mut c = rows.next()?.split('\t');
            let at = c.next()?.parse().ok()?;
            let model = c.next()?.into();
            let key = match c.next()? {
                "" => None,
                k => Some(k.parse().ok()?),
            };
            let tokens = Tokens {
                input: c.next()?.parse().ok()?,
                output: c.next()?.parse().ok()?,
                read: c.next()?.parse().ok()?,
                write: c.next()?.parse().ok()?,
                total: c.next()?.parse().ok()?,
                hour: c.next()?.parse().ok()?,
            };
            item.calls.push(Call {
                at,
                model,
                key,
                tokens,
            });
        }
        map.insert(id, item);
    }
    Some(map)
}

pub fn save<'a>(path: &Path, items: impl Iterator<Item = (u64, &'a Log)>) -> io::Result<()> {
    let mut body = String::new();
    for (id, log) in items {
        if log.skipped != 0 {
            continue;
        }
        let [a, b, c, d] = log.positions;
        let _ = writeln!(
            body,
            "{id}\t{}\t{}\t{a}\t{b}\t{c}\t{d}\t{}\t{}",
            log.last,
            log.model,
            log.calls.len(),
            u8::from(log.partial)
        );
        for call in &log.calls {
            let t = call.tokens;
            let _ = write!(body, "{}\t{}\t", call.at, call.model);
            if let Some(k) = call.key {
                let _ = write!(body, "{k}");
            }
            let _ = writeln!(
                body,
                "\t{}\t{}\t{}\t{}\t{}\t{}",
                t.input, t.output, t.read, t.write, t.total, t.hour
            );
        }
        if body.len() as u64 > LIMIT - 64 {
            return Ok(());
        }
    }
    let sum = hash(body.as_str());
    let _ = write!(body, "!{sum}");
    atomic(path, body.as_bytes())
}

pub fn atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Geçersiz dizin"))?;
    fs::create_dir_all(parent)?;
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    let result = f.write_all(data).and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn indexes_of_older_versions_go_when_nobody_writes_them_any_more() {
        let dir = env::temp_dir().join(format!("hmux-sweep-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let of = "0123456789abcdef";
        let put = |name: String, days: u64| {
            let file = fs::File::create(dir.join(&name)).unwrap();
            let age = Duration::from_secs(days * 24 * 60 * 60);
            file.set_modified(SystemTime::now() - age).unwrap();
            name
        };
        let gone = [
            put(format!("v1-{of}.idx"), 8),
            put(format!("v5-{of}.preview"), 30),
        ];
        let kept = [
            // A program of before is still in use.
            put(format!("v5-{of}.idx"), 2),
            put(format!("v{VERSION}-{of}.idx"), 90),
            put(format!("v{}-{of}.idx", VERSION + 1), 90),
            // Not one of these.
            put("v1-notes.idx".into(), 90),
            put(format!("v1-{of}.txt"), 90),
            put("window.json".into(), 90),
        ];
        sweep(&dir.join(format!("v{VERSION}-{of}.idx")));
        assert!(gone.iter().all(|name| !dir.join(name).exists()));
        assert!(kept.iter().all(|name| dir.join(name).exists()));
        fs::remove_dir_all(&dir).unwrap();
    }
}
