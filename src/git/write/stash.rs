//! Puts all open changes aside, so that another branch can be opened, and brings them back.
//! Git keeps them in its own list, where `git stash` finds them as well.
use super::super::branch::{Switch, occupant, ready};
use super::super::run::{self, Limit, Place};
use super::super::status::lines::renames;
use super::super::status::{Kind, Row, Take, scan, some, tip};
use super::join::{changed, unknown};
use super::{Done, Failure, Job, Path, Phase, Result, Step, WRITING, halt};
use crate::model::clean;
use std::{collections::HashSet, sync::atomic::AtomicBool};

/// How our own entries are known among those that somebody made in a terminal.
const MARK: &str = "Huddlemux ile kenara konan değişiklikler";
const LEGACY_MARK: &str = "Ortak ile kenara konan değişiklikler";
/// Names of files that are told.
const NAMES: usize = 40;
const NOTHING: &str = "Kenara konacak bir değişiklik yok.";
const LEFT: &str = "Kenardaki değişiklikler artık yok. Listeyi yenile.";

/// Everything that is not committed, before it goes aside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PutAside {
    place: Place,
    files: Vec<String>,
    total: usize,
    /// What keeps Git from opening this branch, and the way there.
    to: Option<(Vec<String>, Switch)>,
}
impl PutAside {
    pub fn prepare(dir: &Path) -> Result<Self> {
        let place = Place::find(dir)?;
        let oid = ready(&place)?.oid;
        if oid.is_empty() {
            return Err("Henüz commit yok. Kenara koymak için önce bir commit oluştur.".into());
        }
        // The old name of a file is no file of its own in the list either.
        let mut old = HashSet::new();
        renames(&place.root, &oid, &mut |from, _| {
            old.insert(from.to_owned());
        })?;
        let (mut files, mut total) = (Vec::new(), 0);
        scan(&place, true, &mut |row: &Row| {
            // Git leaves a repository inside of this one where it is.
            let moved = row.change.kind == Kind::Deleted && old.contains(&row.change.path);
            if row.change.path.ends_with('/') || row.head == 0o160000 || moved {
                return Take::Skip;
            }
            total += 1;
            if files.len() < NAMES {
                files.push(clean(&row.change.path))
            }
            Take::Skip
        })?
        .ok_or(run::LATE)?;
        if total == 0 {
            return Err(NOTHING.into());
        }
        Ok(Self {
            place,
            files,
            total,
            to: None,
        })
    }
    /// The same on the way to another branch, when open changes are what stops that. None when
    /// it is something else.
    pub fn for_branch(dir: &Path, name: &str) -> Result<Option<Self>> {
        let to = Switch::prepare(dir, name, false)?;
        let stops = to.blockers()?;
        if stops.is_empty() {
            return Ok(None);
        }
        let plan = Self::prepare(dir)?;
        // What Git ignores does not go aside, and would still be in the way.
        let mut args = vec!["check-ignore", "--"];
        args.extend(stops.iter().map(String::as_str));
        if git(&plan.place.root, &args)?.code == Some(0) {
            return Ok(None);
        }
        Ok(Some(Self {
            to: Some((stops, to)),
            ..plan
        }))
    }
    /// The first files, and how many there are.
    pub fn files(&self) -> (&[String], usize) {
        (&self.files, self.total)
    }
    /// The branch that is opened afterwards, and the files that were in the way.
    pub fn target(&self) -> Option<(&str, &[String])> {
        let (stops, to) = self.to.as_ref()?;
        Some((to.local(), stops))
    }
    /// Blocks until Git is done. Nobody can stop it halfway.
    pub fn run(
        self,
        report: &mut dyn FnMut(Step),
        cancel: &AtomicBool,
    ) -> std::result::Result<Done, Failure> {
        let root = &self.place.root;
        let same = match &self.to {
            Some((_, to)) => Self::for_branch(root, to.name())?.as_ref() == Some(&self),
            None => Self::prepare(root)? == self,
        };
        if !same {
            return Err("Dosyalar ya da dal bu arada değişti. Tekrar dene.".into());
        }
        let mut job = Job::new(report, cancel, WRITING);
        job.say(Phase::Update);
        let old = newest(root)?;
        let answer = git(
            root,
            &[
                "stash",
                "push",
                "--include-untracked",
                "--quiet",
                "--message",
                MARK,
            ],
        )?;
        let new = newest(root)?;
        if new.is_none() || new == old {
            return Err(run::explain(&answer.err).into());
        }
        if answer.code != Some(0) {
            return Err(format!(
                "Değişikliklerin kenara kondu, ama Git bazı dosyaları klasörden kaldıramadı. Başka bir program kullanıyor olabilir. {}",
                run::gist(&answer.err)
            )
            .into());
        }
        let count = self.total;
        let Some((_, to)) = self.to else {
            let words = format!("{count} dosyadaki değişiklik kenara kondu.");
            return Ok(Done::new(words, ""));
        };
        let name = clean(to.local());
        match to.apply() {
            Ok(_) => Ok(Done::new(
                format!("{count} dosya kenara kondu, {name} dalına geçildi."),
                "",
            )),
            Err(why) => {
                let back = Aside::find(root)?.ok_or(LEFT)?.run(report, cancel);
                let back = match back {
                    Ok(_) => "Kenara konan dosyalar geri geldi.".to_owned(),
                    Err(e) => format!("Dosyaların kenarda duruyor. {}", e.message),
                };
                Err(format!("{why} {back}").into())
            }
        }
    }
}
fn newest(root: &Path) -> Result<Option<String>> {
    tip(root, "refs/stash")
}
/// As the user set Git up, because filters run. Our own way to call Git makes every path a
/// plain name, and `git stash` hands paths with rules to other commands.
fn git(root: &Path, args: &[&str]) -> Result<run::Answer> {
    let limit = Limit {
        time: WRITING,
        cancel: &AtomicBool::new(false),
        hooks: true,
    };
    let mut git = run::user(root);
    run::gather_within(run::english(&mut git).args(args), vec![], limit)
}

