//! Brings two branches of this computer together: the commits of another one come into the open
//! branch, or the main branch moves forward to it. Nothing is fetched for that and nothing sent.
use super::super::branch::{NAMES, SLOW, folds, lookup, occupant, opened_in, ready, stuck};
use super::super::remotes::{Main, inside, main_branch};
use super::super::run::{self, End, Place};
use super::super::status::{Head, Listing, operation, tip};
use super::commit::named;
use super::halt::{files, names, reason};
use super::sync::{CHANGED, Outcome, advance, after, count, subjects, written};
use super::{Done, Ended, Failure, Job, Path, PathBuf, Phase, Result, Step, WRITING};
use crate::model::clean;
use std::{collections::HashSet, fs, iter, sync::atomic::AtomicBool};

/// Where commits come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The main branch, as new as it is known here.
    Main,
    /// The branch of the remote that the open one follows.
    Upstream,
    /// One that was picked, by its full name: `refs/heads/iş` or `refs/remotes/origin/iş`.
    /// Untrusted.
    Branch(String),
}

/// Takes the commits of another branch into the open one. Where both have changed the same
/// lines it stops, and the conflicts have to be solved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merge {
    place: Place,
    from: Source,
    /// The open branch. Untrusted.
    pub branch: String,
    oid: String,
    /// The commit that comes in, and the newest one that both have.
    new: String,
    base: String,
    /// What the new commit says. Git would write the same.
    message: String,
    /// The branch that the commits are from. Cleaned.
    pub name: String,
    /// First lines of the newest commits, at most 50. Cleaned but untrusted.
    pub commits: Vec<String>,
    pub total: u32,
}
impl Merge {
    pub fn prepare(dir: &Path, from: Source) -> Result<Self> {
        let place = Place::find(dir)?;
        let root = &place.root;
        let (branch, oid) = open(ready(&place)?)?;
        let (name, far, new) = match &from {
            Source::Main => {
                let main = main(&place, &branch)?;
                let far = main.far.is_some();
                (main.far.unwrap_or(main.name), far, main.oid)
            }
            Source::Upstream => upstream(root, &branch)?,
            Source::Branch(full) => picked(root, &branch, full)?,
        };
        let total = count(root, &new, &oid)?;
        if total == 0 {
            return Err(format!(
                "{} dalında bu dalda olmayan commit yok.",
                clean(&name)
            ));
        }
        let Some(base) = run::maybe(root, &["merge-base", &new, &oid])? else {
            return Err(format!(
                "{} ile {} dallarının ortak bir geçmişi yok, birleştirilemezler.",
                clean(&name),
                clean(&branch)
            ));
        };
        if base != oid {
            named(&place)?;
            // Git refuses such a merge with words that name no way out.
            let staged = files(&place)?.staged;
            if !staged.is_empty() {
                return Err(format!(
                    "Hazırlanmış ama commit edilmemiş değişiklikler var: {}. Önce onları commit et, sonra tekrar dene.",
                    names(&staged)
                ));
            }
        }
        let covered = covered(root, &base, &oid, &new)?;
        if !covered.is_empty() {
            return Err(spared(&covered));
        }
        let kind = if far {
            "remote-tracking branch"
        } else {
            "branch"
        };
        let mut message = format!("Merge {kind} '{name}'");
        if !matches!(&*branch, "main" | "master") {
            message.push_str(&format!(" into {branch}"))
        }
        Ok(Self {
            commits: subjects(root, &new, &oid)?,
            name: clean(&name),
            place,
            from,
            branch,
            oid,
            new,
            base,
            message,
            total,
        })
    }
    /// The branch has no commits of its own, so it only moves on and nothing can go wrong.
    pub fn moves_on(&self) -> bool {
        self.base == self.oid
    }
    /// Blocks until the files and the hooks are done.
    pub fn run(self, report: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Outcome {
        let mut job = Job::new(report, cancel, WRITING);
        job.say(Phase::Update);
        let root = &self.place.root;
        if Self::prepare(root, self.from.clone())? != self {
            return Err(CHANGED.into());
        }
        let action = format!("merge {}", self.name);
        // Somebody may allow no other merges by default. This one was asked for.
        let how = ["--ff", "--commit", "--no-edit", "-m", &self.message];
        let ended = advance(&mut job, root, &action, &how, &self.new)?;
        let fail = |message| {
            Err(Failure {
                message,
                output: ended.output.clone(),
            })
        };
        let (name, now) = (&self.name, tip(root, "HEAD")?.unwrap_or_default());
        if inside(root, &self.new, &now)? {
            if ended.end != End::Done(Some(0)) && operation(&self.place)?.is_some() {
                // The commit is there. Git only forgets the merge once its last hook is over.
                run::text(root, &["merge", "--quit"])?;
            }
            let more = after(&ended.end);
            let words = format!("{name} dalından {} commit alındı.{more}", self.total);
            return Ok(Done::new(words, ended.output));
        }
        if matches!(ended.end, End::Cancelled | End::Late) {
            return fail(self.stopped(&ended)?);
        }
        if operation(&self.place)?.is_none() {
            return fail(stuck(&self.place, &self.base, &self.new, &ended.output));
        }
        let torn = files(&self.place)?.torn;
        let message = if !torn.is_empty() {
            format!(
                "{name} dalıyla çakışma var: {}. Çözünce birleştirmeyi bitir.",
                names(&torn)
            )
        } else if ended.failed.is_none() && ended.end == End::Done(Some(1)) {
            // Git remembers how the same conflicts were solved before.
            "Çakışmalar daha önce yaptığın gibi çözüldü. Dosyalara bakıp birleştirmeyi bitir."
                .into()
        } else {
            return fail(reason(&ended));
        };
        Ok(Done {
            message,
            output: ended.output,
            halted: true,
        })
    }
    /// Brings the files back when a hook was stopped, or the program that signs. Nothing was
    /// staged before the merge, so all that is staged now came with it. What the user has changed
    /// in other files stays.
    fn stopped(&self, ended: &Ended) -> Result<String> {
        if !written(&ended.last) {
            return Ok(SLOW.into());
        }
        let mut git = run::local(&self.place.root);
        // Refuses when a hook has changed one of the files. What there is then is told below.
        let _ = run::gather(git.args(["reset", "--merge", "--quiet"]), vec![]);
        let left = files(&self.place)?;
        Ok(if operation(&self.place)?.is_some() {
            reason(ended)
        } else if !left.staged.is_empty() {
            "Birleştirme durduruldu, ama gelen değişiklikler dosyalarda kaldı. Değişiklik listesine bak.".into()
        } else if ended.end == End::Late {
            "Birleştirme 10 dakikada bitmedi ve durduruldu. Takılan bir hook olabilir. Dosyaların önceki halinde.".into()
        } else {
            "Birleştirme durduruldu. Dosyaların önceki halinde.".into()
        })
    }
}

/// Moves the main branch forward to the open one, which has all of its commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Land {
    place: Place,
    /// The open branch. Untrusted.
    pub branch: String,
    oid: String,
    /// The main branch, and the commit that it is at.
    name: String,
    old: String,
    /// The same name for a sentence.
    pub main: String,
    /// The folder that has the main branch open. Its files change as well.
    pub home: Option<PathBuf>,
    /// First lines of the newest commits, at most 50. Cleaned but untrusted.
    pub commits: Vec<String>,
    pub total: u32,
}
impl Land {
    pub fn prepare(dir: &Path) -> Result<Self> {
        let place = Place::find(dir)?;
        let root = &place.root;
        let (branch, oid) = open(ready(&place)?)?;
        let known = main(&place, &branch)?;
        let main = clean(&known.name);
        let full = format!("refs/heads/{}", known.name);
        let (Some(own), Some(old)) = (lookup(root, &full)?, tip(root, &full)?) else {
            return Err(format!(
                "{main} dalı bu bilgisayarda yok. Dalı gönderip pull request açabilirsin."
            ));
        };
        let behind = count(root, &known.oid, &oid)?;
        if behind > 0 {
            return Err(format!(
                "{main} dalında bu dalda olmayan {behind} commit var. Önce onları bu dala al."
            ));
        }
        let total = count(root, &oid, &old)?;
        if total == 0 {
            return Err(format!("{main} dalında bu dalın bütün commit’leri var."));
        }
        let home = (!own.worktree.is_empty()).then(|| PathBuf::from(&own.worktree));
        if let Some(home) = &home {
            if !home.is_dir() {
                return Err(opened_in(&known.name, &own.worktree));
            }
            let settled = Place::find(home).and_then(|place| ready(&place));
            settled.map_err(|e| at(&main, home, &e))?;
        } else if rebased(&place, &full) {
            return Err(format!(
                "{main} dalında yarım kalmış bir rebase var. Önce onu bitir ya da iptal et, sonra tekrar dene."
            ));
        }
        Ok(Self {
            commits: subjects(root, &oid, &old)?,
            name: known.name,
            place,
            branch,
            oid,
            old,
            main,
            home,
            total,
        })
    }
    /// Blocks until the files and the hooks are done.
    pub fn run(self, report: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Outcome {
        let mut job = Job::new(report, cancel, WRITING);
        job.say(Phase::Update);
        let root = &self.place.root;
        if Self::prepare(root)? != self {
            return Err(CHANGED.into());
        }
        let action = format!("merge {}", clean(&self.branch));
        let full = format!("refs/heads/{}", self.name);
        let done = format!("{} commit {} dalına birleştirildi.", self.total, self.main);
        let Some(home) = &self.home else {
            // No folder shows this branch, so there are no files to change.
            let words = format!("{action}: Fast-forward");
            run::text(
                root,
                &["update-ref", "-m", &words, &full, &self.oid, &self.old],
            )?;
            return Ok(Done::new(done, ""));
        };
        let ended = advance(&mut job, home, &action, &["--ff-only"], &self.oid)?;
        if tip(root, &full)?.as_ref() == Some(&self.oid) {
            return Ok(Done::new(done + after(&ended.end), ended.output));
        }
        let words = match ended.end {
            End::Late => SLOW.into(),
            _ => stuck(&Place::find(home)?, &self.old, &self.oid, &ended.output),
        };
        Err(Failure {
            message: at(&self.main, home, &words),
            output: ended.output,
        })
    }
}

/// The open branch and its last commit.
fn open(list: Listing) -> Result<(String, String)> {
    match list.head {
        Head::Branch(name) => Ok((name, list.oid)),
        Head::Unborn(_) => Err("Bu dalda henüz commit yok. Önce bir commit oluştur.".into()),
        Head::Detached(_) => {
            Err("HEAD hiçbir dalda değil. Önce bir dala geç, sonra tekrar dene.".into())
        }
    }
}
fn main(place: &Place, open: &str) -> Result<Main> {
    let main = main_branch(place)?
        .ok_or("Bu deponun ana dalı bulunamadı. Beklenen adlar main ve master.")?;
    if main.name == open {
        return Err(format!("Zaten {} dalındasın.", clean(open)));
    }
    Ok(main)
}
/// The name of the branch that this one follows, whether it is one of a remote, and its last
/// commit.
fn upstream(root: &Path, branch: &str) -> Result<(String, bool, String)> {
    let own = lookup(root, &format!("refs/heads/{branch}"))?;
    let full = own.map(|r| r.upstream).unwrap_or_default();
    let far = full.strip_prefix("refs/remotes/");
    let Some(name) = far.or(full.strip_prefix("refs/heads/")) else {
        return Err("Bu dal başka bir dalı izlemiyor.".into());
    };
    let Some(new) = tip(root, &full)? else {
        return Err(format!("{} dalı artık yok. Listeyi yenile.", clean(name)));
    };
    Ok((name.into(), far.is_some(), new))
}
/// The same for a branch that was picked. Its name has to be there letter by letter: Git would
/// also take `main~1`, which is a commit and no branch.
fn picked(root: &Path, open: &str, full: &str) -> Result<(String, bool, String)> {
    let own = full.strip_prefix("refs/heads/");
    if own == Some(open) {
        return Err(format!(
            "Zaten {} dalındasın. Birleştirmek için başka bir dal seç.",
            clean(open)
        ));
    }
    let far = full.strip_prefix("refs/remotes/");
    let gone = |name| format!("{} dalı artık yok. Listeyi yenile.", clean(name));
    // Without such a start Git could take it for an option.
    let name = own.or(far).ok_or_else(|| gone(full))?;
    lookup(root, full)?.ok_or_else(|| gone(name))?;
    let new = tip(root, full)?.ok_or_else(|| gone(name))?;
    Ok((name.into(), far.is_some(), new))
}
/// A failure in the folder that has the main branch open.
fn at(main: &str, home: &Path, words: &str) -> String {
    let home = clean(&home.display().to_string());
    format!("{main} dalı {home} klasöründe açık. {words}")
}
/// A rebase takes its branch off HEAD and moves it at its end, in whichever folder it goes on.
fn rebased(place: &Place, branch: &str) -> bool {
    let read = |path: PathBuf| fs::read_to_string(path).unwrap_or_default();
    let common = match read(place.git.join("commondir")).trim() {
        "" => place.git.clone(),
        path => place.git.join(path),
    };
    let others = fs::read_dir(common.join("worktrees"));
    let others = others.into_iter().flatten().flatten().map(|e| e.path());
    let holds = |git: &PathBuf| {
        let names = ["rebase-merge/head-name", "rebase-apply/head-name"];
        names
            .iter()
            .any(|name| read(git.join(name)).trim() == branch)
    };
    iter::once(common).chain(others).any(|git| holds(&git))
}

/// Files that Git does not know here and that the merge would write over. Git itself spares
/// only those that nothing ignores, and an ignored one may well be the only copy of something.
fn covered(root: &Path, base: &str, old: &str, new: &str) -> Result<Vec<String>> {
    let fresh = changed(root, old, new, "A")?;
    if fresh.is_empty() {
        return Ok(Vec::new());
    }
    // What was only deleted here is not written again.
    let written = changed(root, base, new, "AMT")?;
    unknown(root, fresh.intersection(&written).map(String::as_str))
}
/// What is there in place of these files without Git knowing it.
pub(super) fn unknown<'a>(
    root: &Path,
    names: impl Iterator<Item = &'a str>,
) -> Result<Vec<String>> {
    let mut there = names
        .filter_map(|name| occupant(root, name))
        .collect::<Vec<_>>();
    if there.is_empty() {
        return Ok(Vec::new());
    }
    there.sort_unstable();
    there.dedup();
    // A name can differ from the known one in small and capital letters alone.
    let folds = folds(root)?;
    let same = |name: &str| {
        if folds {
            name.to_lowercase()
        } else {
            name.into()
        }
    };
    let mut known = HashSet::new();
    run::records(run::local(root).args(["ls-files", "-z"]), &mut |name| {
        known.insert(same(&String::from_utf8_lossy(name)));
        true
    })?;
    let mut found = Vec::new();
    for name in there {
        let meta = root.join(name).symlink_metadata();
        if meta.is_ok_and(|m| m.is_dir()) {
            // Whatever is known in this folder gives way to the new file.
            let inside = ["ls-files", "--others", "-z", "--", name];
            run::records(run::local(root).args(inside), &mut |name| {
                found.push(clean(&String::from_utf8_lossy(name)));
                found.len() < NAMES
            })?;
        } else if !known.contains(&same(name)) {
            found.push(clean(name))
        }
        if found.len() >= NAMES {
            found.push("…".into());
            break;
        }
    }
    Ok(found)
}
pub(super) fn spared(names: &[String]) -> String {
    format!(
        "Dosyaların aynı kaldı, çünkü şunların üzerine yazılacaktı: {}. Önce onları başka bir yere taşı, sonra tekrar dene.",
        names.join(", ")
    )
}
pub(super) fn changed(root: &Path, old: &str, new: &str, kinds: &str) -> Result<HashSet<String>> {
    let mut found = HashSet::new();
    let mut git = run::local(root);
    git.args(["diff-tree", "-r", "-z", "--no-renames", "--name-only"])
        .args([&format!("--diff-filter={kinds}"), old, new]);
    run::records(&mut git, &mut |name| {
        found.insert(String::from_utf8_lossy(name).into_owned());
        true
    })?;
    Ok(found)
}

#[cfg(test)]
mod tests;
