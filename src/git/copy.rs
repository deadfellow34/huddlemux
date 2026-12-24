//! A copy of a project for one piece of work: a folder beside it with a branch of its own,
//! which Git calls a linked work tree. The files of the project itself stay as they are.
use super::branch::{fresh, kept};
use super::remotes::main_branch;
use super::run::{self, Limit, Place};
use super::status::{Row, Take, head, scan, settled, short, some, tip};
use super::{Path, PathBuf, Result};
use crate::model::clean;
use std::{fs, io::Read, sync::atomic::AtomicBool, time::Duration};

mod all;
mod along;
mod loose;
pub use all::{copies, open_work, size};
pub(super) use along::bring;
pub use along::{Along, Local, local};
pub use loose::Loose;

/// Filters such as Git LFS download files while they are written.
const WRITING: Duration = Duration::from_secs(600);
/// Letters of a name, and of a word in it. A longer word may well be a key.
const NAME: usize = 36;
const WORD: usize = 20;
/// What a copy is called when its task has no words for it.
const PLAIN: &str = "kopya";
const TRIES: u32 = 99;
const EMPTY: &str = "Bu projede henüz commit yok. Kopya son commit’ten başlar.";
/// Names of ignored files that are told before a copy goes.
const NAMES: usize = 4;

/// What a copy can begin with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    /// The branch the project is on. None: it is on no branch.
    pub here: Option<String>,
    /// The main branch, if the project is on another one.
    pub main: Option<String>,
    /// Files with changes that no commit has. They stay where they are.
    pub changed: usize,
    /// So many of them can come along as well.
    pub comes: usize,
    /// The copies that the project has already.
    pub others: Vec<Other>,
}
/// A copy that somebody made before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub dir: PathBuf,
    /// None: it is on no branch.
    pub branch: Option<String>,
}
/// A new copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copy {
    /// The folder in the copy that stands for the one it was made for.
    pub dir: PathBuf,
    pub branch: String,
    /// The local files that came along.
    pub along: Along,
    /// Why work without a commit did not come along as it was wished.
    pub trouble: String,
    /// The work that came along, and what is too large for it or a link.
    pub left: Loose,
    /// That work, as it was written.
    work: Vec<loose::Done>,
    /// The top of the copy and of the project, and the commit it began with.
    top: PathBuf,
    root: PathBuf,
    from: String,
}
impl Copy {
    /// Brings the work of the project along that no commit has. It stays there as well.
    pub fn bring_work(&mut self, cancel: &AtomicBool) {
        let lost = match loose::bring(&self.root, &self.top, cancel) {
            Ok((done, lost, left)) => {
                (self.work, self.left) = (done, left);
                lost
            }
            Err(why) => {
                self.trouble = format!("Commit edilmemiş dosyalar kopyaya gelmedi. {why}");
                return;
            }
        };
        if !lost.is_empty() {
            let names: Vec<_> = lost.iter().map(String::as_str).collect();
            self.trouble = format!("Kopyaya gelmeyen dosyalar: {}.", some(&names))
        }
    }
    /// Takes a copy away again that nobody has used yet, and its branch with it.
    pub fn undo(self) -> Result<()> {
        const USED: &str = "Kopyada çalışılmış, bu yüzden duruyor.";
        let (on, at) = head(&self.top)?;
        let same = on.branch() == Some(&*self.branch) && at == self.from;
        if !same || !loose::untouched(&self.top, &self.work)? {
            return Err(USED.into());
        }
        along::drop_unused(&self.root, &self.top, &self.along.files);
        if !ignored(&self.top)?.0.is_empty() {
            bring(&self.root, &self.top, &self.along.files);
            return Err(USED.into());
        }
        if self.work.is_empty() {
            Removal::prepare(&self.top)?.apply()?;
        } else {
            // The project still has all that came along.
            remove(&self.root, &self.top, &["--force"])?;
        }
        let full = format!("refs/heads/{}", self.branch);
        run::text(&self.root, &["update-ref", "-d", &full, &self.from])?;
        Ok(())
    }
}

