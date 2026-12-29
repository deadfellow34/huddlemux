//! The files of the project for a window: the list that a window over there would have, and one
//! of them to read. Nothing is written here, and nothing outside of the project is told.
//!
//! The window names the list that it has. While the connection stands, it gets what came and
//! went since then; a file comes only when it was written to since the window read it.
use super::{BAD, Value, fetch, files::encode, quote, slow::Asked};
use crate::files::{self, Files, pack};
use std::{
    io::Read,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

/// The operation, and the word in the answer to hello.
pub const FEATURE: &str = "project-files-v1";
/// Bytes of a file that come with the answer. More of them are asked for in pieces.
const ASIDE: u64 = 256 * 1024;

/// The list that the window got last.
type Last = Arc<Mutex<Option<Arc<Files>>>>;
#[derive(Default)]
pub struct Tree(Last);

/// Reads the list and says what is new to a window that knows the one with the stamp `known`.
fn list(dir: &Path, known: &str, last: &Last) -> Result<String, String> {
    let (files, whole) = pack::fitting(files::list(dir)?);
    let files = Arc::new(files);
    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
    let old = last.replace(files.clone());
    let stamp = pack::stamp(&files);
    if stamp == known {
        return Ok(format!(r#"{{"same":true,"stamp":{}}}"#, quote(&stamp)));
    }
    let old = old.filter(|old| pack::stamp(old) == known);
    let told = match pack::told(old.as_deref(), &files, whole) {
        pack::Told::Whole(all) => format!(r#""all":{}"#, quote(&all)),
        pack::Told::Since(_, came, went) => {
            format!(r#""came":{},"went":{}"#, quote(&came), quote(&went))
        }
    };
    Ok(format!(
        r#"{{"stamp":{},"some":{},{told}}}"#,
        quote(&stamp),
        files.truncated
    ))
}
/// One file, unless it is as the window knows it. More than `most` bytes stay here.
fn read(v: &Value<'_>, root: &Path, loans: &mut fetch::Loans) -> Result<String, String> {
    let (given, most) = (v["name"].text(), v["most"].number::<u64>().ok_or(BAD)?);
    let path = fetch::exact(given, root)?;
    // A pipe would wait for somebody who writes, so it is not even opened.
    let kind = path.metadata().map_err(|_| fetch::missing(given))?;
    if kind.is_dir() {
        return Err("Bu bir klasör, dosya değil.".into());
    }
    if !kind.is_file() {
        return Err("Bu tür bir dosya burada açılmıyor.".into());
    }
    let shut = |_| "Dosya uzak bilgisayarda okunamadı. İzinlerini denetle.".to_owned();
    let mut file = fetch::opened(&path).map_err(shut)?;
    let about = file.metadata().map_err(shut)?;
    let written = about.modified().ok();
    let written = written.and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok());
    let size = about.len();
    let stamp = format!("{size}-{}", written.map_or(0, |at| at.as_nanos()));
    if v["known"].text() == stamp {
        return Ok(r#"{"same":true}"#.into());
    }
    let told = format!(r#"{{"stamp":{},"size":{size}"#, quote(&stamp));
    if size > most.min(fetch::LARGEST) {
        return Ok(told + "}");
    }
    if size > ASIDE {
        let id = loans.lend(file, size)?;
        return Ok(format!(r#"{told},"file":{}}}"#, quote(&id)));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    let whole = file.by_ref().take(ASIDE).read_to_end(&mut bytes);
    whole.map_err(shut)?;
    Ok(format!(r#"{told},"data":"{}"}}"#, encode(&bytes)))
}
impl Tree {
    /// `loans` keeps a file that comes in pieces, and `slow` the list while Git makes it.
    pub(super) fn answer(
        &self,
        v: &Value<'_>,
        root: &Path,
        loans: &mut fetch::Loans,
        slow: &mut Asked,
    ) -> Result<String, String> {
        match v["action"].text() {
            "list" => {
                let (dir, last) = (root.to_owned(), self.0.clone());
                let known = v["known"].text().to_owned();
                slow.run(v, move || list(&dir, &known, &last))
            }
            "read" => read(v, root, loans),
            _ => Err(BAD.into()),
        }
    }
    /// The answer at once, for a test or a picture whose other computer is this one.
    pub fn at_once(
        &self,
        v: &Value<'_>,
        root: &Path,
        loans: &mut fetch::Loans,
    ) -> Result<String, String> {
        match v["action"].text() {
            "list" => list(root, v["known"].text(), &self.0),
            _ => self.answer(v, root, loans, &mut Asked::default()),
        }
    }
}

#[cfg(test)]
mod tests;
