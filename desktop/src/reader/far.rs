//! The files of a project on another computer. The program over there names them and reads
//! them; this side keeps the last list, so that the tree is there at once the next time.
use super::{
    Act,
    load::{self, Page, Stamp, Why},
};
use crate::{
    app::{App, Msg, Tab, blocking},
    fast_cache,
    remote::Channel,
    ssh::{
        Pipe,
        files::{FIRST, next},
    },
};
use huddlemux_core::{
    files::{Files, pack},
    model::safe_id,
    remote::bridge::{
        fetch,
        files::{PIECE, decode},
        tree::FEATURE,
    },
};
use iced::Task;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

/// A list with the stamp that the other computer knows it by.
pub type Listed = (String, Arc<Files>);
const CLOSED: &str = "Bağlantı kesildi. Yeniden bağlanınca dosyalar açılır.";
const ODD: &str = "Uzak bilgisayar dosyayı eksik gönderdi. Yeniden dene.";
const STRANGE: &str = "Uzak bilgisayarın gönderdiği dosya listesi okunamadı. Yeniden dene.";
const AWAY: &str = "Önce bağlan";
const BEHIND: &str = "Uzak bilgisayarda Huddlemux’u güncelle";

/// Stands for the folder of a project on another computer. No path begins like this.
pub(crate) fn ground(space: &str) -> PathBuf {
    PathBuf::from(format!("ssh:{space}"))
}
/// The project on another computer that a folder stands for.
pub(crate) fn space_of(dir: &Path) -> Option<&str> {
    dir.to_str()?.strip_prefix("ssh:")
}
fn ask(pipe: &Pipe, root: &str, op: &str, mut request: Value) -> Result<Value, String> {
    request["op"] = json!(op);
    request["project"] = json!(root);
    match pipe.exchange(request) {
        Err(_) if pipe.closed() => Err(CLOSED.into()),
        reply => reply.map(|(_, reply)| reply),
    }
}
/// The list of the other computer, from what it told about `known`.
fn heard(told: &Value, known: Option<&Listed>) -> Option<Listed> {
    let word = |key: &str| told[key].as_str();
    let stamp = word("stamp").filter(|stamp| safe_id(stamp))?.to_owned();
    if told["same"] == true {
        return known.filter(|(old, _)| *old == stamp).cloned();
    }
    let paths = match word("all") {
        Some(all) => pack::unpack(all)?,
        None => pack::since(&known?.1, word("came")?, word("went")?)?,
    };
    let truncated = told["some"] == true;
    Some((stamp, Arc::new(Files { paths, truncated })))
}
/// Runs on a worker. The list of an earlier run saves most of the way.
fn list(
    pipe: &Arc<Pipe>,
    (root, space): (&str, &str),
    known: Option<Listed>,
) -> Result<Listed, String> {
    let known = known.or_else(|| fast_cache::load_files(space));
    let ask = |stamp: &str| {
        let ask = json!({"op":FEATURE,"project":root,"action":"list","known":stamp});
        match pipe.clone().suite_request(ask) {
            Err(_) if pipe.closed() => Err(CLOSED.to_owned()),
            reply => reply.map(|(_, reply)| reply),
        }
    };
    let stamp = known.as_ref().map_or("", |(stamp, _)| stamp);
    let told = ask(stamp)?;
    let new = match heard(&told, known.as_ref()) {
        Some(new) => new,
        None if stamp.is_empty() => return Err(STRANGE.into()),
        None => heard(&ask("")?, None).ok_or(STRANGE)?,
    };
    if new.0 != stamp {
        fast_cache::save_files(space.to_owned(), new.clone())
    }
    Ok(new)
}
/// Runs on a worker. None when the file is as `known` tells, or nobody wants it any more.
fn page(
    pipe: &Pipe,
    root: &str,
    name: &str,
    known: Option<&Stamp>,
    stop: &AtomicBool,
) -> Option<Result<Page, Why>> {
    let known = match known {
        Some(Stamp::There(stamp)) => stamp,
        _ => "",
    };
    match brought(pipe, root, name, known, stop) {
        Ok(page) => page.map(Ok),
        Err(why) => Some(Err(why.into())),
    }
}
fn brought(
    pipe: &Pipe,
    root: &str,
    name: &str,
    known: &str,
    stop: &AtomicBool,
) -> Result<Option<Page>, String> {
    let most = load::most(name);
    let read = json!({"action":"read","name":name,"known":known,"most":most});
    let told = ask(pipe, root, FEATURE, read)?;
    if told["same"] == true {
        return Ok(None);
    }
    let stamp = told["stamp"].as_str().unwrap_or_default().to_owned();
    let size = told["size"].as_u64().ok_or(ODD)?;
    let page = |bytes| Ok(Some(load::brought(name, stamp, size, bytes)));
    if size > most {
        return page(None);
    }
    if let Some(data) = told["data"].as_str() {
        return page(Some(
            decode(data).filter(|b| b.len() as u64 <= most).ok_or(ODD)?,
        ));
    }
    let id = told["file"].as_str().filter(|id| safe_id(id)).ok_or(ODD)?;
    let bytes = pieces(pipe, root, (id, size), stop);
    if !matches!(&bytes, Ok(Some(_))) && !pipe.closed() {
        let _ = ask(pipe, root, fetch::FEATURE, json!({"file":id,"drop":true}));
    }
    match bytes? {
        Some(bytes) => page(Some(bytes)),
        None => Ok(None),
    }
}
/// A longer file, one piece after the other. None: nobody wants it any more.
fn pieces(
    pipe: &Pipe,
    root: &str,
    (id, size): (&str, u64),
    stop: &AtomicBool,
) -> Result<Option<Vec<u8>>, String> {
    let (mut all, mut piece) = (Vec::with_capacity(size as usize), FIRST);
    while (all.len() as u64) < size {
        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        let (since, at) = (Instant::now(), all.len() as u64);
        let most = (piece.min(PIECE) as u64).min(size - at);
        let told = ask(
            pipe,
            root,
            fetch::FEATURE,
            json!({"file":id,"at":at,"most":most}),
        )?;
        let bytes = told["data"].as_str().and_then(decode).ok_or(ODD)?;
        if bytes.is_empty() || bytes.len() as u64 > most {
            return Err(ODD.into());
        }
        all.extend(bytes);
        piece = next(piece, since.elapsed())
    }
    Ok(Some(all))
}

