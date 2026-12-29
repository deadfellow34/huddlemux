//! The commits of the current branch, and what one of them changed.
use super::remotes::{Remotes, main_branch};
use super::run::{self, Place};
use super::status::head;
use super::{Path, Result, together};
use crate::model::{safe, title};
use std::collections::{HashMap, HashSet};

mod search;
pub use search::{Found, Query, search};

/// As many are read at once at most.
const MOST: u32 = 200;
/// And as many when the ones of a chat are looked for among them.
const SEARCHED: u32 = 3000;
const FIELDS: usize = 7;
const FORMAT: &str = "--format=%H%x00%P%x00%ct%x00%an%x00%s%x00%at%x00%x00";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The full id.
    pub id: String,
    /// The first line. Cleaned but untrusted, like the name of the author.
    pub subject: String,
    pub author: String,
    /// When it was made, in seconds since 1970.
    pub at: i64,
    /// It has more than one parent.
    pub merge: bool,
    /// No branch of the remote has it, as far as we know. Never set without a remote.
    pub unsent: bool,
}

/// What a commit says after its first line, and what it changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub body: String,
    /// Compared with the first parent. Untrusted.
    pub patch: String,
    /// Some files are missing: without the lines of long ones the patch is still longer than
    /// 2 MiB. It ends with the last whole file.
    pub cut: bool,
}

/// What a branch brings since it left the main one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole {
    /// The main branch. Its name is untrusted.
    pub main: String,
    /// The newest commit that both have, by its full id.
    pub base: String,
    /// Commits since then that the main branch lacks.
    pub commits: u32,
    /// Commits of the main branch that are missing here.
    pub behind: u32,
}

/// None on the main branch itself, without one, and as long as both are the same.
pub fn whole(dir: &Path) -> Result<Option<Whole>> {
    let place = Place::find(dir)?;
    let root = &place.root;
    let (head, oid) = head(root)?;
    let Some(main) = main_branch(&place)?.filter(|_| !oid.is_empty()) else {
        return Ok(None);
    };
    if head.branch() == Some(&main.name) {
        return Ok(None);
    }
    let there = main.oid;
    // Two histories can have nothing in common.
    let Some(base) = run::maybe(root, &["merge-base", &there, &oid])? else {
        return Ok(None);
    };
    let sides = format!("{oid}...{there}");
    let counts = run::text(root, &["rev-list", "--left-right", "--count", &sides])?;
    let mut counts = counts.split_whitespace().map(|n| n.parse().unwrap_or(0));
    let commits = counts.next().unwrap_or_default();
    let behind = counts.next().unwrap_or_default();
    Ok((commits > 0 || behind > 0).then_some(Whole {
        main: main.name,
        base,
        commits,
        behind,
    }))
}

/// Newest first. `skip` leaves out what was read before.
pub fn log(dir: &Path, skip: u32, count: u32) -> Result<Vec<Entry>> {
    filtered(dir, skip, count, &Filter::default())
}

/// Author, calendar date, literal path, local branch and commit prefix.
pub type Filter = [String; 5];

