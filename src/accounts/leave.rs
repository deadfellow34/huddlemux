//! Signing in and out of a further account, and taking it away. The assistant signs in and out
//! by itself. The chats of an account that goes stay to be read, unless the user wants them
//! gone as well.
use super::{Account, CARD, Entry, GONE, Shelf, ours};
use crate::{
    acp, cache,
    connection::Connection,
    discovery,
    model::Provider,
    storage::{self, Places, place},
    system,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// So long signing out may take, as it tells the service of it.
const WAIT: Duration = Duration::from_secs(20);
/// A folder that is on its way out has this in its name. The next one who comes by ends it.
const LEFT: &str = ".gone-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    In,
    Out,
}
/// The words with which the assistant signs in or out.
pub fn words(p: Provider, way: Way) -> &'static [&'static str] {
    match (p, way) {
        (Provider::Claude, Way::In) => &["auth", "login"],
        (Provider::Claude, Way::Out) => &["auth", "logout"],
        (_, Way::In) => &["login"],
        (_, Way::Out) => &["logout"],
    }
}
/// The folders in which the chats of an assistant are, and what it keeps for them.
fn chats(p: Provider) -> &'static [&'static str] {
    match p {
        Provider::Claude => &["projects", "tasks", "file-history"],
        _ => &["sessions", "archived_sessions", "session_index.jsonl"],
    }
}

