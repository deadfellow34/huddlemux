//! How the copies are told to a window. Both directions stand here, so that they fit.
use super::super::{Value, quote};
use crate::{
    git::copy::{Local, Look, Loose, Other, Removal, Start},
    model::clean,
};
use std::path::{Path, PathBuf};

/// Names in one answer. No project has more copies or files to choose from.
const MANY: usize = 200;
/// Characters of a name or a sentence of the other computer.
const LONG: usize = 4096;

/// Where a project stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// Git keeps it, so copies can be made.
    pub under: bool,
    /// The folder of the project that it is a copy of.
    pub home: Option<PathBuf>,
    /// The name under which that one is open here.
    pub project: Option<String>,
}
/// A copy as the list of all of them tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub dir: PathBuf,
    pub branch: Option<String>,
    /// Files with changes that no commit has. None: Git gave no answer.
    pub open: Option<usize>,
    /// Bytes, and whether that is all of them.
    pub size: (u64, bool),
}
/// A new copy that a window can enter by the name of its project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub project: String,
    pub dir: PathBuf,
    pub branch: String,
    /// Sentences about what did not come along as it was wished.
    pub lost: Vec<String>,
    pub left: Loose,
}
/// A copy that can go, and the word with which it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Going {
    pub token: String,
    pub dir: PathBuf,
    pub branch: Option<String>,
    pub ignored: Vec<String>,
    pub more: usize,
}

fn words(v: &Value<'_>) -> Option<String> {
    let text: String = clean(v.text()).chars().take(LONG).collect();
    (!text.is_empty()).then_some(text)
}
fn dir(v: &Value<'_>) -> Option<PathBuf> {
    words(v).map(PathBuf::from)
}
fn list(v: &Value<'_>) -> Vec<String> {
    v.items().iter().filter_map(words).take(MANY).collect()
}
fn count(v: &Value<'_>) -> usize {
    v.number().unwrap_or(0)
}
fn path(dir: &Path) -> String {
    quote(&dir.to_string_lossy())
}
fn maybe(text: Option<&str>) -> String {
    text.map_or_else(|| "null".into(), quote)
}
fn names(all: &[String]) -> String {
    let all: Vec<_> = all.iter().take(MANY).map(|name| quote(name)).collect();
    format!("[{}]", all.join(","))
}