/// Changes that lie aside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aside {
    place: Place,
    id: String,
    /// The branch they were made on. Empty: it was none.
    pub branch: String,
    /// The first files, and how many there are.
    pub files: Vec<String>,
    pub total: usize,
    /// How many others of ours lie behind it.
    pub more: usize,
}
impl Aside {
    /// The commit in which Git keeps the changes.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The newest one that Ortak has put aside.
    pub fn find(dir: &Path) -> Result<Option<Self>> {
        let place = Place::find(dir)?;
        let all = entries(&place.root)?;
        let mut own = all.into_iter().filter(|entry| entry.own);
        let Some(entry) = own.next() else {
            return Ok(None);
        };
        let (mut files, mut total) = (Vec::new(), 0);
        contents(&place.root, &entry.id, &mut |name| {
            total += 1;
            if files.len() < NAMES {
                files.push(clean(name))
            }
        })?;
        Ok(Some(Self {
            id: entry.id,
            branch: entry.branch,
            files,
            total,
            more: own.count(),
            place,
        }))
    }
    /// Its place in the list of Git, which numbers them anew all the time.
    fn number(&self) -> Result<usize> {
        let all = entries(&self.place.root)?;
        let at = all.iter().position(|entry| entry.id == self.id);
        at.ok_or_else(|| LEFT.into())
    }
    fn drop(&self) -> Result<()> {
        let name = format!("stash@{{{}}}", self.number()?);
        run::feed(
            run::local(&self.place.root).args(["stash", "drop", "--quiet", &name]),
            vec![],
        )
    }
    /// Brings the changes into the folder, on whatever branch it is now. They leave the list
    /// only when everything came.
    pub fn run(
        self,
        report: &mut dyn FnMut(Step),
        cancel: &AtomicBool,
    ) -> std::result::Result<Done, Failure> {
        let mut job = Job::new(report, cancel, WRITING);
        job.say(Phase::Update);
        let root = &self.place.root;
        ready(&self.place)?;
        self.number()?;
        self.fits()?;
        // With what was prepared for a commit, or else without. Git refuses the first way
        // before it touches a file, but what is staged here is gone from the index by then.
        let apply = |how: &[&str]| {
            // A file goes where it was put aside, and not into a folder that got another name
            // since: nobody has looked what is there.
            let args = ["-c", "merge.directoryRenames=false", "stash", "apply"];
            git(root, &[&args[..], how, &["--quiet", &self.id]].concat())
        };
        let mut lost = Vec::new();
        let mut answer = None;
        if halt::files(&self.place)?.staged.is_empty() {
            let whole = apply(&["--index"])?;
            let over = whole.code == Some(0) || !halt::files(&self.place)?.torn.is_empty();
            answer = over.then_some(whole)
        }
        let answer = match answer {
            Some(answer) => answer,
            None => {
                lost = self.only_staged()?;
                apply(&[])?
            }
        };
        let torn = halt::files(&self.place)?.torn;
        if !torn.is_empty() {
            let names = halt::names(&torn);
            return Ok(Done {
                halted: true,
                ..Done::new(
                    format!(
                        "Değişikliklerin geri geldi, ama şunlarda çakışma var: {names}. Bir kopyası çözene kadar kenarda duruyor."
                    ),
                    "",
                )
            });
        }
        if answer.code != Some(0) {
            return Err(format!(
                "Değişiklikler geri getirilemedi, kenarda duruyorlar. {}",
                in_the_way(&answer.err).unwrap_or_else(|| run::gist(&answer.err))
            )
            .into());
        }
        let done = format!("{} dosyadaki değişiklik geri geldi.", self.total);
        if !lost.is_empty() {
            let names = some(&lost.iter().map(String::as_str).collect::<Vec<_>>());
            return Ok(Done::new(
                format!(
                    "{done} Şunların commit’e hazırlanmış sürümü buraya uymadı: {names}. Kaybolmaması için kopyası kenarda duruyor."
                ),
                "",
            ));
        }
        Ok(Done::new(
            match self.drop() {
                Ok(()) => done,
                Err(e) => format!("{done} Kenardaki kopya silinemedi. {e}"),
            },
            "",
        ))
    }
    /// The files whose staged version is neither what was committed nor what was saved. No
    /// other place has it.
    fn only_staged(&self) -> Result<Vec<String>> {
        let (root, staged) = (&self.place.root, format!("{}^2", self.id));
        let prepared = changed(root, &format!("{}^1", self.id), &staged, "AMT")?;
        let other = changed(root, &staged, &self.id, "AMTD")?;
        let mut names: Vec<_> = prepared.intersection(&other).cloned().collect();
        names.sort_unstable();
        Ok(names)
    }
    /// Git would write the tracked files first and only then notice that a new one has no room.
    /// And over a file that it ignores here it would write without a word.
    fn fits(&self) -> Result<()> {
        let root = &self.place.root;
        let mut taken = Vec::new();
        fresh(root, &self.id, &mut |name| {
            if let Some(there) = occupant(root, name)
                && taken.len() < NAMES
            {
                taken.push(there.to_owned())
            }
        })?;
        let old = format!("{}^1", self.id);
        let mut written = changed(root, &old, &self.id, "AMT")?;
        written.extend(changed(root, &old, &format!("{}^2", self.id), "AMT")?);
        taken.extend(unknown(root, written.iter().map(String::as_str))?);
        taken.sort_unstable();
        taken.dedup();
        if taken.is_empty() {
            return Ok(());
        }
        let names = some(&taken.iter().map(String::as_str).collect::<Vec<_>>());
        Err(format!(
            "Bu dosyalar burada da var: {names}. Önce onları taşı ya da sil, sonra tekrar dene."
        ))
    }
    /// Deletes them for good.
    pub fn forget(self) -> Result<Done> {
        self.drop()?;
        Ok(Done::new("Kenardaki değişiklikler silindi.", ""))
    }
}
/// The files that Git did not want to write over, out of its own list.
fn in_the_way(err: &str) -> Option<String> {
    let mut lines = err.lines();
    lines.find(|l| l.contains("would be overwritten by"))?;
    let names = lines
        .map_while(|l| l.strip_prefix('\t'))
        .collect::<Vec<_>>();
    let words = "Şunların üzerine yazılacaktı";
    (!names.is_empty()).then(|| format!("{words}: {}. Önce onları commit et.", some(&names)))
}

