//! Takes back what a turn changed, makes it again, or takes some turns back as one. First only
//! a look: every window can show it, also one on another computer. Nothing is written before
//! [`Plan::run`], and that looks at every file once more.
use super::{Link, Shelf, Turn, Watch, names, read_file, write_file};
use crate::{
    checkpoint::Checkpoint,
    git::snapshot::{FileChange, Restore, Snapshot, Store},
    json::{Value, quote},
    model::clean,
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

/// So many files are told, and how many there are.
const TOLD: usize = 200;
/// The lines that a merge shows, in characters.
const PREVIEW: usize = 2_000;
const BEFORE_ALL: &str = "Sohbette geri dönmeden önceki hal";
const BEFORE_ONE: &str = "Yanıtın dosyalarını geri almadan önceki hal";
const NONE_KEPT: &str = "Bu yanıtların değişiklik kaydı yok, dosyalar geri alınamıyor.";

/// A file that goes back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub file: FileChange,
    /// It was changed since as well. Both changes fit together, and this shows how.
    pub merge: Option<String>,
    /// It has line endings of both kinds, and they all become one kind.
    pub mixed: bool,
}
/// A file that stays as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stay {
    pub path: String,
    pub reason: String,
    /// The same for a question about this file alone.
    pub why: String,
}
/// What a plan would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub files: Vec<Row>,
    /// How many these are, and those that stay. A long list is told in part.
    pub count: usize,
    pub left: Vec<Stay>,
    pub stay: usize,
    /// Files that somebody changed between two of the turns. That goes too.
    pub between: Vec<String>,
}
impl Shown {
    fn of(plan: &Restore, between: &[String]) -> Self {
        let files = plan.files().iter().take(TOLD).map(|file| Row {
            merge: plan
                .merge_preview(&file.path)
                .map(|text| text.chars().take(PREVIEW).collect()),
            mixed: plan.mixed(file),
            file: file.clone(),
        });
        let left = plan.left().iter().take(TOLD).map(|left| Stay {
            path: left.path.clone(),
            reason: left.reason.into(),
            why: left.why().into(),
        });
        Self {
            files: files.collect(),
            count: plan.files().len(),
            left: left.collect(),
            stay: plan.left().len(),
            between: between.iter().take(TOLD).cloned().collect(),
        }
    }
    pub fn encode(&self) -> String {
        let files = self.files.iter().map(|row| {
            let merge = row
                .merge
                .as_deref()
                .map_or_else(|| "null".to_owned(), quote);
            format!("[{},{merge},{}]", write_file(&row.file), row.mixed)
        });
        let left = self.left.iter();
        let left = left.map(|l| names([&l.path, &l.reason, &l.why]));
        format!(
            r#"{{"files":[{}],"count":{},"left":[{}],"stay":{},"between":{}}}"#,
            files.collect::<Vec<_>>().join(","),
            self.count,
            left.collect::<Vec<_>>().join(","),
            self.stay,
            names(&self.between)
        )
    }
    pub fn read(v: &Value<'_>) -> Option<Self> {
        let files = v["files"].items().iter().map(|row| {
            let [file, merge, mixed] = row.items() else {
                return None;
            };
            Some(Row {
                file: read_file(file)?,
                merge: merge.exists().then(|| merge.text().to_owned()),
                mixed: mixed.yes(),
            })
        });
        let left = v["left"].items().iter().map(|row| {
            let [path, reason, why] = row.items() else {
                return None;
            };
            Some(Stay {
                path: path.text().into(),
                reason: reason.text().into(),
                why: why.text().into(),
            })
        });
        Some(Self {
            files: files.collect::<Option<_>>()?,
            count: v["count"].number()?,
            left: left.collect::<Option<_>>()?,
            stay: v["stay"].number()?,
            between: super::texts(&v["between"]),
        })
    }
}

