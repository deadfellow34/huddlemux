//! The sizes that were picked, by chat. The window, the terminal app and the program at the
//! other end of an SSH connection share the file of their computer, so a chat keeps its size
//! wherever it goes on.
use super::Size;
use crate::{
    connection::Connection,
    json::{self, Value, quote},
    system, time,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

const VERSION: u64 = 1;
/// The oldest ones make room for new ones.
const CHATS: usize = 1000;
const BYTES: u64 = 1024 * 1024;
const NAME: usize = 256;
/// The window waits for the file itself, and hears nobody meanwhile.
const PATIENCE: Duration = Duration::from_millis(400);
const UNSAVED: &str = "Bağlam boyutu saklanamadı, yalnızca bu oturumda geçerli.";

#[derive(Clone, Debug, PartialEq)]
struct Row {
    conn: Connection,
    id: String,
    /// The computer and project of a chat elsewhere. Empty for one of this computer.
    space: String,
    size: Size,
    at: i64,
}
#[derive(Debug, Default)]
struct Kept {
    /// What new chats of the terminal app begin with.
    usual: Vec<(Connection, Size)>,
    chats: Vec<Row>,
}
/// Where the sizes stand. Without a folder nothing is kept.
#[derive(Clone, Debug, Default)]
pub struct Shelf(Option<PathBuf>);

impl Shelf {
    pub fn home() -> Self {
        Self(system::own().ok())
    }
    pub fn at(dir: &Path) -> Self {
        Self(Some(dir.to_owned()))
    }
    pub fn of(&self, conn: Connection, id: &str, space: &str) -> Option<Size> {
        let kept = self.load();
        let row = kept.chats.iter().find(|r| r.is(conn, id, space));
        row.map(|r| r.size)
    }
    /// None forgets the chat.
    pub fn keep(
        &self,
        conn: Connection,
        id: &str,
        space: &str,
        size: Option<Size>,
    ) -> Result<(), String> {
        let real = |s: &str| s.len() <= NAME && !s.chars().any(char::is_control);
        if id.is_empty() || !real(id) || !real(space) {
            return Err(UNSAVED.into());
        }
        // Nothing to look up is as good as "by itself", but another computer has to hear it.
        let size = size.filter(|size| *size != Size::Auto || !space.is_empty());
        self.change(|kept| {
            let old = kept.chats.iter().position(|r| r.is(conn, id, space));
            if old.map(|i| kept.chats[i].size) == size {
                return false;
            }
            if let Some(i) = old {
                kept.chats.remove(i);
            }
            if let Some(size) = size {
                kept.chats.push(Row {
                    conn,
                    id: id.into(),
                    space: space.into(),
                    size,
                    at: time::now(),
                });
                let over = kept.chats.len().saturating_sub(CHATS);
                kept.chats.drain(..over);
            }
            true
        })
    }
    /// What new chats of the terminal app begin with.
    pub fn usual(&self, conn: Connection) -> Size {
        let kept = self.load();
        let row = kept.usual.iter().find(|(c, _)| *c == conn);
        row.map(|(_, size)| *size).unwrap_or_default()
    }
    pub fn keep_usual(&self, conn: Connection, size: Size) -> Result<(), String> {
        self.change(|kept| {
            kept.usual.retain(|(c, _)| *c != conn);
            if size != Size::Auto {
                kept.usual.push((conn, size))
            }
            true
        })
    }
    fn file(&self) -> Option<PathBuf> {
        Some(self.0.as_ref()?.join("context-sizes.json"))
    }
    fn load(&self) -> Kept {
        self.file()
            .and_then(|file| bytes(&file).ok().flatten())
            .and_then(|data| Kept::decode(&data, false))
            .unwrap_or_default()
    }
    /// Another window can write at the same time, so it is read again under a lock.
    fn change(&self, edit: impl FnOnce(&mut Kept) -> bool) -> Result<(), String> {
        let (Some(dir), Some(file)) = (&self.0, self.file()) else {
            return Ok(());
        };
        let write = || {
            system::private(dir).map_err(|e| e.to_string())?;
            let _lock = system::lock_within(&dir.join("context-sizes.lock"), PATIENCE)?;
            let mut kept = match bytes(&file).map_err(|e| e.to_string())? {
                Some(data) => match Kept::decode(&data, true) {
                    Some(kept) => kept,
                    // Valid JSON in an unfamiliar format can belong to a newer version.
                    None if json::parse(&data).is_some() => return Err(UNSAVED.to_owned()),
                    None => {
                        system::keep_damaged(&file, &data)?;
                        Kept::default()
                    }
                },
                None => Kept::default(),
            };
            if !edit(&mut kept) {
                return Ok(());
            }
            let encoded = kept.encode();
            if encoded.len() as u64 > BYTES {
                return Err(UNSAVED.to_owned());
            }
            system::atomic(&file, encoded.as_bytes()).map_err(|e| e.to_string())
        };
        write().map_err(|_: String| UNSAVED.into())
    }
}
fn bytes(file: &Path) -> io::Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        meta => meta?,
    };
    if !meta.is_file() || meta.len() > BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::read(file).map(Some)
}
impl Row {
    fn is(&self, conn: Connection, id: &str, space: &str) -> bool {
        self.conn == conn && self.id == id && self.space == space
    }
}
fn conn(name: &str) -> Option<Connection> {
    let all = [Connection::Codex, Connection::Claude];
    all.into_iter().find(|c| c.provider().bin() == name)
}
impl Kept {
    fn encode(&self) -> String {
        let name = |c: Connection| quote(c.provider().bin());
        let usual = self.usual.iter();
        let usual = usual.map(|(c, size)| format!("[{},{}]", name(*c), quote(&size.word())));
        let chats = self.chats.iter().map(|r| {
            format!(
                "[{},{},{},{},{}]",
                name(r.conn),
                quote(&r.id),
                quote(&r.space),
                quote(&r.size.word()),
                r.at
            )
        });
        format!(
            "{{\"version\":{VERSION},\"usual\":[{}],\"chats\":[\n{}\n]}}\n",
            usual.collect::<Vec<_>>().join(","),
            chats.collect::<Vec<_>>().join(",\n")
        )
    }
    fn decode(data: &[u8], for_write: bool) -> Option<Self> {
        let v = json::parse(data)?;
        if v["version"].number::<u64>()? != VERSION {
            return None;
        }
        let usual = |v: &Value<'_>| match v.items() {
            [c, size] => Some((conn(c.text())?, Size::parse(size.text())?)),
            _ => None,
        };
        let row = |v: &Value<'_>| match v.items() {
            [c, id, Value::String(space), size, at] if space.len() <= NAME => Some(Row {
                conn: conn(c.text())?,
                id: Some(id.text().to_owned()).filter(|s| !s.is_empty() && s.len() <= NAME)?,
                space: space.to_string(),
                size: Size::parse(size.text())?,
                at: at.number()?,
            }),
            _ => None,
        };
        let kept = Self {
            usual: v["usual"].items().iter().filter_map(usual).collect(),
            chats: v["chats"].items().iter().filter_map(row).collect(),
        };
        // Read the rows we understand, but never discard the rest on save.
        if for_write {
            for (key, count) in [("usual", kept.usual.len()), ("chats", kept.chats.len())] {
                if !matches!(&v[key], Value::Array(rows) if rows.len() == count) {
                    return None;
                }
            }
        }
        Some(kept)
    }
}