struct Entry {
    id: String,
    branch: String,
    own: bool,
}
/// All that lies aside, the newest first.
fn entries(root: &Path) -> Result<Vec<Entry>> {
    if newest(root)?.is_none() {
        return Ok(Vec::new());
    }
    let list = run::text(root, &["stash", "list", "--format=%H%x09%gs"])?;
    let entry = |line: &str| {
        let (id, words) = line.split_once('\t')?;
        // Git writes `On main: words`.
        let own = [MARK, LEGACY_MARK]
            .iter()
            .find_map(|mark| words.strip_suffix(mark))
            .and_then(|w| w.strip_suffix(": "));
        let branch = own.and_then(|w| w.strip_prefix("On ")).unwrap_or_default();
        Some(Entry {
            id: id.into(),
            branch: clean(branch.strip_prefix("(no branch)").unwrap_or(branch)),
            own: own.is_some(),
        })
    };
    Ok(list.lines().filter_map(entry).collect())
}
/// The names of the files in an entry. New ones are in a commit of their own.
fn contents(root: &Path, id: &str, each: &mut dyn FnMut(&str)) -> Result<()> {
    let mut git = run::local(root);
    let old = format!("{id}^1");
    git.args([
        "diff-tree",
        "-r",
        "-z",
        "--name-only",
        "--find-renames",
        &old,
        id,
    ]);
    names(&mut git, each)?;
    fresh(root, id, each)
}
fn fresh(root: &Path, id: &str, each: &mut dyn FnMut(&str)) -> Result<()> {
    let Some(new) = tip(root, &format!("{id}^3"))? else {
        return Ok(());
    };
    let mut git = run::local(root);
    git.args(["ls-tree", "-r", "-z", "--name-only", &new]);
    names(&mut git, each)
}
fn names(git: &mut std::process::Command, each: &mut dyn FnMut(&str)) -> Result<()> {
    run::records(git, &mut |name| {
        each(&String::from_utf8_lossy(name));
        true
    })
}

#[cfg(test)]
mod tests;