impl Place {
    pub fn encode(&self) -> String {
        let home = self.home.as_deref().map_or_else(|| "null".into(), path);
        let project = maybe(self.project.as_deref());
        let under = self.under;
        format!(r#"{{"under":{under},"home":{home},"project":{project}}}"#)
    }
    pub fn read(v: &Value<'_>) -> Self {
        Self {
            under: v["under"].yes(),
            home: dir(&v["home"]),
            project: words(&v["project"]).filter(|id| crate::model::safe_id(id)),
        }
    }
}
fn other(o: &Other) -> String {
    let branch = maybe(o.branch.as_deref());
    format!(r#"{{"dir":{},"branch":{branch}}}"#, path(&o.dir))
}
pub(super) fn start(s: &Start, l: &Local) -> String {
    let others: Vec<_> = s.others.iter().take(MANY).map(other).collect();
    format!(
        r#"{{"here":{},"main":{},"changed":{},"comes":{},"others":[{}],"listed":{},"files":{},"left":{}}}"#,
        maybe(s.here.as_deref()),
        maybe(s.main.as_deref()),
        s.changed,
        s.comes,
        others.join(","),
        l.listed,
        names(&l.files),
        l.left
    )
}
pub fn read_start(v: &Value<'_>) -> (Start, Local) {
    let other = |v: &Value<'_>| {
        Some(Other {
            dir: dir(&v["dir"])?,
            branch: words(&v["branch"]),
        })
    };
    let others = v["others"].items().iter().filter_map(other).take(MANY);
    let start = Start {
        here: words(&v["here"]),
        main: words(&v["main"]),
        changed: count(&v["changed"]),
        comes: count(&v["comes"]),
        others: others.collect(),
    };
    let local = Local {
        listed: v["listed"].yes(),
        files: list(&v["files"]),
        left: count(&v["left"]),
    };
    (start, local)
}
fn loose(l: &Loose) -> String {
    format!(
        r#"{{"files":{},"left":{},"more":{}}}"#,
        l.files,
        names(&l.left),
        l.more
    )
}
fn read_loose(v: &Value<'_>) -> Loose {
    Loose {
        files: count(&v["files"]),
        left: list(&v["left"]),
        more: count(&v["more"]),
    }
}
/// `whole` says that the assistant can take all of its chat along.
pub(super) fn look(l: &Look, whole: bool) -> String {
    let (rest, why) = match &l.loose {
        Ok(rest) => (loose(rest), "null".into()),
        Err(why) => ("null".into(), quote(why)),
    };
    format!(
        r#"{{"dir":{},"branch":{},"here":{},"loose":{rest},"why":{why},"whole":{whole}}}"#,
        path(&l.dir),
        quote(&l.branch),
        maybe(l.here.as_deref())
    )
}
pub fn read_look(v: &Value<'_>) -> Option<(Look, bool)> {
    let look = Look {
        dir: dir(&v["dir"])?,
        branch: words(&v["branch"])?,
        here: words(&v["here"]),
        loose: words(&v["why"]).map_or_else(|| Ok(read_loose(&v["loose"])), Err),
    };
    Some((look, v["whole"].yes()))
}
impl Made {
    pub fn encode(&self) -> String {
        format!(
            r#"{{"project":{},"dir":{},"branch":{},"lost":{},"left":{}}}"#,
            quote(&self.project),
            path(&self.dir),
            quote(&self.branch),
            names(&self.lost),
            loose(&self.left)
        )
    }
    pub fn read(v: &Value<'_>) -> Option<Self> {
        Some(Self {
            project: words(&v["project"]).filter(|id| crate::model::safe_id(id))?,
            dir: dir(&v["dir"])?,
            branch: words(&v["branch"])?,
            lost: list(&v["lost"]),
            left: read_loose(&v["left"]),
        })
    }
}
pub(super) fn rows(home: &Path, all: &[Row]) -> String {
    let row = |r: &Row| {
        let open = r.open.map_or_else(|| "null".into(), |n| n.to_string());
        format!(
            r#"{{"dir":{},"branch":{},"open":{open},"size":{},"all":{}}}"#,
            path(&r.dir),
            maybe(r.branch.as_deref()),
            r.size.0,
            r.size.1
        )
    };
    let all: Vec<_> = all.iter().take(MANY).map(row).collect();
    format!(r#"{{"home":{},"copies":[{}]}}"#, path(home), all.join(","))
}
/// The folder of the project, and its copies.
pub fn read_rows(v: &Value<'_>) -> Option<(PathBuf, Vec<Row>)> {
    let row = |v: &Value<'_>| {
        Some(Row {
            dir: dir(&v["dir"])?,
            branch: words(&v["branch"]),
            open: v["open"].number(),
            size: (v["size"].number()?, v["all"].yes()),
        })
    };
    let rows = v["copies"].items().iter().filter_map(row);
    Some((dir(&v["home"])?, rows.take(MANY).collect()))
}
pub(super) fn going(token: &str, r: &Removal) -> String {
    let (ignored, more) = r.ignored();
    format!(
        r#"{{"token":{},"dir":{},"branch":{},"ignored":{},"more":{more}}}"#,
        quote(token),
        path(r.path()),
        maybe(r.branch()),
        names(ignored)
    )
}
impl Going {
    pub fn read(v: &Value<'_>) -> Option<Self> {
        Some(Self {
            token: words(&v["token"]).filter(|id| crate::model::safe_id(id))?,
            dir: dir(&v["dir"])?,
            branch: words(&v["branch"]),
            ignored: list(&v["ignored"]),
            more: count(&v["more"]),
        })
    }
}
