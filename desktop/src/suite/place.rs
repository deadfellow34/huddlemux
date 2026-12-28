//! The files of the project in view, on this computer or behind its SSH connection. A file is
//! only written as somebody has seen it before.
use crate::{app::App, remote::Channel, ssh::Pipe};
use huddlemux_core::ops;
use serde_json::{Value, json};
use std::{
    fmt,
    path::PathBuf,
    sync::{Arc, Weak},
};

pub(super) const CLOSED: &str = "SSH bağlantısı kapalı. Önce yeniden bağlan.";

#[derive(Clone)]
pub enum Place {
    Here(PathBuf),
    /// The connection stays with its link: whoever keeps a place, as a preview does, would
    /// hold up all that waits until nobody else asks there.
    Far {
        pipe: Weak<Pipe>,
        root: String,
    },
}
impl fmt::Debug for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Here(dir) => f.debug_tuple("Here").field(dir).finish(),
            Self::Far { root, .. } => f.debug_tuple("Far").field(root).finish(),
        }
    }
}
/// What became of a file that should be written.
#[derive(Clone, Debug, PartialEq)]
pub enum Wrote {
    Done,
    /// It holds this already, so somebody has to say yes first.
    Asks(String),
}

impl Place {
    fn ask(pipe: &Weak<Pipe>, root: &str, mut req: Value) -> Result<Value, String> {
        let pipe = pipe.upgrade().filter(|p| !p.closed()).ok_or(CLOSED)?;
        req["op"] = json!("fs");
        req["project"] = json!(root);
        pipe.exchange(req).map(|(_, v)| v)
    }
    /// None: there is no such file.
    pub fn look(&self, path: &str) -> Result<Option<String>, String> {
        match self {
            Self::Here(dir) => ops::fs_look(dir, path),
            Self::Far { pipe, root } => {
                let v = Self::ask(pipe, root, json!({"action":"look","path":path}))?;
                Ok(v["content"].as_str().map(str::to_owned))
            }
        }
    }
    pub fn replace(&self, path: &str, old: Option<&str>, new: Option<&str>) -> Result<(), String> {
        match self {
            Self::Here(dir) => ops::fs_replace(dir, path, old, new),
            Self::Far { pipe, root } => {
                let req = json!({"action":"replace","path":path,"expected":old,"content":new});
                Self::ask(pipe, root, req).map(|_| ())
            }
        }
    }
    /// Writes a new file, or one that holds what `seen` says.
    pub fn write(&self, path: &str, seen: Option<&str>, text: &str) -> Result<Wrote, String> {
        if seen.is_none()
            && let Some(old) = self.look(path)?
        {
            return Ok(Wrote::Asks(old));
        }
        self.replace(path, seen, Some(text)).map(|()| Wrote::Done)
    }
}

impl App {
    /// Where files of the chat in view are written, or why they cannot be.
    pub(crate) fn write_place(&self) -> Result<Place, String> {
        let t = self.current();
        if t.ssh.is_none() {
            return match t.chat.cwd.as_os_str().is_empty() {
                false => Ok(Place::Here(t.chat.cwd.clone())),
                true => Err("Önce bir proje klasörü aç.".into()),
            };
        }
        let link = self.ssh_link().filter(|l| !l.pipe.closed());
        let link = link.ok_or(CLOSED)?;
        if !link.write {
            return Err("Uzak projeye dosya yazmak için önce yazmayı aç.".into());
        }
        // An older host would write over a file without a word.
        if !link.knows(ops::REPLACE) {
            return Err(
                "Uzak bilgisayardaki Huddlemux bu özelliği desteklemiyor. Önce orayı güncelle."
                    .into(),
            );
        }
        Ok(Place::Far {
            pipe: Arc::downgrade(&link.pipe),
            root: link.root.clone(),
        })
    }
}