/// What an account holds, for the question before it goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holds {
    pub chats: usize,
    pub bytes: u64,
}
impl Shelf {
    /// The folder for an account operation. A retained history may still
    /// be read, but a stale dialog must not sign in or remove it again.
    fn active_home(&self, p: Provider, id: Account) -> Result<PathBuf, String> {
        let home = self.checked(p, id)?;
        if self.entry(p, id).ok_or(GONE)?.closed() {
            return Err(super::CLOSED.into());
        }
        Ok(home)
    }
    /// The program of the assistant, ready to sign in to this account or out of it.
    pub fn signing(&self, p: Provider, id: Account, way: Way) -> Result<Command, String> {
        self.program(p, id, &self.dir(p, id), words(p, way))
    }
    /// The program of the assistant for this account, with these words and in this folder.
    pub fn program(
        &self,
        p: Provider,
        id: Account,
        dir: &Path,
        words: &[&str],
    ) -> Result<Command, String> {
        let home = self.active_home(p, id)?;
        let mut cmd = program(p, dir)?.command(dir)?;
        self.tell(&mut cmd, p, id, home, std::env::vars_os());
        cmd.args(words);
        Ok(cmd)
    }
    /// The same as a line to type in a terminal. The shells of Windows have no words for it
    /// that all of them know, there the terminal is opened instead.
    pub fn line(&self, p: Provider, id: Account, words: &[&str]) -> Option<String> {
        let mut line = format!("{} {}", p.bin(), words.join(" "));
        if !id.usual() {
            let (var, home) = (super::place(p)?.0, self.home(p, id)?);
            let home = home.to_str().filter(|_| cfg!(unix))?;
            line = format!("{var}='{}' {line}", home.replace('\'', r"'\''"))
        }
        Some(line)
    }
    pub fn sign_out(&self, p: Provider, id: Account) -> Result<(), String> {
        let cmd = self.signing(p, id, Way::Out)?;
        let done = acp::answer_of(cmd, false, WAIT);
        done.map(drop)
            .map_err(|_| format!("{p} bu hesaptan çıkamadı. Bağlantıyı ve programı kontrol et."))
    }
    /// So much would go if the chats go too.
    pub fn holds(&self, p: Provider, id: Account) -> Holds {
        let Ok(home) = self.checked(p, id) else {
            return Holds::default();
        };
        if p == Provider::Claude {
            let packed = self
                .places(id)
                .map_or(0, |places| places.vault().list().len());
            let look = place::look(&home.join(place::PROJECTS));
            return Holds {
                chats: look.chats.len() + packed,
                bytes: look.bytes,
            };
        }
        let folders = ["sessions", "archived_sessions"].map(|name| home.join(name));
        Holds {
            chats: folders.iter().map(|dir| logs(dir, DEEP).len()).sum(),
            bytes: folders.iter().map(|dir| place::size(dir, DEEP).0).sum(),
        }
    }
    fn places(&self, id: Account) -> Option<Places> {
        let places = Places {
            claude: self.claude.clone()?,
            own: self.own.clone(),
            managed: Vec::new(),
        };
        places.of(id)
    }
    /// Takes the account away. The chats stay to be read if `keep`. Gives a sentence when
    /// something of it may be left over.
    pub fn remove(&self, p: Provider, id: Account, keep: bool) -> Result<Option<String>, String> {
        let _account = self.hold_account(p, id)?;
        let home = self.active_home(p, id)?;
        let _held = self.quiet(p, &home)?;
        // Afterwards nothing could sign out here any more.
        let out = self.sign_out(p, id).err();
        let failed = |e: std::io::Error| format!("Hesap kaldırılamadı. {e}");
        // The displayed count can miss unreadable projects or newer log formats.
        // Only an explicit request to remove history permits erasing its files.
        match keep {
            true => self.close(p, id, &home).map_err(failed)?,
            false => self.erase(p, id).map_err(failed)?,
        }
        if p == Provider::Claude {
            crate::quota::forget(id)
        }
        Ok(out.map(|_| {
            format!("{p} çıkış yapamadı. Hesabın dosyaları silindi, ama giriş bilgisi bilgisayarın anahtar deposunda kalmış olabilir.")
        }))
    }
    /// The locks of its chats, so that none of them is open while they go.
    fn quiet(&self, p: Provider, home: &Path) -> Result<Vec<system::Lock>, String> {
        let recent = std::time::SystemTime::now() - storage::FRESH;
        let (connection, ids) = match p {
            Provider::Claude => {
                let look = place::look(&home.join(place::PROJECTS));
                let chats = look.chats.into_iter().filter(|chat| chat.last > recent);
                (Connection::Claude, chats.map(|chat| chat.id).collect())
            }
            _ => (Connection::Codex, threads(&home.join("sessions"), recent)),
        };
        let locks = ids
            .iter()
            .map(|id| system::session_lock_in(&self.own, connection, id));
        locks
            .collect::<Result<_, _>>()
            .map_err(|_| "Bu hesabın açık bir sohbeti var. Önce onu kapat.".into())
    }
    /// Only the chats stay. What signs in goes first, and the word that the account is closed
    /// comes last: whatever ends this early, it can be done again.
    fn close(&self, p: Provider, id: Account, home: &Path) -> std::io::Result<()> {
        let dir = self.dir(p, id);
        for item in fs::read_dir(home)? {
            let item = item?;
            let name = item.file_name();
            if !chats(p).iter().any(|kept| name == *kept) {
                gone(&item.path())?
            }
        }
        for item in fs::read_dir(&dir)? {
            let item = item?;
            let name = item.file_name();
            if name != super::HOME && name != CARD {
                gone(&item.path())?
            }
        }
        let old = self.entry(p, id).ok_or(std::io::ErrorKind::NotFound)?;
        self.write(&Entry {
            trouble: Some(super::CLOSED),
            ..old
        })
    }
    /// All of it goes, also what Huddlemux keeps of it elsewhere.
    fn erase(&self, p: Provider, id: Account) -> std::io::Result<()> {
        self.sweep();
        let vault = self.places(id).filter(|_| p == Provider::Claude);
        if let Some(places) = vault {
            gone(&self.own.join(format!("old-chats-{id}")))?;
            gone(&storage::choices(&places))?
        }
        let dir = self.dir(p, id);
        let nth = cache::hash((std::time::SystemTime::now(), id));
        let old = self.root().join(format!("{LEFT}{nth:016x}"));
        // With another name it is no account any more, however long the rest takes.
        fs::rename(&dir, &old)?;
        gone(&self.root().join("moved").join(id.to_string()))?;
        gone(&crate::allowance::kept::file(
            &self.own.join("quota"),
            (p, id),
        ))?;
        gone(&old)
    }
    /// What an interrupted run has left.
    fn sweep(&self) {
        for item in fs::read_dir(self.root()).into_iter().flatten().flatten() {
            if item.file_name().to_string_lossy().starts_with(LEFT) && ours(&item.path()) {
                let _ = fs::remove_dir_all(item.path());
            }
        }
    }
    /// The account is there and no chat can begin with it any more: say what to do.
    pub fn open(&self, p: Provider, id: Account) -> Result<Entry, String> {
        let entry = self.entry(p, id).ok_or(GONE)?;
        entry.trouble.map_or(Ok(entry), |why| Err(why.into()))
    }
}
#[cfg(not(test))]
fn program(p: Provider, dir: &Path) -> Result<discovery::LaunchSpec, String> {
    discovery::resolve(p, dir)
}
/// A test never signs anybody out: it has a program of its own, or none.
#[cfg(test)]
fn program(_: Provider, _: &Path) -> Result<discovery::LaunchSpec, String> {
    #[cfg(unix)]
    if let Some(path) = super::tests::PROGRAM.with(|own| own.borrow().clone()) {
        return Ok(discovery::LaunchSpec::given(&path));
    }
    Err("Bu testte program yok.".into())
}
/// Deletes this and nothing that a link in it leads to.
fn gone(path: &Path) -> std::io::Result<()> {
    let done = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        // A link to a folder is a folder for Windows.
        Ok(_) => fs::remove_file(path).or_else(|e| fs::remove_dir(path).map_err(|_| e)),
        Err(e) => Err(e),
    };
    match done {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}
/// So deep Codex puts its logs: a folder for the year, the month and the day.
const DEEP: usize = 6;
fn logs(dir: &Path, deep: usize) -> Vec<PathBuf> {
    let items = fs::read_dir(dir).into_iter().flatten().flatten();
    let below = items.flat_map(|item| match item.file_type() {
        Ok(kind) if kind.is_dir() && deep > 0 => logs(&item.path(), deep - 1),
        Ok(kind) if kind.is_file() => vec![item.path()],
        _ => Vec::new(),
    });
    below
        .filter(|path| path.extension().is_some_and(|end| end == "jsonl"))
        .collect()
}
/// The chats of Codex that somebody has used since. The name of a log ends with the chat.
fn threads(dir: &Path, since: std::time::SystemTime) -> Vec<String> {
    let used = |path: &PathBuf| {
        let at = fs::metadata(path).and_then(|meta| meta.modified());
        at.is_ok_and(|at| at > since)
    };
    let id = |path: PathBuf| {
        let name = path.file_stem()?.to_str()?;
        let id = name.get(name.len().checked_sub(36)?..)?;
        place::chat_id(id).then(|| id.to_owned())
    };
    logs(dir, DEEP)
        .into_iter()
        .filter(used)
        .filter_map(id)
        .collect()
}
