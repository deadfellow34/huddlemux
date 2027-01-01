//! Files that every window and program of Huddlemux writes. Whoever changes one holds its lock,
//! reads it again and puts only the own change in.
use super::{Lock, lock, private};
use crate::json::{self, Value};
use std::{fs, io, path::Path, thread, time::Duration};

/// How often a file is tried that another window has at this moment, and the pause between two
/// tries.
const TRIES: u32 = 400;
const PAUSE: Duration = Duration::from_millis(5);

/// Keeps the other windows from a file until it is written. They need it for a moment only.
pub fn hold(home: &Path, name: &str) -> Result<Lock, String> {
    let locks = home.join("locks");
    private(&locks).map_err(|e| e.to_string())?;
    let file = locks.join(format!("{name}.lock"));
    for _ in 0..TRIES {
        if let Ok(lock) = lock(&file, false) {
            return Ok(lock);
        }
        thread::sleep(PAUSE)
    }
    Err("Başka bir Huddlemux penceresi kaydediyor, yeniden dene.".into())
}
/// None when there is no such file. Nobody may write a new one in place of a file that only
/// could not be read.
pub fn text(file: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut tries = 0;
    loop {
        match fs::read(file) {
            Ok(text) => return Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            // Windows refuses it while another program puts a new one there.
            Err(_) if tries < 10 => {
                tries += 1;
                thread::sleep(PAUSE)
            }
            Err(e) => return Err(e),
        }
    }
}
/// The same for a list of ours in JSON. A damaged one is an error too: it would count as empty,
/// and the next change would be written over all that is left of it. `whole` says whether the
/// list stands where it has to.
pub fn record(
    file: &Path,
    whole: impl FnOnce(&Value<'_>) -> bool,
) -> Result<Option<Vec<u8>>, String> {
    let unread = |why: String| {
        let why = format!("{} {why}", file.display());
        let why = why.trim_end();
        format!("Liste okunamadı. Yeniden dene, olmazsa şu dosyayı düzelt ya da sil: {why}")
    };
    let Some(text) = text(file).map_err(|e| unread(e.to_string()))? else {
        return Ok(None);
    };
    if !json::parse(&text).is_some_and(|v| matches!(v, Value::Object(_)) && whole(&v)) {
        return Err(unread(String::new()));
    }
    Ok(Some(text))
}