/// A checked proposal.
#[derive(Clone, Debug)]
pub struct Plan {
    restore: Restore,
    pub shown: Shown,
    /// The change is made again.
    again: bool,
    /// Whose change it is.
    turns: Vec<Turn>,
}
/// What a plan has done.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub count: usize,
    /// A temporary folder that could not be deleted.
    pub rest: Option<PathBuf>,
    /// The turn as it is now. For some of them this is the record of the return itself, which
    /// can be taken back in its turn.
    pub turn: Turn,
}
impl Turn {
    /// The names of all its files.
    pub fn files_named(&self) -> BTreeSet<String> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }
    /// What a return did to the turns before it, as far as these files of it are meant.
    pub fn undoes(&self, paths: &BTreeSet<String>) -> Vec<(String, BTreeSet<String>)> {
        let told = |name: &str, f: &FileChange| f.path == name || f.from.as_deref() == Some(name);
        let meant = |name: &&String| {
            let own = self.files.iter().find(|f| told(name, f));
            own.is_none_or(|f| paths.contains(&f.path))
        };
        let of = self.of.iter();
        of.map(|(id, names)| (id.clone(), names.iter().filter(meant).cloned().collect()))
            .collect()
    }
}
/// To make a change again, the turn is read backwards: a file that it renamed goes by its old
/// name there, and by its new one in the turn.
fn named(file: &FileChange, again: bool) -> &String {
    file.from.as_ref().filter(|_| again).unwrap_or(&file.path)
}
impl Plan {
    /// One turn, or with `path` one file of it.
    pub fn one(
        store: &Store,
        turn: Turn,
        (before, after): &(Snapshot, Snapshot),
        path: Option<&str>,
        again: bool,
    ) -> Result<Self, String> {
        let meant = |f: &&FileChange| {
            path.is_none_or(|p| p == f.path) && turn.back.contains(&f.path) == again
        };
        let files = turn.files.iter().filter(meant);
        let paths: Vec<_> = files.map(|f| named(f, again).clone()).collect();
        if paths.is_empty() {
            return Err("Bu dosyanın değişikliği zaten öyle.".into());
        }
        let (from, to) = if again {
            (after, before)
        } else {
            (before, after)
        };
        let restore = Restore::selective(store, &turn.dir, from, to, &paths)?;
        Ok(Self {
            shown: Shown::of(&restore, &[]),
            restore,
            again,
            turns: vec![turn],
        })
    }
    /// All of these turns: the files go back to how they were before the first one.
    /// A turn without a record is not among them, and what it changed stays.
    pub fn several(
        shelf: &Shelf,
        store: &Store,
        dir: &Path,
        turns: Vec<Turn>,
    ) -> Result<Self, String> {
        let mut turns: Vec<_> = turns.into_iter().filter(|t| t.kept).collect();
        turns.sort_by(|a, b| a.id.cmp(&b.id));
        let link = |turn: &Turn| Ok((shelf.recall(store, turn)?, turn.names_back()));
        let links = turns
            .iter()
            .map(link)
            .collect::<Result<Vec<Link>, String>>()?;
        if links.is_empty() {
            return Err(NONE_KEPT.into());
        }
        let chain = store.chain(dir, &links)?;
        let files = store.changes(&chain.before, &chain.after)?;
        let paths: Vec<_> = files.into_iter().map(|f| f.path).collect();
        let restore = Restore::selective(store, dir, &chain.before, &chain.after, &paths)?;
        Ok(Self {
            shown: Shown::of(&restore, &chain.between),
            restore,
            again: false,
            turns,
        })
    }
    /// Writes the files: all of them, or none.
    pub fn run(self, shelf: &Shelf) -> Result<Done, String> {
        let again = self.again;
        let files = self.restore.files().iter();
        // Read backwards, a renamed file has the name of the turn as its old one.
        let paths: BTreeSet<_> = files.map(|f| named(f, again).clone()).collect();
        let (count, rest) = self.restore.run()?;
        let mut turn = self.turns.into_iter().next().unwrap_or_default();
        turn.mark(&paths, again);
        shelf.mark(&turn.id, &turn.dir, &paths, again);
        // A return went back or came again, and with it what it had done to the turns before.
        for (id, names) in turn.undoes(&paths) {
            shelf.mark(&id, &turn.dir, &names, !again)
        }
        Ok(Done { count, rest, turn })
    }
    /// The same, after the state before it has become a checkpoint: nothing is lost by it.
    /// `all`: the plan is about some turns.
    pub fn run_safe(
        self,
        home: &Path,
        shelf: &Shelf,
        store: &Arc<Store>,
        all: bool,
    ) -> Result<Done, String> {
        let label = if all { BEFORE_ALL } else { BEFORE_ONE };
        let dir = self.turns.first().map(|t| t.dir.clone());
        let dir = dir.unwrap_or_default();
        let files = self.restore.files().iter();
        let names = files.flat_map(|f| f.from.iter().chain([&f.path]).map(String::as_str));
        let saved = Checkpoint::capture_in(home, &dir, label).and_then(|saved| {
            let lacks = saved.lacks(&dir, names)?;
            lacks.map_or(Ok(()), |name| {
                Err(format!("{} okunamadığı için saklanamadı.", clean(name)))
            })
        });
        saved.map_err(|why| {
            format!("Önce anlık görüntü alınamadı, bu yüzden hiçbir dosyaya dokunulmadı. {why}")
        })?;
        match all {
            true => self.run_all(shelf, store),
            false => self.run(shelf),
        }
    }
    /// The same for some turns. What it does to the files is recorded like a turn, so that it
    /// can be taken back.
    pub fn run_all(self, shelf: &Shelf, store: &Arc<Store>) -> Result<Done, String> {
        let dir = self
            .turns
            .first()
            .map(|t| t.dir.clone())
            .unwrap_or_default();
        let watch = Watch::with(shelf.clone(), Ok(store.clone()), &dir);
        let mut watch = watch.ok_or("Geri alma kaydı başlatılamadı.")?;
        let left = self.restore.left().iter();
        let mut stay: BTreeSet<_> = left.map(|l| l.path.clone()).collect();
        // A file that stays had other names in the turns before.
        for file in self.turns.iter().rev().flat_map(|turn| &turn.files) {
            if let Some(from) = file.from.as_ref().filter(|_| stay.contains(&file.path)) {
                stay.insert(from.clone());
            }
        }
        for turn in &self.turns {
            let gone = |f: &&FileChange| {
                let names = f.from.iter().chain([&f.path]);
                !turn.back.contains(&f.path) && !names.into_iter().any(|n| stay.contains(n))
            };
            let paths = turn.files.iter().filter(gone).map(|f| f.path.clone());
            watch.turn.of.push((turn.id.clone(), paths.collect()))
        }
        let (count, rest) = self.restore.run()?;
        let (turn, _) = watch.end("", "");
        for (id, paths) in &turn.of {
            shelf.mark(id, &dir, &paths.iter().cloned().collect(), false)
        }
        Ok(Done { count, rest, turn })
    }
}
