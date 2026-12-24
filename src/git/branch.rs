//! The list of branches, and switching without losing anything.
use super::remotes::{Remotes, default_branch, inside};
use super::run::{self, Answer, Limit, Place};
use super::status::{Head, Kind, Listing, Row, Take, base, head, scan, settled, short, tip};
use super::{Path, PathBuf, Result};
use crate::model::{clean, title};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

/// As many local ones, and as many again from the remotes.
const BRANCHES: usize = 500;
/// Filters such as Git LFS download files while they are written.
const SWITCHING: Duration = Duration::from_secs(600);
pub(super) const NAMES: usize = 10;
pub(super) const SLOW: &str = "Dosyaların güncellenmesi 10 dakikada bitmedi ve durduruldu. Bazıları değişmiş olabilir, değişiklik listesine bak.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// What `Switch::prepare` takes: `iş` for a local branch, `origin/iş` for one of a remote.
    pub name: String,
    pub current: bool,
    /// The remote it belongs to. None for a local branch.
    pub remote: Option<String>,
    pub upstream: Option<String>,
    /// The other work tree that has this branch open.
    pub worktree: Option<PathBuf>,
    /// Time of the last commit, in seconds since 1970.
    pub at: i64,
    /// First line of the last commit. Cleaned but untrusted.
    pub subject: String,
    pub default: bool,
    /// A local branch follows this one of a remote. To work on it, that is the one to go to.
    pub followed: bool,
}
impl Branch {
    /// The name that no other one has. A local branch can be called `origin/iş` as well.
    pub fn full(&self) -> String {
        let kind = if self.remote.is_some() {
            "remotes"
        } else {
            "heads"
        };
        format!("refs/{kind}/{}", self.name)
    }
}

/// Local branches and those of the remotes, newest first. One of a remote that a local branch
/// follows is only listed when it has another name than that one, or other commits. True means
/// that the list was shortened.
pub fn branches(dir: &Path) -> Result<(Vec<Branch>, bool)> {
    let place = Place::find(dir)?;
    let settings = Remotes::read(&place.root)?;
    let mut defaults = HashMap::<String, Option<String>>::new();
    let mut is_default = |remote: Option<&str>, name: &str| {
        let known = remote.and_then(|remote| {
            let seen = defaults.entry(remote.into());
            seen.or_insert_with(|| default_branch(&place, remote))
                .clone()
        });
        known.map_or(matches!(name, "main" | "master"), |known| known == name)
    };
    let (mut list, mut cut) = (Vec::new(), false);
    let mut followed = HashSet::new();
    // The commits of the listed ones, by what they follow and their own name.
    let mut tips = HashMap::new();
    refs(&place.root, "refs/heads", &mut |r| {
        if !r.upstream.is_empty() {
            followed.insert(r.upstream.clone());
        }
        // A menu without the branch one is on would make no sense.
        if list.len() >= BRANCHES && !r.current {
            cut = true;
        } else if let Some(name) = r.name.strip_prefix("refs/heads/") {
            let default = is_default(settings.push(name), name);
            list.push(r.branch(name, None, default));
            tips.insert((r.upstream.clone(), name.to_owned()), r.oid);
        }
        true
    })?;
    let mut room = BRANCHES;
    refs(&place.root, "refs/remotes", &mut |r| {
        let full = r.name.strip_prefix("refs/remotes/").unwrap_or_default();
        // `origin/HEAD` is only a pointer. Without its remote a branch cannot be followed.
        let Some((remote, name)) = settings.split(full).filter(|_| r.link.is_empty()) else {
            return true;
        };
        // The same commits are in the list under the same name.
        if tips.get(&(r.name.clone(), name.to_owned())) == Some(&r.oid) {
            return true;
        }
        // One that is followed takes no room of the others.
        let followed = followed.contains(&r.name);
        if !followed && room == 0 {
            cut = true;
            return false;
        }
        room -= usize::from(!followed);
        let default = is_default(Some(remote), name);
        list.push(Branch {
            followed,
            ..r.branch(full, Some(remote), default)
        });
        true
    })?;
    drop_sent(&place.root, &mut list);
    list.sort_by_key(|b| Reverse(b.at));
    Ok((list, cut))
}
/// What the open branch has sent is no news for it. The one that it follows is left out until that
/// has a commit of its own. Where Git cannot tell, it stays.
fn drop_sent(root: &Path, list: &mut Vec<Branch>) {
    let open = list.iter().find(|b| b.current);
    let name = open.and_then(|b| b.upstream.clone());
    let sent = |b: &Branch| b.followed && Some(&b.name) == name.as_ref();
    if let Some(at) = list.iter().position(sent)
        && inside(root, &list[at].full(), "HEAD").unwrap_or(false)
    {
        list.remove(at);
    }
}