pub fn filtered(dir: &Path, skip: u32, count: u32, filter: &Filter) -> Result<Vec<Entry>> {
    let [author, date, path, branch, commit] = filter;
    let place = Place::find(dir)?;
    let root = &place.root;
    let (head, mut oid) = head(root)?;
    if !branch.is_empty() {
        let reference = format!("refs/heads/{branch}");
        if run::maybe(root, &["check-ref-format", &reference])?.is_none() {
            return Err("Geçersiz dal adı.".into());
        }
        oid = run::text(root, &["rev-parse", "--verify", &reference])?;
    }
    if oid.is_empty() {
        return Ok(Vec::new());
    }
    let count = count.min(MOST);
    let branch = if branch.is_empty() {
        head.branch()
    } else {
        Some(branch.as_str())
    };
    let unsent = lacking(root, branch, &[&oid], skip.saturating_add(count))?;
    let mut git = run::local(root);
    git.arg("log").args(QUIET);
    if !author.is_empty() {
        git.args(["--fixed-strings", "--regexp-ignore-case"])
            .arg(format!("--author={author}"));
    }
    if !date.is_empty() {
        if date.len() != 10
            || !date.bytes().enumerate().all(|(i, c)| {
                if matches!(i, 4 | 7) {
                    c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            })
        {
            return Err("Tarih YYYY-AA-GG biçiminde olmalı.".into());
        }
        git.args([
            format!("--since={date} 00:00:00"),
            format!("--until={date} 23:59:59"),
        ]);
    }
    if !commit.is_empty() {
        known(commit)?;
        let id = run::text(
            root,
            &["rev-parse", "--verify", &format!("{commit}^{{commit}}")],
        )?;
        if !id.starts_with(&commit.to_ascii_lowercase())
            || run::gather(
                run::local(root).args(["merge-base", "--is-ancestor", &id, &oid]),
                vec![],
            )?
            .code
                != Some(0)
        {
            return Ok(Vec::new());
        }
        // --no-walk still traverses parents with some path filters.
        // Exclude the parents explicitly so a non-matching id returns no rows.
        oid = format!("{id}^!");
    }
    git.args([format!("--skip={skip}"), format!("--max-count={count}")])
        .args([FORMAT, &oid, "--"]);
    if !path.is_empty() {
        git.arg(path);
    }
    let mut list = Vec::new();
    entries(&mut git, &unsent, &mut |entry, _| list.push(entry))?;
    Ok(list)
}
/// The commits of all branches here since a moment, each with the time at which it was
/// written first. A rebase makes it anew and keeps that time.
pub(super) fn recent(dir: &Path, from: i64) -> Result<Vec<(Entry, i64)>> {
    let place = Place::find(dir)?;
    let root = &place.root;
    let (head, oid) = head(root)?;
    if oid.is_empty() {
        return Ok(Vec::new());
    }
    let unsent = lacking(root, head.branch(), &[&oid, "--branches"], SEARCHED)?;
    let mut git = run::local(root);
    git.arg("log")
        .args(QUIET)
        .args([
            format!("--max-age={from}"),
            format!("--max-count={SEARCHED}"),
        ])
        .args([FORMAT, &oid, "--branches", "--"]);
    let mut list = Vec::new();
    entries(&mut git, &unsent, &mut |entry, first| {
        list.push((entry, first))
    })?;
    Ok(list)
}
/// When these files last changed in the line of commits that is checked out, as far as that
/// was since a moment.
pub(super) fn committed(root: &Path, from: i64, paths: &[&str]) -> Result<HashMap<String, i64>> {
    let mut times = HashMap::new();
    // Windows takes no longer command.
    for some in paths.chunks(100) {
        let since = format!("--max-age={from}");
        let mut args = vec![
            "log",
            "-z",
            "--name-only",
            "--no-renames",
            "--format=%x01%ct",
            &since,
        ];
        args.extend(["--first-parent", "-m", "HEAD", "--"]);
        args.extend(some);
        let mut at = 0;
        // The newest comes first.
        for word in run::text(root, &args)?.split('\0') {
            let mut file = word.trim_start_matches('\n');
            if let Some(told) = file.strip_prefix('\u{1}') {
                let (time, rest) = told.split_once('\n').unwrap_or((told, ""));
                at = time.parse().unwrap_or_default();
                file = rest.trim_start_matches('\n')
            }
            if !file.is_empty() {
                times.entry(file.to_owned()).or_insert(at);
            }
        }
    }
    Ok(times)
}
/// Of the newest `most` commits from these on the ones that the remote lacks.
fn lacking(root: &Path, branch: Option<&str>, from: &[&str], most: u32) -> Result<HashSet<String>> {
    let settings = Remotes::read(root)?;
    let Some(remote) = settings.push(branch.unwrap_or_default()) else {
        return Ok(HashSet::new());
    };
    // Both lists have the same order, so no commit further back can matter.
    let most = format!("--max-count={most}");
    let known = settings.known(remote);
    let args = [&["rev-list", &most], from, &["--not", &known]].concat();
    Ok(run::text(root, &args)?.lines().map(Into::into).collect())
}
fn entries(
    git: &mut std::process::Command,
    unsent: &HashSet<String>,
    each: &mut dyn FnMut(Entry, i64),
) -> Result<()> {
    let mut row = Vec::<String>::new();
    run::records(git, &mut |field| {
        row.push(String::from_utf8_lossy(field).into_owned());
        if row.len() == FIELDS {
            each(self::row(&row, unsent), row[5].parse().unwrap_or_default());
            row.clear();
        }
        true
    })
}
/// A commit from the fields of `FORMAT`.
fn row(fields: &[String], unsent: &HashSet<String>) -> Entry {
    // Every row but the first starts with the line break that ends the one before.
    let id = fields[0].trim_ascii_start().to_owned();
    Entry {
        unsent: unsent.contains(&id),
        merge: fields[1].contains(' '),
        at: fields[2].parse().unwrap_or_default(),
        author: title(&fields[3]),
        subject: title(&fields[4]),
        id,
    }
}

/// `id` is one from `log`.
pub fn show(dir: &Path, id: &str) -> Result<Shown> {
    known(id)?;
    let root = Place::find(dir)?.root;
    let mut git = run::local(&root);
    git.args(["show", "--no-patch", "--format=%b"]);
    let body = answer(git.args(QUIET).args([id, "--"]))?;
    let (patch, cut) = together::gather(&|| {
        let mut git = run::local(&root);
        git.args(["-c", "log.showRoot=true", "show", "--format=", "--patch"])
            .args(["-m", "--first-parent"])
            .args(PATCH)
            .args(QUIET)
            .args([id, "--"]);
        git
    })?;
    Ok(Shown {
        body: safe(&String::from_utf8_lossy(&body.out)).trim().into(),
        patch,
        cut,
    })
}
/// Everything the commits of the branch changed since `base`, which is one from `whole`.
pub fn show_since(dir: &Path, base: &str) -> Result<Shown> {
    known(base)?;
    let root = Place::find(dir)?.root;
    let (patch, cut) = together::gather(&|| {
        let mut git = run::local(&root);
        git.arg("diff").args(PATCH);
        git.args(["--no-color", base, "HEAD", "--"]);
        git
    })?;
    Ok(Shown {
        body: String::new(),
        patch,
        cut,
    })
}
const QUIET: [&str; 3] = ["--no-show-signature", "--encoding=UTF-8", "--no-color"];
const PATCH: [&str; 7] = [
    "--find-renames",
    "--unified=3",
    "--no-ext-diff",
    "--no-textconv",
    "--submodule=short",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];
/// Anything else than an id could be read as an option or as a range.
pub(super) fn known(id: &str) -> Result<()> {
    if !(7..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Commit bulunamadı. Listeyi yenile.".into());
    }
    Ok(())
}
fn answer(git: &mut std::process::Command) -> Result<run::Answer> {
    let answer = run::gather(git, vec![])?;
    match answer.code {
        Some(0) => Ok(answer),
        _ => Err(run::explain(&answer.err)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{ODD, Repo};
    use super::*;

    fn subjects(list: &[Entry]) -> Vec<&str> {
        list.iter().map(|e| e.subject.as_str()).collect()
    }

    #[test]
    fn the_newest_commit_comes_first_and_the_rest_can_follow() {
        let r = Repo::new();
        for n in 1..=4 {
            r.write("a.txt", &format!("{n}\n"));
            r.commit(&format!("commit {n}\n\nneden: ışık {n}"));
        }
        let all = log(&r.dir, 0, 50).unwrap();
        assert_eq!(
            subjects(&all),
            ["commit 4", "commit 3", "commit 2", "commit 1", "ilk"]
        );
        assert_eq!(all[0].id, r.head());
        assert_eq!(all[0].author, "Deneme");
        assert!(all[0].at > 1_600_000_000 && !all[0].merge);
        // Without a remote there is nowhere to send anything.
        assert!(all.iter().all(|e| !e.unsent));
        assert_eq!(subjects(&log(&r.dir, 3, 1).unwrap()), ["commit 1"]);
        assert!(log(&r.dir, 9, 9).unwrap().is_empty());
        assert_eq!(log(&r.path("alt"), 0, 9).unwrap().len(), 5);
        assert!(log(&Repo::empty().dir, 0, 9).unwrap().is_empty());
    }

    #[test]
    fn a_stale_hunk_cannot_overwrite_another_edit() {
        let r = Repo::new();
        r.write("a.txt", "one\n");
        let patch = crate::ops::list_hunks(&r.dir).unwrap().remove(0).patch;
        r.write("a.txt", "two\n");
        assert!(crate::ops::revert_hunk(&r.dir, &patch).is_err());
        assert_eq!(r.read("a.txt"), "two\n");
    }

    #[test]
    fn history_filters_before_paging() {
        let r = Repo::new();
        r.write("a.txt", "change");
        let id = r.commit("older");
        r.write("b.txt", "change");
        r.commit("newer");
        let mut filter = ["Deneme", "", "a.txt", "main", ""].map(String::from);
        assert_eq!(
            subjects(&filtered(&r.dir, 0, 1, &filter).unwrap()),
            ["older"]
        );
        filter[4] = id[..10].to_owned();
        assert_eq!(
            subjects(&filtered(&r.dir, 0, 5, &filter).unwrap()),
            ["older"]
        );
        filter[2] = "b.txt".into();
        assert!(filtered(&r.dir, 0, 5, &filter).unwrap().is_empty());
        filter[3] = "main..HEAD".into();
        assert!(filtered(&r.dir, 0, 1, &filter).is_err());
    }

    #[test]
    fn commits_that_the_remote_lacks_are_marked() {
        let r = Repo::new();
        r.origin();
        r.git(&["push", "-q", "-u", "origin", "main"]);
        r.git(&["switch", "-q", "-c", "iş"]);
        r.commit("bir");
        r.commit("iki");
        let marks = |list: Vec<Entry>| list.iter().map(|e| e.unsent).collect::<Vec<_>>();
        assert_eq!(marks(log(&r.dir, 0, 9).unwrap()), [true, true, false]);
        assert_eq!(marks(log(&r.dir, 1, 1).unwrap()), [true]);
        assert_eq!(marks(log(&r.dir, 2, 1).unwrap()), [false]);
        r.git(&["push", "-q", "origin", "iş"]);
        assert_eq!(marks(log(&r.dir, 0, 9).unwrap()), [false; 3]);
        // On no branch at all.
        r.git(&["switch", "-q", "--detach"]);
        r.commit("başıboş");
        assert_eq!(
            marks(log(&r.dir, 0, 9).unwrap()),
            [true, false, false, false]
        );
    }

    #[test]
    fn a_branch_is_told_as_a_whole_since_it_left_the_main_one() {
        let r = Repo::new();
        let first = r.head();
        assert_eq!(whole(&r.dir).unwrap(), None, "on the main branch");
        r.git(&["switch", "-q", "-c", "iş"]);
        assert_eq!(whole(&r.dir).unwrap(), None, "nothing is new");
        r.write("a.txt", "değişti\n");
        r.commit("bir");
        // The main branch goes on. That is no work of this branch.
        r.git(&["switch", "-q", "main"]);
        r.write("ana.txt", "ana\n");
        let there = r.commit("ana iş");
        r.git(&["switch", "-q", "iş"]);
        r.git(&["mv", "alt/b.txt", "alt/c.txt"]);
        r.commit("iki");
        let seen = whole(&r.path("alt")).unwrap().unwrap();
        let told = Whole {
            main: "main".into(),
            base: first,
            commits: 2,
            behind: 1,
        };
        assert_eq!(seen, told);
        let shown = show_since(&r.dir, &seen.base).unwrap();
        assert!(shown.patch.contains("+değişti") && shown.patch.contains("rename to alt/c.txt"));
        assert!(!shown.patch.contains("ana.txt") && !shown.cut && shown.body.is_empty());
        // What was taken over from the main branch is not told again.
        r.git(&["merge", "-q", "-m", "ana dal alındı", "main"]);
        let seen = whole(&r.dir).unwrap().unwrap();
        assert_eq!((seen.base.clone(), seen.commits), (there, 3));
        assert_eq!(seen.behind, 0);
        let shown = show_since(&r.dir, &seen.base).unwrap();
        assert!(shown.patch.contains("+değişti") && !shown.patch.contains("ana.txt"));
        // Once the main branch has it all, there is nothing to tell.
        r.git(&["switch", "-q", "main"]);
        r.git(&["merge", "-q", "iş"]);
        r.git(&["switch", "-q", "iş"]);
        assert_eq!(whole(&r.dir).unwrap(), None);
        assert_eq!(whole(&Repo::empty().dir).unwrap(), None);
        for bad in ["HEAD", "--output=x.txt", "main..iş"] {
            assert!(show_since(&r.dir, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_branch_that_only_lags_behind_says_so() {
        let r = Repo::new();
        let first = r.head();
        r.git(&["branch", "iş"]);
        r.write("a.txt", "ana\n");
        r.commit("ana iş");
        r.git(&["switch", "-q", "iş"]);
        let told = Whole {
            main: "main".into(),
            base: first,
            commits: 0,
            behind: 1,
        };
        let shown = show_since(&r.dir, &told.base).unwrap();
        assert!(shown.patch.is_empty(), "{}", shown.patch);
        assert_eq!(whole(&r.dir).unwrap(), Some(told));
    }

    #[test]
    fn the_newest_main_branch_that_is_known_counts() {
        let r = Repo::new();
        r.origin();
        r.git(&["push", "-q", "-u", "origin", "main"]);
        r.git(&["remote", "set-head", "origin", "main"]);
        let other = r.colleague();
        other.write("c.txt", "iki\n");
        other.commit("iki");
        other.git(&["push", "-q", "origin", "main"]);
        r.git(&["fetch", "-q"]);
        // Begins with what the colleague did, while the own main branch lags behind.
        r.git(&["switch", "-q", "--no-track", "-c", "iş", "origin/main"]);
        assert_eq!(whole(&r.dir).unwrap(), None);
        r.write("a.txt", "değişti\n");
        r.commit("üç");
        let seen = whole(&r.dir).unwrap().unwrap();
        assert_eq!((seen.main.as_str(), seen.commits), ("main", 1));
        // A history of its own has nothing in common with the main branch.
        r.git(&["switch", "-q", "--orphan", "ayrı"]);
        r.write("x.txt", "x\n");
        r.commit("ayrı");
        assert_eq!(whole(&r.dir).unwrap(), None);
    }

    #[test]
    fn a_commit_shows_its_words_and_its_files() {
        let r = Repo::new();
        r.git(&["mv", "--", "a.txt", ODD]);
        r.write("alt/b.txt", "bir\niki\nüç\ndört\n");
        let id = r.commit("başlık\n\nBirinci satır\nikinci \u{1b}[31msatır");
        let shown = show(&r.dir, &id).unwrap();
        assert_eq!(shown.body, "Birinci satır\nikinci [31msatır");
        assert!(shown.patch.starts_with("diff --git "));
        assert!(shown.patch.contains("\n+dört\n"));
        assert!(shown.patch.contains("rename from a.txt"));
        assert!(!shown.cut);
        // The first commit is compared with nothing.
        let first = log(&r.dir, 1, 1).unwrap().remove(0);
        r.git(&["config", "log.showRoot", "false"]);
        let shown = show(&r.dir, &first.id[..10]).unwrap();
        assert_eq!(shown.patch.matches("\nnew file mode ").count(), 2);
        assert_eq!(shown.body, "");
    }

    #[test]
    fn a_merge_shows_what_it_brought_to_the_branch() {
        let r = Repo::new();
        r.git(&["switch", "-q", "-c", "yan"]);
        r.write("yan.txt", "yan\n");
        r.commit("yan iş");
        r.git(&["switch", "-q", "main"]);
        r.write("ana.txt", "ana\n");
        r.commit("ana iş");
        r.git(&["merge", "-q", "--no-ff", "-m", "birleşti", "yan"]);
        let list = log(&r.dir, 0, 9).unwrap();
        assert_eq!(list[0].subject, "birleşti");
        assert!(list[0].merge && list[1..].iter().all(|e| !e.merge));
        let patch = show(&r.dir, &list[0].id).unwrap().patch;
        assert!(patch.contains("yan.txt") && !patch.contains("ana.txt"));
    }

    #[test]
    fn only_an_id_is_shown_and_a_long_file_is_only_named() {
        let r = Repo::new();
        let before = r.state();
        for bad in ["--output=x.txt", "HEAD", "abc", "", "main..x", "0000000"] {
            assert!(show(&r.dir, bad).is_err(), "{bad}");
        }
        assert_eq!(r.state(), before);
        r.write("a.txt", "değişti\n");
        r.write("büyük.txt", &"satır satır\n".repeat(200_000));
        let id = r.commit("çok");
        let shown = show(&r.dir, &id).unwrap();
        assert!(!shown.cut);
        assert!(shown.patch.contains("+değişti\n"));
        assert_eq!(shown.patch.matches("diff --git ").count(), 2);
        assert!(shown.patch.ends_with("\nortak-long 200000 0\n"));
    }
}