/// What the user sees before a chat goes on in a new copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    /// The folder in the copy that stands for the one of the chat.
    pub dir: PathBuf,
    pub branch: String,
    /// The branch it comes from. None: the project is on no branch.
    pub here: Option<String>,
    /// The work that no commit has, or why it cannot come along.
    pub loose: Result<Loose>,
}
/// Looks what a copy made now would be called. Nothing is made.
pub fn look(dir: &Path, words: &str) -> Result<Look> {
    let place = Place::find(dir)?;
    let (on, oid) = head(&place.root)?;
    if oid.is_empty() {
        return Err(EMPTY.into());
    }
    let project = home(&place.root).unwrap_or_else(|| place.root.clone());
    let (branch, path) = room(&place, &project, &name(words))?;
    Ok(Look {
        dir: path.join(inside(&place.root, dir)?).components().collect(),
        branch,
        here: on.branch().map(str::to_owned),
        loose: loose::count(&place.root),
    })
}
/// Looks what a copy of the project could begin with.
pub fn start(dir: &Path) -> Result<Start> {
    let place = Place::find(dir)?;
    let (on, oid) = head(&place.root)?;
    if oid.is_empty() {
        return Err(EMPTY.into());
    }
    let here = on.branch().map(str::to_owned);
    let main = main_branch(&place)?.map(|main| main.name);
    let (changed, comes) = match loose::count(&place.root) {
        Ok(loose) => (loose.all(), loose.files),
        // Half of a merge, for one. The copy itself can be made.
        Err(_) => {
            let mut changed = 0;
            scan(&place, true, &mut |_| {
                changed += 1;
                Take::Skip
            })?;
            (changed, 0)
        }
    };
    Ok(Start {
        main: main.filter(|name| here.as_ref() != Some(name)),
        here,
        changed,
        comes,
        others: others(&place, dir)?,
    })
}
/// The copies of a project whose folders are there, without the one that `dir` is in.
fn others(place: &Place, dir: &Path) -> Result<Vec<Other>> {
    let inner = inside(&place.root, dir)?;
    let list = run::text(&place.root, &["worktree", "list", "--porcelain"])?;
    let mut all = Vec::new();
    // The first one is the project itself.
    for block in list.split("\n\n").skip(1) {
        let find = |key: &str| block.lines().find_map(|line| line.strip_prefix(key));
        let Some(top) = find("worktree ").map(PathBuf::from) else {
            continue;
        };
        if top == place.root || !top.is_dir() {
            continue;
        }
        let within = top.join(&inner);
        all.push(Other {
            dir: if within.is_dir() { within } else { top },
            branch: find("branch refs/heads/").map(str::to_owned),
        })
    }
    Ok(all)
}
/// A name for a branch out of the first words of a task: "Ödeme ekranındaki hata" becomes
/// "odeme-ekranindaki-hata".
pub fn name(words: &str) -> String {
    let mut name = String::new();
    for word in words.split(|c: char| !c.is_alphanumeric()) {
        let word: String = word
            .chars()
            .flat_map(char::to_lowercase)
            .filter_map(letter)
            .collect();
        if word.is_empty() || word.len() > WORD {
            continue;
        }
        let gap = usize::from(!name.is_empty());
        if name.len() + gap + word.len() > NAME {
            break;
        }
        name.extend((gap > 0).then_some('-'));
        name.push_str(&word)
    }
    // Windows keeps such names for devices, and Git keeps a branch as a file.
    let device = matches!(&*name, "con" | "prn" | "aux" | "nul")
        || matches!(name.strip_prefix("com").or(name.strip_prefix("lpt")), Some(n) if n.len() == 1);
    if name.is_empty() || device {
        PLAIN.into()
    } else {
        name
    }
}
fn letter(c: char) -> Option<char> {
    Some(match c {
        'ı' | 'î' | 'í' => 'i',
        'ç' => 'c',
        'ğ' => 'g',
        'ö' | 'ó' => 'o',
        'ş' => 's',
        'ü' | 'û' | 'ú' => 'u',
        'â' | 'á' | 'à' | 'ä' => 'a',
        'é' | 'è' | 'ê' => 'e',
        c if c.is_ascii_alphanumeric() => c,
        _ => return None,
    })
}

