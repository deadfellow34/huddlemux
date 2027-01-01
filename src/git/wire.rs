//! What a computer tells another one about a repository: how the branch stands, which files
//! changed and which commits led here.
//!
//! Both ends may have different versions. Fields are only ever added, and the reader does
//! without what it does not find. All that was read is untrusted, like the names themselves.
use super::{
    Path, Result,
    log::{self, Entry, Found, Whole},
    mine::Mine,
    run::Place,
    status::{self, Bulk, Change, Head, Kind, Operation, Status},
};
use crate::json::{Value, quote};

pub mod errand;

/// As many files travel at most. The list says when some are missing.
const FILES: usize = 2000;
/// As many commits at once.
const COMMITS: u32 = 60;
/// And as many of one chat.
const OWN: usize = 500;
/// Letters of the reason why the work of a chat is not known.
const REASON: usize = 300;
const KINDS: [(Kind, &str); 7] = [
    (Kind::Modified, "modified"),
    (Kind::Added, "added"),
    (Kind::Deleted, "deleted"),
    (Kind::Renamed, "renamed"),
    (Kind::Untracked, "untracked"),
    (Kind::Conflict, "conflict"),
    (Kind::Type, "type"),
];
const BULKS: [(Bulk, &str); 3] = [
    (Bulk::Pdf, "pdf"),
    (Bulk::Binary, "binary"),
    (Bulk::Long, "long"),
];
const OPERATIONS: [(Operation, &str); 6] = [
    (Operation::Merge, "merge"),
    (Operation::Rebase, "rebase"),
    (Operation::CherryPick, "cherry-pick"),
    (Operation::Revert, "revert"),
    (Operation::Bisect, "bisect"),
    (Operation::Am, "am"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// Without its root: that is a folder of the other computer.
    pub status: Status,
    /// See `below`.
    pub below: String,
    /// Newest first. Only there when somebody asked for them.
    pub past: Vec<Entry>,
    /// There are older commits.
    pub more: bool,
    /// An answer about one file does not tell it.
    pub whole: Option<Whole>,
    /// What the chat that asked has done itself, or why nobody can tell. Only there when it
    /// wanted to know.
    pub mine: Option<Result<Mine>>,
    /// Only names were told. The kinds and counts of the files mean nothing.
    pub bare: bool,
}

/// The way from the root of a repository to a folder of it, with a slash at its end. Empty
/// for the root itself.
pub fn below(root: &Path, dir: &Path) -> Option<String> {
    let (root, dir) = (root.canonicalize().ok()?, dir.canonicalize().ok()?);
    let way = dir.strip_prefix(root).ok()?.to_str()?;
    let way = if cfg!(windows) {
        way.replace('\\', "/")
    } else {
        way.to_owned()
    };
    Some(if way.is_empty() { way } else { way + "/" })
}

impl View {
    /// `past` asks for the commits after so many newer ones.
    pub fn read(dir: &Path, past: Option<u32>) -> Result<Self> {
        Self::filtered(dir, past, &log::Filter::default())
    }
    pub fn filtered(dir: &Path, past: Option<u32>, filters: &log::Filter) -> Result<Self> {
        let mut view = Self::whole(status::status(dir)?, dir);
        if let Some(skip) = past {
            view.past = log::filtered(dir, skip, COMMITS + 1, filters)?;
            view.more = view.past.len() > COMMITS as usize;
            view.past.truncate(COMMITS as usize)
        }
        Ok(view)
    }
    /// The same as `of` with what the branch brings.
    pub fn whole(status: Status, dir: &Path) -> Self {
        Self {
            // The state of the files is worth more than this.
            whole: log::whole(dir).unwrap_or_default(),
            ..Self::of(status, dir)
        }
    }
    /// A state that was just read, seen from a folder of the repository.
    pub fn of(mut status: Status, dir: &Path) -> Self {
        let below = below(&status.root, dir).unwrap_or_default();
        status.root = Default::default();
        Self {
            status,
            below,
            past: vec![],
            more: false,
            whole: None,
            mine: None,
            bare: false,
        }
    }
    /// The state on the computer of the repository, where it has a root again.
    pub fn here(&self, dir: &Path) -> Result<Status> {
        Ok(Status {
            root: Place::find(dir)?.root,
            ..self.status.clone()
        })
    }
    pub fn write(&self) -> String {
        let s = &self.status;
        let (head, name) = match &s.head {
            Head::Branch(name) => ("branch", name),
            Head::Detached(id) => ("detached", id),
            Head::Unborn(name) => ("unborn", name),
        };
        let maybe = |text: &Option<String>| text.as_deref().map_or("null".into(), quote);
        let operation = s.operation.and_then(|now| word(&OPERATIONS, now));
        // What somebody has changed must not be cut off behind new files, and a new file not
        // behind a folder full of them.
        let mut changes: Vec<_> = s.changes.iter().collect();
        changes.sort_by_key(|c| (c.kind == Kind::Untracked, !c.within.is_empty()));
        let changes: Vec<_> = changes.into_iter().take(FILES).map(change).collect();
        let past: Vec<_> = self.past.iter().map(entry).collect();
        let whole = self.whole.as_ref().map_or("null".into(), |w| {
            let (main, base) = (quote(&w.main), quote(&w.base));
            let (commits, behind) = (w.commits, w.behind);
            format!(r#"{{"main":{main},"base":{base},"commits":{commits},"behind":{behind}}}"#)
        });
        let mine = self.mine.as_ref().map_or(String::new(), |mine| {
            let mine = match mine {
                Ok(mine) => mine,
                Err(why) => return format!(r#","unknown":{}"#, quote(why)),
            };
            let commits: Vec<_> = mine.commits.iter().take(OWN).map(entry).collect();
            let files: Vec<_> = mine.files.iter().take(FILES).map(|f| quote(f)).collect();
            let (commits, files) = (commits.join(","), files.join(","));
            format!(r#","mine":{{"commits":[{commits}],"files":[{files}]}}"#)
        });
        format!(
            r#"{{"head":"{head}","name":{},"oid":{},"upstream":{},"gone":{},"ahead":{},"behind":{},"remote":{},"default":{},"operation":{},"cut":{},"below":{},"changes":[{}],"past":[{}],"more":{},"whole":{whole}{mine}}}"#,
            quote(name),
            quote(&s.oid),
            maybe(&s.upstream),
            s.gone,
            s.ahead,
            s.behind,
            maybe(&s.remote),
            s.default,
            maybe(&operation.map(Into::into)),
            s.truncated || s.changes.len() > FILES,
            quote(&self.below),
            changes.join(","),
            past.join(","),
            self.more
        )
    }
    pub fn parse(v: &Value) -> Option<Self> {
        let name = v["name"].text().to_owned();
        let head = match v["head"].text() {
            "branch" => Head::Branch(name),
            "detached" => Head::Detached(name),
            "unborn" => Head::Unborn(name),
            _ => return None,
        };
        let maybe = |v: &Value| Some(v.text().to_owned()).filter(|text| !text.is_empty());
        let number = |v: &Value| v.number().unwrap_or_default();
        let rows = v["changes"].items();
        let changes: Vec<_> = rows.iter().take(FILES).filter_map(changed).collect();
        Some(Self {
            status: Status {
                root: Default::default(),
                head,
                oid: v["oid"].text().into(),
                upstream: maybe(&v["upstream"]),
                gone: v["gone"].yes(),
                ahead: number(&v["ahead"]),
                behind: number(&v["behind"]),
                remote: maybe(&v["remote"]),
                default: v["default"].yes(),
                operation: named(&OPERATIONS, v["operation"].text()),
                truncated: v["cut"].yes() || changes.len() < rows.len(),
                changes,
            },
            below: v["below"].text().into(),
            past: v["past"].items().iter().filter_map(commit).collect(),
            more: v["more"].yes(),
            whole: whole(&v["whole"]),
            mine: own(v),
            bare: false,
        })
    }
    /// What a computer up to 0.9.3 tells: the first line of `git status --branch` and the
    /// names of the files.
    pub fn plain(line: &str, names: &[String]) -> Self {
        let fresh = ["No commits yet on ", "Initial commit on "];
        let fresh = fresh.iter().find_map(|words| line.strip_prefix(words));
        let (name, there) = match fresh.unwrap_or(line).split_once("...") {
            Some((name, there)) => (name, Some(there)),
            None => (fresh.unwrap_or(line), None),
        };
        let (upstream, state) = match there.map(|t| t.split_once(' ').unwrap_or((t, ""))) {
            Some((upstream, state)) => (Some(upstream.to_owned()), state),
            None => (None, ""),
        };
        let count = |word: &str| {
            let rest = state.split_once(word).map_or("", |(_, rest)| rest);
            let end = rest.find(|c: char| !c.is_ascii_digit());
            rest[..end.unwrap_or(rest.len())].parse().unwrap_or(0)
        };
        let head = match (fresh, name) {
            (Some(_), name) => Head::Unborn(name.into()),
            (None, "" | "HEAD (no branch)") => Head::Detached(String::new()),
            (None, name) => Head::Branch(name.into()),
        };
        let file = |name: &String| Change {
            path: name.clone(),
            from: String::new(),
            kind: Kind::Modified,
            staged: false,
            unstaged: true,
            added: None,
            removed: None,
            bulk: None,
            within: String::new(),
        };
        let remote = upstream.as_deref().and_then(|u| u.split_once('/'));
        Self {
            status: Status {
                root: Default::default(),
                oid: if fresh.is_some() { "" } else { "?" }.into(),
                gone: state.contains("gone"),
                ahead: count("ahead "),
                behind: count("behind "),
                remote: remote.map(|(remote, _)| remote.into()),
                default: false,
                operation: None,
                changes: names.iter().map(file).collect(),
                truncated: false,
                upstream,
                head,
            },
            below: String::new(),
            past: vec![],
            more: false,
            whole: None,
            mine: None,
            bare: true,
        }
    }
}

/// What the chat did, or the reason why that is not known. Older computers tell none.
fn own(view: &Value) -> Option<Result<Mine>> {
    let why = view["unknown"].text().trim();
    let why = (!why.is_empty()).then(|| {
        let plain = why.chars().filter(|c| !c.is_control());
        Err(plain.take(REASON).collect())
    });
    mine(&view["mine"]).map(Ok).or(why)
}
fn mine(v: &Value) -> Option<Mine> {
    let files = v["files"].items().iter().take(FILES).map(Value::text);
    let odd = |path: &&str| path.is_empty() || path.chars().any(char::is_control);
    v.exists().then(|| Mine {
        commits: v["commits"]
            .items()
            .iter()
            .take(OWN)
            .filter_map(commit)
            .collect(),
        files: files.filter(|path| !odd(path)).map(Into::into).collect(),
    })
}
fn word<T: PartialEq + Copy>(of: &[(T, &'static str)], what: T) -> Option<&'static str> {
    of.iter().find(|(k, _)| *k == what).map(|(_, word)| *word)
}
fn named<T: Copy>(of: &[(T, &str)], word: &str) -> Option<T> {
    of.iter().find(|(_, w)| *w == word).map(|(what, _)| *what)
}
fn change(c: &Change) -> String {
    let count = |n: Option<u32>| n.map_or("null".into(), |n| n.to_string());
    let bulk = c.bulk.map_or(String::new(), |(bulk, size)| {
        let bulk = word(&BULKS, bulk).unwrap_or_default();
        format!(r#","bulk":"{bulk}","size":{size}"#)
    });
    let within = match c.within.as_str() {
        "" => String::new(),
        folder => format!(r#","within":{}"#, quote(folder)),
    };
    format!(
        r#"{{"path":{},"from":{},"kind":"{}","staged":{},"unstaged":{},"added":{},"removed":{}{bulk}{within}}}"#,
        quote(&c.path),
        quote(&c.from),
        word(&KINDS, c.kind).unwrap_or_default(),
        c.staged,
        c.unstaged,
        count(c.added),
        count(c.removed)
    )
}
fn changed(v: &Value) -> Option<Change> {
    let path = v["path"].text();
    let odd = path.is_empty() || path.chars().any(char::is_control);
    (!odd).then(|| Change {
        path: path.into(),
        from: v["from"].text().into(),
        kind: named(&KINDS, v["kind"].text()).unwrap_or(Kind::Modified),
        staged: v["staged"].yes(),
        unstaged: v["unstaged"].yes(),
        added: v["added"].number(),
        removed: v["removed"].number(),
        bulk: named(&BULKS, v["bulk"].text()).zip(v["size"].number()),
        // Only a folder that the file really is in.
        within: Some(v["within"].text())
            .filter(|folder| {
                path.strip_prefix(folder)
                    .is_some_and(|p| p.starts_with('/'))
            })
            .unwrap_or_default()
            .into(),
    })
}
fn entry(e: &Entry) -> String {
    format!(
        r#"{{"id":{},"subject":{},"author":{},"at":{},"merge":{},"unsent":{}}}"#,
        quote(&e.id),
        quote(&e.subject),
        quote(&e.author),
        e.at,
        e.merge,
        e.unsent
    )
}
/// The commits that a search has found.
pub fn found(found: &Found) -> String {
    let commits: Vec<_> = found.commits.iter().map(entry).collect();
    format!(
        r#"{{"commits":[{}],"more":{},"cut":{}}}"#,
        commits.join(","),
        found.more,
        found.cut
    )
}
pub fn read_found(v: &Value) -> Found {
    Found {
        commits: v["commits"].items().iter().filter_map(commit).collect(),
        more: v["more"].yes(),
        cut: v["cut"].yes(),
    }
}
/// Whether a text is an id. Everything else could be read as an option.
fn id(text: &str) -> bool {
    (7..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
}
fn whole(v: &Value) -> Option<Whole> {
    let (main, base) = (v["main"].text(), v["base"].text());
    (id(base) && !main.is_empty()).then(|| Whole {
        main: main.into(),
        base: base.into(),
        commits: v["commits"].number().unwrap_or_default(),
        behind: v["behind"].number().unwrap_or_default(),
    })
}
fn commit(v: &Value) -> Option<Entry> {
    let id = v["id"].text();
    self::id(id).then(|| Entry {
        id: id.into(),
        subject: v["subject"].text().into(),
        author: v["author"].text().into(),
        at: v["at"].number().unwrap_or_default(),
        merge: v["merge"].yes(),
        unsent: v["unsent"].yes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{git::fixture::Repo, json};

    fn read(text: &str) -> Option<View> {
        View::parse(&json::parse(text.as_bytes()).unwrap())
    }

    #[test]
    fn what_is_told_arrives_whole() {
        let r = Repo::new();
        // Windows forbids double quotes on disk. The wire-only paths below
        // still exercise their JSON escaping on every platform.
        let quoted = if cfg!(windows) {
            "alt/iki 'üç'.txt"
        } else {
            "alt/iki \"üç\".txt"
        };
        r.write("alt/bir.txt", "bir\n");
        r.write(quoted, "iki\n");
        r.write("eski.txt", "eski ad\nikinci satır\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "İlk \"kayıt\""]);
        r.write("alt/bir.txt", "bir\niki\n");
        r.git(&["mv", "eski.txt", "yeni.txt"]);
        r.write(quoted, "");
        let view = View::read(&r.dir.join("alt"), Some(0)).unwrap();
        assert_eq!(view.below, "alt/");
        let back = read(&view.write()).unwrap();
        assert_eq!(back, view);
        assert_eq!(back.past[0].subject, "İlk \"kayıt\"");
        let find = |path: &str| back.status.changes.iter().find(|c| c.path == path);
        let moved = find("yeni.txt").unwrap();
        assert_eq!((moved.kind, &*moved.from), (Kind::Renamed, "eski.txt"));
        assert_eq!(find("alt/bir.txt").unwrap().added, Some(1));
        assert_eq!(find(quoted).unwrap().removed, Some(1));
        // Nothing of the folders of that computer travels.
        assert!(!view.write().contains(r.dir.to_str().unwrap()));
        assert!(View::read(&r.dir, None).unwrap().past.is_empty());
        assert_eq!(back.whole, None, "this is the main branch");
        // What a chat did itself comes along when it was asked for.
        assert_eq!(back.mine, None);
        let mut view = view;
        view.mine = Some(Ok(Mine {
            commits: view.past.clone(),
            files: vec!["alt/iki \"üç\".txt".into()],
        }));
        assert_eq!(read(&view.write()).unwrap(), view);
        view.mine = Some(Err("Kayıt \"uzun\".".into()));
        assert_eq!(read(&view.write()).unwrap(), view);
        let older = View::read(&r.dir, Some(1)).unwrap();
        assert!(
            older.past.len() == 1 && !older.more,
            "there are two commits"
        );
    }

    #[test]
    fn a_branch_as_a_whole_is_told_with_its_commits() {
        let r = Repo::new();
        let base = r.head();
        r.git(&["switch", "-q", "-c", "iş"]);
        r.write("a.txt", "değişti\n");
        r.commit("bir");
        r.git(&["switch", "-q", "main"]);
        for n in 0..2 {
            r.write("alt/b.txt", &format!("{n}\n"));
            r.commit("ana dal ilerledi");
        }
        r.git(&["switch", "-q", "iş"]);
        // With the commits or without them.
        for past in [Some(0), None] {
            let back = read(&View::read(&r.dir, past).unwrap().write()).unwrap();
            let told = back.whole.unwrap();
            assert_eq!((&*told.main, &told.base), ("main", &base));
            assert_eq!((told.commits, told.behind), (1, 2));
        }
        // The place to begin with is an id or nothing.
        let odd = r#"{"head":"branch","name":"iş","whole":{"main":"main","base":"--output=x"}}"#;
        assert_eq!(read(odd).unwrap().whole, None);
        assert_eq!(
            read(r#"{"head":"branch","name":"iş"}"#).unwrap().whole,
            None
        );
    }

    #[test]
    fn what_was_changed_travels_before_new_files() {
        let names: Vec<_> = (0..FILES + 5).map(|n| format!("a/{n}.pdf")).collect();
        let mut view = View::plain("main", &names);
        for change in &mut view.status.changes {
            change.kind = Kind::Untracked;
            change.within = "a".into();
            change.bulk = Some((Bulk::Pdf, 3))
        }
        let mut more = View::plain("main", &["y.rs".into(), "z.rs".into()]);
        more.status.changes[0].kind = Kind::Untracked;
        view.status.changes.append(&mut more.status.changes);
        let back = read(&view.write()).unwrap().status;
        assert!(back.truncated && back.changes.len() == FILES);
        let of = |name: &str| back.changes.iter().find(|c| c.path == name);
        assert_eq!(of("z.rs").unwrap().kind, Kind::Modified);
        assert_eq!(of("y.rs").unwrap().bulk, None);
        let first = of("a/0.pdf").unwrap();
        assert_eq!((first.bulk, &*first.within), (Some((Bulk::Pdf, 3)), "a"));
        // A folder that the file is not in, and a kind without a size.
        let odd = r#"{"head":"branch","name":"iş","changes":[{"path":"ab/c","within":"a","bulk":"pdf"}]}"#;
        let odd = read(odd).unwrap().status.changes.remove(0);
        assert_eq!((odd.bulk, &*odd.within), (None, ""));
    }

    #[test]
    fn a_long_list_says_that_it_was_cut() {
        let names: Vec<_> = (0..FILES + 1).map(|n| format!("{n}.txt")).collect();
        let back = read(&View::plain("main", &names).write()).unwrap();
        assert_eq!(back.status.changes.len(), FILES);
        assert!(back.status.truncated);
    }

    #[test]
    fn unknown_words_of_a_newer_version_do_no_harm() {
        let text = r#"{"head":"branch","name":"main","operation":"sequencer","more":[1],
            "changes":[{"path":"a.txt","kind":"copied","added":-4},{"path":"b\nc"},{"kind":"added"},7],
            "past":[{"id":"--output=x"},{"id":"abcdef0","subject":"iş"},null]}"#;
        let view = read(text).unwrap();
        assert_eq!(view.status.operation, None);
        let [file] = &view.status.changes[..] else {
            panic!("{:?}", view.status.changes)
        };
        assert_eq!((file.kind, file.added), (Kind::Modified, None));
        assert!(view.status.truncated, "files are missing");
        assert_eq!(view.past.len(), 1, "an id is never an option");
        assert_eq!(read(r#"{"head":"sonra"}"#), None);
        assert_eq!(read("{}"), None);
    }

    #[test]
    fn an_older_version_tells_the_branch_in_one_line() {
        let told = |line: &str| View::plain(line, &["a.txt".into()]).status;
        let s = told("iş/bir...origin/iş/bir [ahead 12, behind 3]");
        assert_eq!(s.head, Head::Branch("iş/bir".into()));
        assert_eq!(s.upstream.as_deref(), Some("origin/iş/bir"));
        assert_eq!((s.ahead, s.behind, s.gone), (12, 3, false));
        assert_eq!(s.remote.as_deref(), Some("origin"));
        let s = told("main...origin/main [behind 1]");
        assert_eq!((s.ahead, s.behind), (0, 1));
        assert!(told("main...origin/main [gone]").gone);
        let s = told("main");
        assert_eq!((s.upstream, s.remote), (None, None));
        let s = told("No commits yet on main...origin/main [gone]");
        assert_eq!(s.head, Head::Unborn("main".into()));
        assert!(s.oid.is_empty() && s.gone);
        assert_eq!(told("HEAD (no branch)").head, Head::Detached("".into()));
        assert_eq!(told("").head, Head::Detached("".into()));
    }
}