impl App {
    /// What stands for the project of the open chat, on whichever computer it is.
    pub(crate) fn ground(&self) -> Option<PathBuf> {
        match &self.current().ssh {
            Some(s) => (!s.space.is_empty()).then(|| ground(&s.space)),
            None => self.folder(),
        }
    }
    /// The name of that project.
    pub(super) fn ground_name(&self) -> String {
        let dir = self.chat_dir();
        let name = dir.trim_end_matches(['/', '\\']);
        match &self.current().ssh {
            Some(_) => name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned(),
            None => crate::sidebar::order::folder_name(dir.as_ref()),
        }
    }
    /// An assistant works on its files.
    pub(super) fn ground_at_work(&self) -> bool {
        self.ground().is_some_and(|dir| self.works_at(&dir))
    }
    /// The same for a folder, or for what stands for one.
    pub(crate) fn works_at(&self, dir: &Path) -> bool {
        let Some(space) = space_of(dir) else {
            return self.at_work(dir);
        };
        let works = |t: &Tab| t.busy || t.helpers() > 0 || t.runs_there();
        let there = |t: &&Tab| t.ssh.as_ref().is_some_and(|s| s.space == space);
        self.tabs.iter().filter(there).any(works)
    }
    /// Why the files of the other computer cannot be read.
    pub(super) fn no_far_files(&self) -> Option<&'static str> {
        match self.ssh_link().filter(|link| !link.pipe.closed()) {
            None => Some(AWAY),
            Some(link) if !link.knows(FEATURE) => Some(BEHIND),
            Some(_) => None,
        }
    }
    /// The assistant of this chat reads files by the names that a message has, and they can be
    /// offered here.
    pub(crate) fn names_files(&self) -> bool {
        match self.current().ssh {
            Some(_) => self.no_far_files().is_none(),
            None => self.reads_files(),
        }
    }
    /// Asks for the list, and shows the last one until it is there.
    pub(crate) fn far_list(&mut self, at: PathBuf, known: Option<Listed>) -> Task<Msg> {
        let Some(space) = self.current().ssh.as_ref().map(|s| s.space.clone()) else {
            return Task::none();
        };
        let last = known.is_none().then(|| {
            let (at, space) = (at.clone(), space.clone());
            blocking(
                move || fast_cache::load_files(&space),
                move |found| Act::Kept(at.clone(), found).into(),
            )
        });
        let last = last.unwrap_or_else(Task::none);
        if let Some(why) = self.no_far_files() {
            let told = Act::Listed(at, Err(format!("{why}.")));
            return last.chain(Task::done(told.into()));
        }
        let Some(link) = self.ssh_link() else {
            return last;
        };
        let (pipe, root) = (link.pipe.clone(), link.root.clone());
        let asked = blocking(
            move || list(&pipe, (&root, &space), known),
            move |found| Act::Listed(at.clone(), found).into(),
        );
        Task::batch([last, asked])
    }
    /// Reads the open file there. One that was on its way before is not wanted any more.
    pub(super) fn read_there(
        &mut self,
        at: PathBuf,
        path: String,
        known: Option<Stamp>,
    ) -> Task<Msg> {
        self.reader.wanted.store(true, Ordering::Release);
        self.reader.wanted = Arc::default();
        let stop = self.reader.wanted.clone();
        if let Some(why) = self.no_far_files() {
            // What was read stays in view.
            let page = known.is_none().then(|| Err(format!("{why}.").into()));
            return Task::done(Act::Read(at, path, page).into());
        }
        let Some(link) = self.ssh_link() else {
            return Task::none();
        };
        let (pipe, root, name) = (link.pipe.clone(), link.root.clone(), path.clone());
        blocking(
            move || page(&pipe, &root, &name, known.as_ref(), &stop).map(|p| p.map(Arc::new)),
            move |page| Act::Read(at.clone(), path.clone(), page).into(),
        )
    }
    /// The path of a file as the computer of the chat writes it.
    pub(crate) fn whole_path(&self, path: &str) -> String {
        if self.current().ssh.is_none() {
            let dir = self.folder().unwrap_or_default();
            let path: PathBuf = dir.join(path).components().collect();
            return path.display().to_string();
        }
        let dir = self.chat_dir();
        match dir.contains('\\') {
            true => format!(
                "{}\\{}",
                dir.trim_end_matches('\\'),
                path.replace('/', "\\")
            ),
            false => format!("{}/{path}", dir.trim_end_matches('/')),
        }
    }
}

#[cfg(test)]
mod tests;