/// One reference in full form, such as `refs/heads/iş`.
pub(super) struct Ref {
    name: String,
    current: bool,
    /// The reference this one points to, for a symbolic one.
    link: String,
    pub(super) upstream: String,
    pub(super) worktree: String,
    at: i64,
    subject: String,
    oid: String,
}
impl Ref {
    fn branch(&self, name: &str, remote: Option<&str>, default: bool) -> Branch {
        let open = !self.worktree.is_empty() && !self.current;
        let upstream = ["refs/remotes/", "refs/heads/"]
            .iter()
            .find_map(|prefix| self.upstream.strip_prefix(prefix));
        Branch {
            name: name.into(),
            current: self.current,
            remote: remote.map(Into::into),
            upstream: upstream.map(Into::into),
            worktree: open.then(|| PathBuf::from(&self.worktree)),
            at: self.at,
            subject: title(&self.subject),
            default,
            followed: false,
        }
    }
}

/// Newest first. Returning false ends the listing.
fn refs(root: &Path, which: &str, each: &mut dyn FnMut(Ref) -> bool) -> Result<()> {
    let mut git = run::local(root);
    git.args([
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname)%00%(HEAD)%00%(symref)%00%(upstream)%00%(worktreepath)%00%(committerdate:unix)%00%(contents:subject)%00%(objectname)%00",
        which,
    ]);
    let mut row = Vec::<Vec<u8>>::new();
    run::records(&mut git, &mut |field| {
        row.push(field.to_vec());
        if row.len() < 8 {
            return true;
        }
        let text = |i: usize| String::from_utf8_lossy(&row[i]).into_owned();
        // Every row but the first starts with the line break that ends the one before.
        let name = String::from_utf8(row[0].trim_ascii_start().to_vec());
        let more = name.map_or(true, |name| {
            each(Ref {
                name,
                current: row[1] == b"*",
                link: text(2),
                upstream: text(3),
                worktree: text(4),
                at: text(5).parse().unwrap_or_default(),
                subject: text(6),
                oid: text(7),
            })
        });
        row.clear();
        more
    })
}
pub(super) fn lookup(root: &Path, name: &str) -> Result<Option<Ref>> {
    let mut found = None;
    refs(root, name, &mut |r| {
        // The pattern also matches everything below a folder of that name.
        if r.name == name {
            found = Some(r);
        }
        false
    })?;
    Ok(found)
}

/// Refuses a name that cannot become a new branch, with the reason.
pub(super) fn fresh(place: &Place, name: &str) -> Result<()> {
    if name.is_empty() {
        return Err("Dal adı boş. Bir ad yaz.".into());
    }
    let same = |answer: Option<String>| answer.as_deref() == Some(name);
    let valid = name.len() <= 200
        && clean(name) == name
        // Git would accept these two and mean something else.
        && name != "@"
        && !name.starts_with("refs/")
        && run::maybe(&place.root, &["check-ref-format", "--branch", name]).is_ok_and(same);
    if !valid {
        return Err(
            "Bu ad dal adı olamaz. Boşluk ve ~ ^ : ? * [ \\ .. kullanma, - ile başlatma.".into(),
        );
    }
    match clash(&place.root, name)? {
        Some((true, other)) => {
            return Err(format!(
                "{other} adında bir dal zaten var. Başka bir ad yaz."
            ));
        }
        Some((false, other)) => {
            return Err(format!(
                "{other} dalı varken {name} açılamaz. Başka bir ad yaz."
            ));
        }
        None => {}
    }
    if lookup(&place.root, &format!("refs/remotes/{name}"))?.is_some() {
        return Err(format!(
            "{name} uzaktaki bir dalın adı. Başka bir ad yaz ya da listeden o dalı seç."
        ));
    }
    Ok(())
}