/// Makes a copy for the folder `dir`. `words` tell what it is for. It begins with the commit
/// the project is at, or with the main branch. `picked` are local files that come along where
/// the project does not name them itself.
pub fn make(
    dir: &Path,
    words: &str,
    from_main: bool,
    picked: &[String],
    cancel: &AtomicBool,
) -> Result<Copy> {
    let place = Place::find(dir)?;
    let root = &place.root;
    let from = if from_main {
        main_branch(&place)?.map(|main| main.oid)
    } else {
        tip(root, "HEAD")?
    };
    let from = from.ok_or("Kopyanın başlayacağı commit bulunamadı.")?;
    let inner = inside(root, dir)?;
    if !inner.is_empty() {
        let kind = run::maybe(root, &["cat-file", "-t", &format!("{from}:{inner}")]);
        if !matches!(&kind, Ok(Some(kind)) if kind == "tree") {
            return Err(format!(
                "{} klasörü {} commit’inde yok, bu yüzden kopyada açılamaz.",
                clean(&inner),
                short(&from)
            ));
        }
    }
    // A copy of a copy belongs to the project as well, and stands beside it.
    let project = home(root).unwrap_or_else(|| root.clone());
    let (branch, path) = room(&place, &project, &name(words))?;
    add(root, &path, &branch, &from, cancel)?;
    Ok(Copy {
        along: bring(root, &path, picked),
        trouble: String::new(),
        left: Loose::default(),
        work: Vec::new(),
        // Git writes its paths with the same strokes on every system, Windows does not.
        dir: path.join(inner).components().collect(),
        branch,
        top: path,
        root: root.clone(),
        from,
    })
}
/// Lets Git write the folder `path` from the commit `from`, on the new branch `branch`. When
/// that fails, neither of them stays.
pub(super) fn add(
    root: &Path,
    path: &Path,
    branch: &str,
    from: &str,
    cancel: &AtomicBool,
) -> Result<()> {
    let target = path.to_str().ok_or("Klasörün adı Git’e verilemiyor.")?;
    let mut git = run::local(root);
    git.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "submodule.recurse=false",
        "worktree",
        "add",
        "--quiet",
        "-b",
        branch,
        "--",
        target,
        from,
    ]);
    let limit = Limit {
        time: WRITING,
        cancel,
        hooks: true,
    };
    let failed = match run::gather_within(&mut git, vec![], limit) {
        Ok(a) if a.code == Some(0) => return Ok(()),
        Ok(a) => run::explain(&a.err),
        Err(e) if e == run::LATE => "Kopya 10 dakikada hazır olmadı ve durduruldu.".into(),
        Err(e) => e,
    };
    let left = give_up(root, path, branch, from);
    Err(format!("{failed}{left}"))
}
/// Takes away what is left of a copy that was not finished: only the folder that Git just made
/// for it, and the branch as long as it is still where it began.
fn give_up(root: &Path, path: &Path, branch: &str, from: &str) -> String {
    if let (true, Some(target)) = (path.join(".git").is_file(), path.to_str()) {
        // Twice: Git locks a work tree until its files are written.
        let args = ["worktree", "remove", "--force", "--force", "--", target];
        let _ = run::text(root, &args);
    }
    let full = format!("refs/heads/{branch}");
    let _ = run::text(root, &["update-ref", "-d", &full, from]);
    if path.symlink_metadata().is_ok() {
        return format!(" Yarım kalan klasör duruyor: {}", path.display());
    }
    String::new()
}
/// The folder `dir` as Git writes it, seen from the top of the project. Empty for the top.
fn inside(root: &Path, dir: &Path) -> Result<String> {
    let path = run::text(dir, &["rev-parse", "--show-prefix"])?;
    let path = path.trim_end_matches('/');
    // A folder in the submodule or through a link would lead elsewhere.
    if path.is_empty() || root.join(path).is_dir() {
        return Ok(path.into());
    }
    Err("Klasörün projedeki yeri bulunamadı.".into())
}
/// The folder of a copy: beside the project, with the names of both.
pub(super) fn beside(root: &Path, name: &str) -> Result<PathBuf> {
    let project = root.file_name().and_then(|name| name.to_str());
    let (Some(project), Some(above)) = (project, root.parent()) else {
        return Err("Projenin yanında yeni bir klasör açılamıyor.".into());
    };
    Ok(above.join(format!("{project}-{name}")))
}
/// The first name that no branch and no folder beside the project has.
fn room(place: &Place, project: &Path, name: &str) -> Result<(String, PathBuf)> {
    let mut why = String::new();
    for n in 1..=TRIES {
        let branch = match n {
            1 => name.to_owned(),
            n => format!("{name}-{n}"),
        };
        let path = beside(project, &branch)?;
        if path.symlink_metadata().is_ok() {
            continue;
        }
        match fresh(place, &branch) {
            Ok(()) => return Ok((branch, path)),
            Err(e) => why = e,
        }
    }
    Err(match why.is_empty() {
        true => "Projenin yanında bu adda çok fazla klasör var.".into(),
        false => why,
    })
}

