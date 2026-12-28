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
};

pub fn hash(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}
pub fn path(cx: &Path, cl: &Path) -> Option<PathBuf> {
    if env::var_os("HUDDLEMUX_NO_CACHE").is_some() || env::var_os("ORTAK_NO_CACHE").is_some() {
        return None;
    }
    // Earlier indexes took "/clear" and notes of Claude Code for the first message of a chat,
    // and quick ones the first call for all that a chat has used.
    Some(crate::system::cache_dir()?.join(format!("v5-{:016x}.idx", hash((cx, cl)))))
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