/// Two names that differ only in small and capital letters are the same file here.
pub(super) fn folds(root: &Path) -> Result<bool> {
    let args = ["config", "--type=bool", "--get", "core.ignoreCase"];
    Ok(run::maybe(root, &args)?.as_deref() == Some("true"))
}
/// The branch that leaves no room for a new one. True when it has the same name.
fn clash(root: &Path, name: &str) -> Result<Option<(bool, String)>> {
    let folds = folds(root)?;
    let on_disk = |name: &str| {
        if folds {
            name.to_lowercase()
        } else {
            name.into()
        }
    };
    let new = on_disk(name);
    let mut clash = None;
    refs(root, "refs/heads", &mut |r| {
        let other = r.name.strip_prefix("refs/heads/").unwrap_or_default();
        let old = on_disk(other);
        // On disk one would have to be a file and a folder at the same time.
        let nested = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|r| r.starts_with('/'));
        if old == new || nested(&new, &old) || nested(&old, &new) {
            clash = Some((old == new, clean(other)));
        }
        clash.is_none()
    })?;
    Ok(clash)
}

/// Reads HEAD and refuses when something has to be finished first.
pub(super) fn ready(place: &Place) -> Result<Listing> {
    settled(place)?;
    let conflicts = &mut |row: &Row| match row.change.kind {
        Kind::Conflict => Take::Keep,
        _ => Take::Skip,
    };
    let list = scan(place, false, conflicts)?.ok_or(run::LATE)?;
    list.solved()?;
    Ok(list)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Local,
    New,
    /// A branch of a remote, and the name of the local one that will follow it.
    Follow(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    place: Place,
    from: Head,
    oid: String,
    name: String,
    to: Target,
    /// The commit that the files will show.
    tip: String,
}
impl Switch {
    /// `name` is one from `branches`, or a new one when `create` is set.
    pub fn prepare(dir: &Path, name: &str, create: bool) -> Result<Self> {
        let place = Place::find(dir)?;
        let list = ready(&place)?;
        let (from, oid) = (list.head, list.oid);
        if from.branch() == Some(name) {
            return Err(format!("Zaten {} dalındasın.", clean(name)));
        }
        let (name, to, tip) = if create {
            fresh(&place, name)?;
            (name.into(), Target::New, oid.clone())
        } else {
            let found = Self::find(&place, &from, name)?;
            if matches!(from, Head::Detached(_)) {
                kept(&place.root)?;
            }
            found
        };
        Ok(Self {
            place,
            from,
            oid,
            name,
            to,
            tip,
        })
    }
    fn find(place: &Place, from: &Head, name: &str) -> Result<(String, Target, String)> {
        let root = &place.root;
        let local = |r: &Ref, name: &str| {
            // Git reads such a name as an option, and `-Cx` would reset the branch x.
            if name.starts_with('-') {
                return Err(format!(
                    "Bu dalın adı - ile başlıyor, bu yüzden Git ona geçemiyor. Terminalde git branch -m -- {} YENİ_AD ile adını değiştir.",
                    clean(name)
                ));
            }
            free(r, name)?;
            Ok((name.to_owned(), Target::Local, newest(root, &r.name)?))
        };
        if let Some(r) = lookup(root, &format!("refs/heads/{name}"))? {
            return local(&r, name);
        }
        let full = format!("refs/remotes/{name}");
        let settings = Remotes::read(root)?;
        let (Some(_), Some((_, short))) = (lookup(root, &full)?, settings.split(name)) else {
            return Err(format!(
                "{} adında bir dal yok. Listeyi yenile.",
                clean(name)
            ));
        };
        match lookup(root, &format!("refs/heads/{short}"))? {
            _ if from.branch() == Some(short) => Err(format!("Zaten {short} dalındasın.")),
            // Somebody already works on it here. Then that branch is meant.
            Some(r) if r.upstream == full => local(&r, short),
            Some(_) => Err(format!(
                "{short} adında başka bir dal zaten var. Listeden onu seç."
            )),
            None => {
                fresh(place, short)?;
                let tip = newest(root, &full)?;
                Ok((name.into(), Target::Follow(short.into()), tip))
            }
        }
    }
    /// The name it was asked for.
    pub(super) fn name(&self) -> &str {
        &self.name
    }
    /// Files with open changes that Git would have to write over.
    pub(super) fn blockers(&self) -> Result<Vec<String>> {
        blockers(&self.place, &self.oid, &self.tip)
    }
    /// The local branch that HEAD will be on.
    pub(super) fn local(&self) -> &str {
        match &self.to {
            Target::Follow(name) => name,
            _ => &self.name,
        }
    }
    pub fn title(&self) -> String {
        match self.to {
            Target::New => format!("{} dalını aç", self.name),
            _ => format!("{} dalına geç", clean(self.local())),
        }
    }
    pub fn detail(&self) -> String {
        let from = match &self.from {
            Head::Branch(name) | Head::Unborn(name) => clean(name),
            Head::Detached(id) => format!("ayrık HEAD {id}"),
        };
        let what = match &self.to {
            Target::Local => "Dosyalar bu dalın son haline geçer.",
            Target::New => "Yeni dal bulunduğun commit’ten ayrılır. Dosyalar değişmez.",
            Target::Follow(_) => "Uzaktaki dalı izleyen yerel bir dal açılır.",
        };
        format!(
            "Şimdiki dal · {from}\nHedef · {}\n{what} Commit edilmemiş değişikliklerin silinmez. Üzerlerine yazılacaksa geçiş yapılmaz.",
            clean(&self.name)
        )
    }
    pub fn apply(self) -> Result<String> {
        let root = &self.place.root;
        if Self::prepare(root, &self.name, self.to == Target::New)? != self {
            return Err("Dal bu arada değişti. Listeyi yenileyip tekrar dene.".into());
        }
        let limit = Limit {
            time: SWITCHING,
            cancel: &AtomicBool::new(false),
            hooks: true,
        };
        let answer = run::gather_within(&mut self.git(), vec![], limit);
        if head(root)?.0.branch() == Some(self.local()) {
            return Ok(self.done(answer));
        }
        Err(match answer {
            // It starts at the same commit, so no file was touched.
            Ok(a) if self.to == Target::New => run::explain(&a.err),
            Ok(a) => busy(self.local(), &a.err)
                .unwrap_or_else(|| stuck(&self.place, &self.oid, &self.tip, &a.err)),
            Err(e) if e == run::LATE => SLOW.into(),
            Err(e) => e,
        })
    }
    fn git(&self) -> Command {
        let mut git = run::user(&self.place.root);
        run::english(&mut git).args([
            "switch",
            "--no-guess",
            "--no-progress",
            // An ignored file may well be the only copy of something.
            "--no-overwrite-ignore",
        ]);
        match &self.to {
            Target::Follow(local) => {
                let full = format!("refs/remotes/{}", self.name);
                git.args(["--create", local, "--track", &full]);
            }
            Target::New => {
                git.args(["--create", &self.name]);
            }
            Target::Local => {
                git.arg(&self.name);
            }
        }
        git
    }
    /// The branch has changed, which does not mean that everything went well.
    fn done(&self, answer: Result<Answer>) -> String {
        const HOOK: &str = "Ama sonrasında bir hata oldu, post-checkout hook’undan gelebilir.";
        let done = match self.to {
            Target::New => format!("{} dalı açıldı.", self.name),
            _ => format!("{} dalına geçildi.", clean(self.local())),
        };
        let (hint, problem) = match answer {
            Ok(a) if a.code != Some(0) => (HOOK, run::gist(&a.err)),
            // Git goes on when it cannot write a single file.
            Ok(a) if run::complains(&a.err) => (
                "Ama Git bazı dosyalarda hata bildirdi, değişiklik listesine bak.",
                run::gist(&a.err),
            ),
            Ok(_) => return done,
            Err(e) => (HOOK, e),
        };
        format!("{done} {hint} {problem}").trim_end().into()
    }
}

fn newest(root: &Path, name: &str) -> Result<String> {
    tip(root, name)?.ok_or_else(|| "Dalın son commit’i okunamadı. Listeyi yenile.".into())
}
fn free(r: &Ref, name: &str) -> Result<()> {
    if r.worktree.is_empty() || r.current {
        return Ok(());
    }
    Err(opened_in(name, &r.worktree))
}
pub(super) fn opened_in(name: &str, folder: &str) -> String {
    let hint = if Path::new(folder).is_dir() {
        "O klasörü aç ya da başka bir dal seç."
    } else {
        "O klasör artık yok. Terminalde git worktree prune çalıştır, sonra tekrar dene."
    };
    format!(
        "{} dalı başka bir çalışma ağacında açık: {}. {hint}",
        clean(name),
        clean(folder)
    )
}
/// Another work tree is on no branch while it rebases or bisects this one. Only the refusal of
/// Git tells that it is taken.
fn busy(name: &str, err: &str) -> Option<String> {
    let marks = [
        "' is already used by worktree at '",
        "' is already checked out at '",
    ];
    let (_, rest) = marks.iter().find_map(|mark| err.split_once(mark))?;
    Some(opened_in(name, rest.lines().next()?.strip_suffix('\'')?))
}
/// Commits made without a branch are easy to lose: nothing leads back to them.
pub(super) fn kept(root: &Path) -> Result<()> {
    let args = ["rev-list", "--count", "--max-count=1", "HEAD", "--not"];
    let all = [&args[..], &["--branches", "--remotes", "--tags"]].concat();
    if run::text(root, &all)? == "0" {
        return Ok(());
    }
    let head = run::text(root, &["rev-parse", "HEAD"])?;
    Err(format!(
        "Buradaki son commit ({}) hiçbir dalda değil. Kaybolmaması için önce yeni bir dal aç.",
        short(&head)
    ))
}

/// Why Git did not bring the files from one commit to another.
pub(super) fn stuck(place: &Place, from: &str, to: &str, err: &str) -> String {
    // This word ends Git's own list of files in the way. It has not touched anything then.
    if err.lines().any(|line| line == "Aborting") {
        return match blockers(place, from, to) {
            Ok(files) if !files.is_empty() => format!(
                "Dalın ve dosyaların aynı kaldı, çünkü şunların üzerine yazılacaktı: {}. Önce onları commit et ya da başka bir yere taşı, sonra tekrar dene.",
                files.join(", ")
            ),
            _ => run::explain(err),
        };
    }
    // A filter such as Git LFS can fail, or a folder can be read-only. The files before that
    // one are written already.
    let half = || {
        format!(
            "Git dosyaları güncellerken durdu, bazıları değişmiş olabilir. Değişiklik listesine bak. {}",
            run::gist(err)
        )
    };
    run::known(err).map_or_else(|| half().trim_end().into(), Into::into)
}
/// The files that keep Git from moving the work tree from one commit to another: changed here
/// and different there, or not tracked here but part of the other commit.
fn blockers(place: &Place, from: &str, to: &str) -> Result<Vec<String>> {
    let mut changed = HashSet::new();
    scan(place, false, &mut |row| {
        if changed.len() < 100_000 {
            changed.insert(row.change.path.clone());
        }
        Take::Skip
    })?;
    let from = base(&place.root, from)?;
    let mut git = run::local(&place.root);
    git.args([
        "diff-tree",
        "-r",
        "-z",
        "--no-renames",
        "--name-status",
        &from,
        to,
    ]);
    let (mut found, mut added) = (Vec::new(), None);
    run::records(&mut git, &mut |field| {
        // Status and name take turns.
        let Some(new) = added.take() else {
            added = Some(field == b"A");
            return true;
        };
        let name = String::from_utf8_lossy(field);
        let blocker = if changed.contains(&*name) {
            Some(&*name)
        } else if new {
            occupant(&place.root, &name)
        } else {
            None
        };
        if let Some(name) = blocker.map(clean)
            && !found.contains(&name)
        {
            found.push(name);
        }
        found.len() < NAMES
    })?;
    if found.len() == NAMES {
        found.push("…".into());
    }
    Ok(found)
}
/// What is there already in place of a new file: something of the same name, or a file where
/// one of its folders has to be.
pub(super) fn occupant<'a>(root: &Path, name: &'a str) -> Option<&'a str> {
    let folders = name.match_indices('/').map(|(i, _)| &name[..i]);
    let file = |path: &&str| {
        let meta = root.join(path).symlink_metadata();
        meta.is_ok_and(|m| !m.is_dir())
    };
    let mut folders = folders.filter(file);
    let own = || root.join(name).symlink_metadata().is_ok().then_some(name);
    folders.next().or_else(own)
}

#[cfg(test)]
mod tests;