/// The start of a file that Git writes for itself.
fn note(path: &Path) -> Option<String> {
    let mut text = String::new();
    let file = fs::File::open(path).ok()?;
    file.take(8192).read_to_string(&mut text).ok()?;
    Some(text.trim_end_matches(['\r', '\n']).to_owned())
}
/// The folder of the project that `dir` is a copy of. None when it is no copy. This reads two
/// small files and runs nothing, so it may look into folders that nobody has opened yet.
pub fn home(dir: &Path) -> Option<PathBuf> {
    // The assistants keep their own copies in such a folder, also when they are gone.
    let own = [".claude", "worktrees"];
    let parts: Vec<_> = dir.components().collect();
    let at = parts.windows(2).position(|two| {
        let same = |i: usize| two[i].as_os_str() == own[i];
        same(0) && same(1)
    });
    let at = at.filter(|at| *at > 1 && parts.len() > at + 2);
    if let Some(project) = at.map(|at| parts[..at].iter().collect::<PathBuf>())
        // The settings of Claude itself have the same name, but no project.
        && crate::model::home().is_none_or(|own| project != Path::new(&own))
    {
        let inner = project.join(parts[at? + 3..].iter().collect::<PathBuf>());
        return Some(if inner.is_dir() { inner } else { project });
    }
    let top = dir.ancestors().find(|d| d.join(".git").exists())?;
    let link = top.join(".git");
    if !link.is_file() {
        return None;
    }
    let own = PathBuf::from(note(&link)?.strip_prefix("gitdir: ")?);
    let own = if own.is_absolute() {
        own
    } else {
        top.join(own).canonicalize().ok()?
    };
    // A submodule has such a file too, but its place is `.git/modules`.
    let all = own.parent().filter(|p| p.ends_with(".git/worktrees"))?;
    let project = all.parent()?.parent()?;
    // Only a folder that the project knows is one of its copies.
    let back = PathBuf::from(note(&own.join("gitdir"))?);
    let back = if back.is_absolute() {
        back
    } else {
        own.join(back)
    };
    if back.canonicalize().ok()? != link.canonicalize().ok()? {
        return None;
    }
    let inner = project.join(dir.strip_prefix(top).ok()?);
    let home = if inner.is_dir() { &inner } else { project };
    // Git writes its paths with the same strokes on every system.
    Some(home.components().collect())
}

/// A copy that can go because all of its work is in commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    /// The top of the project, and of the copy.
    project: PathBuf,
    path: PathBuf,
    branch: Option<String>,
    head: String,
    /// Files that Git ignores. They go with the folder and nobody else has them.
    ignored: Vec<String>,
    more: usize,
}
impl Removal {
    pub fn prepare(dir: &Path) -> Result<Self> {
        let place = Place::find(dir)?;
        let path = place.root.clone();
        let project = home(&path).ok_or("Bu klasör bir projenin kopyası değil.")?;
        settled(&place)?;
        let (on, head) = head(&path)?;
        let mut changed = Vec::new();
        let mut count = 0;
        scan(&place, true, &mut |row: &Row| {
            count += 1;
            if changed.len() < NAMES {
                changed.push(clean(&row.change.path));
            }
            Take::Skip
        })?;
        if count > 0 {
            let more = match count - changed.len() {
                0 => String::new(),
                n => format!(" ve {n} dosya daha"),
            };
            return Err(format!(
                "Kopyada commit edilmemiş iş var: {}{more}. Önce commit et ya da geri al.",
                changed.join(", ")
            ));
        }
        if on.branch().is_none() {
            kept(&path)?;
        }
        let (ignored, more) = ignored(&path)?;
        Ok(Self {
            project,
            path,
            branch: on.branch().map(str::to_owned),
            head,
            ignored,
            more,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn project(&self) -> &Path {
        &self.project
    }
    /// The branch that stays behind with all of the work.
    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }
    /// Files that Git ignores, and how many more there are.
    pub fn ignored(&self) -> (&[String], usize) {
        (&self.ignored, self.more)
    }
    pub fn detail(&self) -> String {
        let mut words = format!("Kopya · {}", self.path.display());
        if let Some(branch) = &self.branch {
            words.push_str(&format!("\nDal · {} (projede kalır)", clean(branch)))
        }
        if !self.ignored.is_empty() {
            let more = match self.more {
                0 => String::new(),
                n => format!(" ve {n} tane daha"),
            };
            words.push_str(&format!(
                "\nGit’in yok saydığı ve silinecek olanlar · {}{more}",
                self.ignored.join(", ")
            ))
        }
        words
    }
    pub fn apply(self) -> Result<String> {
        if Self::prepare(&self.path)? != self {
            return Err("Kopya bu arada değişti. Yeniden dene.".into());
        }
        if held(&self.path) {
            return Err("Bu klasörü başka bir program kullanıyor. Orada açık olan terminali, sunucuyu ya da düzenleyiciyi kapat, sonra yeniden dene.".into());
        }
        let own = Place::find(&self.path)?.git;
        // Without force. Git looks once more and refuses when something would be lost.
        let left = match remove(&self.project, &self.path, &[]) {
            Ok(()) => String::new(),
            // It could not delete a file and has given the copy up all the same.
            Err(_) if !own.exists() => format!(
                " Bir program kullandığı için klasörün kalanı silinemedi, elle sil: {}",
                self.path.display()
            ),
            Err(why) => return Err(why),
        };
        Ok(match &self.branch {
            Some(branch) => format!("Kopya kaldırıldı. {} dalı duruyor.{left}", clean(branch)),
            None => format!("Kopya kaldırıldı.{left}"),
        })
    }
}
/// A program works in this folder, so Windows would not let it go. Git would find out
/// only after it has deleted the files. One that has just ended, or only looks at new
/// files, is gone in a moment.
#[cfg(windows)]
fn held(dir: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const FOLDER: u32 = 0x0200_0000;
    const IN_USE: i32 = 32;
    let mut open = std::fs::OpenOptions::new();
    let open = open.access_mode(DELETE).share_mode(7).custom_flags(FOLDER);
    let in_use = || {
        let tried = open.open(dir);
        tried.is_err_and(|e| e.raw_os_error() == Some(IN_USE))
    };
    let until = std::time::Instant::now() + MOMENT;
    while in_use() {
        if std::time::Instant::now() > until {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50))
    }
    false
}
#[cfg(windows)]
const MOMENT: std::time::Duration = std::time::Duration::from_secs(2);
#[cfg(not(windows))]
fn held(_: &Path) -> bool {
    false
}
fn remove(project: &Path, path: &Path, how: &[&str]) -> Result<()> {
    let target = path.to_str().ok_or("Geçersiz klasör.")?;
    let mut git = run::local(project);
    git.args(["worktree", "remove"]).args(how);
    git.args(["--", target]);
    let limit = Limit {
        time: WRITING,
        cancel: &AtomicBool::new(false),
        hooks: true,
    };
    let answer = run::gather_within(&mut git, vec![], limit)?;
    match answer.code {
        Some(0) => Ok(()),
        _ => Err(refused(&answer.err)),
    }
}
fn refused(err: &str) -> String {
    if err.contains("containing submodules") {
        return "Kopyada alt modül var, Git onu kendisi kaldıramıyor. Klasörü elle silip terminalde git worktree prune çalıştır.".into();
    }
    if err.contains("locked working tree") {
        return "Kopya kilitli. Kilidi terminalde git worktree unlock ile aç, sonra tekrar dene."
            .into();
    }
    run::explain(err)
}
/// Files that Git ignores, folders as one, and how many more there are.
fn ignored(root: &Path) -> Result<(Vec<String>, usize)> {
    let mut git = run::local(root);
    git.args([
        "ls-files",
        "-z",
        "--others",
        "--ignored",
        "--exclude-standard",
        "--directory",
    ]);
    let (mut names, mut more) = (Vec::new(), 0);
    run::records(&mut git, &mut |name| {
        if names.len() < NAMES {
            names.push(clean(&String::from_utf8_lossy(name)))
        } else {
            more += 1
        }
        true
    })?;
    Ok((names, more))
}

#[cfg(test)]
mod tests;
