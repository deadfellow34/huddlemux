//! Push, pull and fetch. None of them forces anything, and none can ask for a password.
use super::super::branch::{NAMES, SLOW, occupant, ready, stuck};
use super::super::remotes::{Remotes, Target, is_default, page};
use super::super::run::{self, End, Limit, Place, without_login};
use super::super::status::{Head, head, tip};
use super::join::spared;
use super::{Done, Ended, Failure, Job, Path, Phase, READING, Result, Step, Temp, WRITING, listed};
use crate::model::{clean, title};
use std::{
    collections::HashSet,
    env,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const COMMITS: usize = 50;
pub(super) const CHANGED: &str =
    "Dal ya da uzak depo ayarı bu arada değişti. Listeyi yenile, sonra tekrar dene.";
const NO_REMOTE: &str =
    "Uzak depo ayarlanmamış. Terminalde git remote add origin ADRES çalıştır, sonra tekrar dene.";
pub(super) type Outcome = std::result::Result<Done, Failure>;

/// Sends the commits of the current branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Push {
    place: Place,
    branch: String,
    oid: String,
    target: Target,
    /// The commit that the branch of the remote was at when it was last seen.
    known: Option<String>,
    /// Remote and branch, such as `origin/iş`.
    pub destination: String,
    /// The address that Git will contact, without a login. Several are separated by commas.
    pub address: String,
    /// The branch does not exist there yet, as far as we know.
    pub first: bool,
    /// The commits go straight to the default branch of the remote.
    pub default: bool,
    /// First lines of the newest commits, at most 50. Cleaned but untrusted.
    pub commits: Vec<String>,
    pub total: u32,
}
impl Push {
    pub fn prepare(dir: &Path) -> Result<Self> {
        let place = Place::find(dir)?;
        let root = &place.root;
        let (branch, oid) = Self::branch(root)?;
        let settings = Remotes::read(root)?;
        let Some(target) = settings.target(&place, &branch) else {
            return Err(if settings.names().is_empty() {
                NO_REMOTE.into()
            } else {
                "Birden çok uzak depo var. Terminalde git config remote.pushDefault AD ile birini seç."
                    .to_owned()
            });
        };
        let known = match &target.tracking {
            Some(name) => tip(root, name)?,
            None => None,
        };
        let destination = target.label();
        let not = match &known {
            Some(known) => {
                Self::sendable(root, known, &oid, &destination)?;
                known.clone()
            }
            None => settings.known(&target.remote),
        };
        Ok(Self {
            address: shown(&settings.addresses(root, &target.remote, true)?),
            first: known.is_none() && target.tracking.is_some(),
            default: is_default(&place, Some(&target.remote), &target.name),
            commits: subjects(root, &oid, &not)?,
            total: count(root, &oid, &not)?,
            destination,
            place,
            branch,
            oid,
            target,
            known,
        })
    }
    fn branch(root: &Path) -> Result<(String, String)> {
        match head(root)? {
            (Head::Branch(name), oid) => Ok((name, oid)),
            (Head::Unborn(_), _) => {
                Err("Bu dalda henüz commit yok. Önce bir commit oluştur.".into())
            }
            (Head::Detached(_), _) => {
                Err("HEAD hiçbir dalda değil. Göndermek için önce yeni bir dal aç.".into())
            }
        }
    }
    fn sendable(root: &Path, known: &str, oid: &str, destination: &str) -> Result<()> {
        match (count(root, oid, known)?, count(root, known, oid)?) {
            (0, 0) => Err(format!(
                "Gönderilecek yeni commit yok. {destination} güncel."
            )),
            (0, n) => Err(format!(
                "Gönderilecek yeni commit yok. {destination} dalında sende olmayan {n} commit var. Önce onları al."
            )),
            (_, 0) => Ok(()),
            (ours, theirs) => Err(format!(
                "Dallar ayrışmış: sende {ours}, {destination} dalında {theirs} farklı commit var. Terminalde git pull --rebase ile birleştir, sonra gönder."
            )),
        }
    }
    pub fn title(&self) -> String {
        match self.total {
            0 => format!("{} dalına gönder", self.destination),
            n => format!("{n} commit’i {} dalına gönder", self.destination),
        }
    }
    pub fn detail(&self) -> String {
        let mut text = format!("Hedef · {}\nAdres · {}", self.destination, self.address);
        if self.default {
            text.push_str("\nBu, uzak deponun varsayılan dalı. Commit’ler doğrudan ona eklenir.");
        }
        if self.first {
            text.push_str("\nBu dal uzakta ilk kez oluşturulur.");
        }
        listed(
            &mut text,
            "Commit",
            &self.commits,
            self.total as usize,
            COMMITS,
        );
        text
    }
    pub fn run(self, report: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Outcome {
        let mut job = Job::new(report, cancel, WRITING);
        job.say(Phase::Push);
        let root = &self.place.root;
        if Self::prepare(root)? != self {
            return Err(CHANGED.into());
        }
        let temp = Temp::new()?;
        let mut git = online(root)?;
        git.args(["push", "--porcelain", "--progress"]);
        if self.target.follow {
            git.arg("--set-upstream");
        }
        let spec = format!("refs/heads/{}:refs/heads/{}", self.branch, self.target.name);
        let ended = job.watch(
            git.args(["--", &self.target.remote, &spec]),
            Phase::Push,
            &temp,
            &mut |_| {},
        )?;
        let mut message = match (self.first, self.total) {
            (true, _) => format!("{} dalı oluşturuldu ve gönderildi.", self.destination),
            (false, 0) => format!("{} dalına gönderildi.", self.destination),
            (false, n) => format!("{n} commit {} dalına gönderildi.", self.destination),
        };
        if ended.end != End::Done(Some(0)) {
            // Git notes what the remote accepted, even when something else went wrong.
            let there = match &self.target.tracking {
                Some(name) => tip(root, name)?,
                None => None,
            };
            if there.as_ref() != Some(&self.oid) {
                return Err(failed(
                    ended,
                    true,
                    "Gönderme durduruldu. Commit’ler yine de ulaşmış olabilir. Emin olmak için uzak depoyu denetle.",
                ));
            }
            message.push_str(match ended.end {
                End::Done(_) => " Ama Git başka bir hata bildirdi. Ayrıntısı çıktıda.",
                _ => " Git bundan sonra durduruldu.",
            });
        }
        Ok(Done::new(message, ended.output))
    }
}

/// Brings the current branch to the state of the one it follows, as long as that needs no merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pull {
    place: Place,
    branch: String,
    oid: String,
    target: Target,
    /// Remote and branch, such as `origin/iş`.
    pub source: String,
    /// The address that Git will contact, without a login.
    pub address: String,
}
impl Pull {
    pub fn prepare(dir: &Path) -> Result<Self> {
        let place = Place::find(dir)?;
        let list = ready(&place)?;
        let Some(branch) = list.head.branch() else {
            return Err("HEAD hiçbir dalda değil. Önce bir dala geç, sonra tekrar dene.".into());
        };
        let settings = Remotes::read(&place.root)?;
        let Some(target) = settings.source(branch) else {
            return Err(if settings.names().is_empty() {
                NO_REMOTE.into()
            } else {
                format!(
                    "{} uzaktaki bir dalı izlemiyor. Dal uzakta yoksa önce gönder (push). Varsa terminalde git branch --set-upstream-to=UZAK/DAL çalıştır.",
                    clean(branch)
                )
            });
        };
        Ok(Self {
            source: target.label(),
            address: shown(&settings.addresses(&place.root, &target.remote, false)?),
            branch: branch.into(),
            oid: list.oid,
            place,
            target,
        })
    }
    pub fn title(&self) -> String {
        format!("{} dalındaki yenilikleri al", self.source)
    }
    pub fn detail(&self) -> String {
        format!(
            "Kaynak · {}\nAdres · {}\nDal · {}\nDalın yalnızca ileri alınır. Dallar ayrışmışsa ya da bir dosyanın üzerine yazılacaksa dosyaların aynı kalır.",
            self.source,
            self.address,
            clean(&self.branch)
        )
    }
    pub fn run(self, report: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Outcome {
        let mut job = Job::new(report, cancel, READING);
        job.say(Phase::Fetch);
        let root = &self.place.root;
        if Self::prepare(root)? != self {
            return Err(CHANGED.into());
        }
        let fetched = fetch(&mut job, root, &self.target.remote)?;
        let stay = |message| {
            Err(Failure {
                message,
                output: fetched.output.clone(),
            })
        };
        // Meanwhile somebody may have switched, and the wrong branch would move.
        let (now, oid) = head(root)?;
        if now.branch() != Some(&self.branch) || oid != self.oid {
            return stay(CHANGED.into());
        }
        let tracking = self.target.tracking.as_deref().unwrap_or_default();
        let Some(new) = tip(root, tracking)? else {
            return stay(format!(
                "{} dalı uzakta yok. Silinmiş olabilir. Başka bir dala geç ya da bu dalı yeniden gönder.",
                self.source
            ));
        };
        let theirs = count(root, &new, &self.oid)?;
        if theirs == 0 {
            return Ok(Done::new("Yeni commit yok, dalın güncel.", fetched.output));
        }
        let ours = match self.oid.as_str() {
            "" => 0,
            old => count(root, old, &new)?,
        };
        if ours > 0 {
            return stay(format!(
                "Dallar ayrışmış: sende {ours}, {} dalında {theirs} farklı commit var. Dosyaların aynı kaldı. Terminalde git pull --rebase ile birleştir.",
                self.source
            ));
        }
        if job.cancelled() {
            return stay("İptal edildi. Dosyaların aynı kaldı.".into());
        }
        if self.oid.is_empty() {
            let there = in_the_way(root, &new)?;
            if !there.is_empty() {
                return stay(spared(&there));
            }
        }
        self.update(&mut job, &new, theirs)
    }
    fn update(&self, job: &mut Job<'_>, new: &str, count: u32) -> Outcome {
        // The caller has seen that nothing here is missing there.
        let how = ["--ff-only"];
        let merged = advance(job, &self.place.root, "pull --ff-only", &how, new)?;
        if tip(&self.place.root, "HEAD")?.as_deref() == Some(new) {
            let words = format!("{count} yeni commit alındı.{}", after(&merged.end));
            return Ok(Done::new(words, merged.output));
        }
        let message = match merged.end {
            End::Late => SLOW.into(),
            _ => stuck(&self.place, &self.oid, new, &merged.output),
        };
        Err(Failure {
            message,
            output: merged.output,
        })
    }
}

/// What the first commit of a branch would write over. Without a commit of its own Git does not
/// honour `--no-overwrite-ignore`. What is staged it still spares by itself.
fn in_the_way(root: &Path, new: &str) -> Result<Vec<String>> {
    let mut known = HashSet::new();
    run::records(run::local(root).args(["ls-files", "-z"]), &mut |name| {
        known.insert(name.to_owned());
        true
    })?;
    let (mut found, mut alike) = (Vec::new(), Vec::new());
    let mut git = run::local(root);
    run::records(git.args(["ls-tree", "-r", "-z", new]), &mut |row| {
        // Mode, kind and id, and behind a tab the name.
        let Some(tab) = row.iter().position(|b| *b == b'\t') else {
            return true;
        };
        let (about, name) = (String::from_utf8_lossy(&row[..tab]), &row[tab + 1..]);
        if known.contains(name) {
            return true;
        }
        let name = String::from_utf8_lossy(name);
        let Some(there) = occupant(root, &name) else {
            return true;
        };
        let meta = root.join(there).symlink_metadata();
        let (file, folder) = meta.map_or((false, false), |m| (m.is_file(), m.is_dir()));
        // `hash-object` reads one name in each line, and this sign at its start in another way.
        let plain = !name.contains('\n') && !name.starts_with('"');
        let whole = there == name;
        if whole && folder && about.starts_with("160000") {
            // The place of a submodule stays as it is.
        } else if whole && file && plain && about.starts_with("100") {
            let id = about.rsplit(' ').next().unwrap_or_default();
            alike.push((name.to_string(), id.to_owned()))
        } else {
            found.push(clean(there))
        }
        true
    })?;
    found.extend(unlike(root, &alike)?);
    found.sort_unstable();
    found.dedup();
    if found.len() > NAMES {
        found.truncate(NAMES);
        found.push("…".into())
    }
    Ok(found)
}
/// Those of the files whose bytes are not the ones of their blob. Filters are left out: one can
/// take something away that only this file has.
fn unlike(root: &Path, files: &[(String, String)]) -> Result<Vec<String>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let names: String = files.iter().map(|(name, _)| format!("{name}\n")).collect();
    let mut git = run::local(root);
    git.args(["hash-object", "--no-filters", "--stdin-paths"]);
    let answer = run::gather(&mut git, names.into_bytes())?;
    // One that cannot be read ends the list, and then the rest counts as different.
    let told = String::from_utf8_lossy(&answer.out);
    let mut ids = told.lines();
    let other = files.iter().filter(|(_, id)| ids.next() != Some(id));
    Ok(other.map(|(name, _)| clean(name)).collect())
}

/// Merges a commit into the open branch. Files are changing here, so a request to stop has to
/// wait: half of them would be new and half of them old. What comes after that can be stopped:
/// the hooks, and the program that signs. `action` is what the log of the branch says.
pub(super) fn advance(
    job: &mut Job<'_>,
    root: &Path,
    action: &str,
    how: &[&str],
    new: &str,
) -> Result<Ended> {
    let (asked, stop) = (job.cancel, AtomicBool::new(false));
    let mut job = Job {
        report: &mut *job.report,
        cancel: &stop,
        until: Instant::now() + WRITING,
    };
    let mut git = run::user(root);
    run::english(&mut git)
        .env("GIT_REFLOG_ACTION", action)
        // Set aside changes could come back with conflicts.
        .args(["-c", "merge.autoStash=false", "merge"])
        .args(how)
        // A branch can have this among its own merge options. Then it would not move.
        .arg("--no-squash")
        // An ignored file may well be the only copy of something.
        .args(["--no-overwrite-ignore", "--no-stat", "--no-progress", new]);
    job.watch(&mut git, Phase::Update, &Temp::new()?, &mut |phase| {
        if written(phase) {
            stop.store(asked.load(Ordering::Relaxed), Ordering::Relaxed);
        }
    })
}
/// Whether a merge that is at this point has all of its files.
pub(super) fn written(phase: &Phase) -> bool {
    match phase {
        Phase::Hook(name) => matches!(
            name.as_str(),
            "pre-merge-commit" | "prepare-commit-msg" | "commit-msg" | "post-merge"
        ),
        other => *other == Phase::Sign,
    }
}
/// What to add when everything went well but the last hook.
pub(super) fn after(end: &End) -> &'static str {
    match end {
        End::Cancelled => "\nSonraki hook durduruldu.",
        End::Late => "\nSonraki hook 10 dakikada bitmedi ve durduruldu.",
        _ => "",
    }
}

/// Learns what is new on the remote. Files and branches stay as they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    place: Place,
    remote: String,
    /// The name of the remote, or its address when a branch is set up that way.
    pub source: String,
    /// The address that Git will contact, without a login.
    pub address: String,
}
impl Fetch {
    pub fn prepare(dir: &Path) -> Result<Self> {
        let place = Place::find(dir)?;
        let settings = Remotes::read(&place.root)?;
        let (head, _) = head(&place.root)?;
        // No branch has an empty name, so a detached HEAD gets the general settings.
        let Some(remote) = settings.pull(head.branch().unwrap_or_default()) else {
            return Err(if settings.names().is_empty() {
                NO_REMOTE.into()
            } else {
                "Birden çok uzak depo var ve bu dal hiçbirini izlemiyor. Terminalde git fetch AD çalıştır."
                    .to_owned()
            });
        };
        Ok(Self {
            source: without_login(remote),
            address: shown(&settings.addresses(&place.root, remote, false)?),
            remote: remote.into(),
            place,
        })
    }
    pub fn title(&self) -> String {
        format!("{} deposundaki yeniliklere bak", self.source)
    }
    pub fn detail(&self) -> String {
        format!(
            "Kaynak · {}\nAdres · {}\nDosyaların ve dalların değişmez.",
            self.source, self.address
        )
    }
    pub fn run(self, report: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Outcome {
        let mut job = Job::new(report, cancel, READING);
        job.say(Phase::Fetch);
        if Self::prepare(&self.place.root)? != self {
            return Err(CHANGED.into());
        }
        let ended = fetch(&mut job, &self.place.root, &self.remote)?;
        let words = "Uzak deponun son durumu alındı. Dosyaların değişmedi.";
        Ok(Done::new(words, ended.output))
    }
}
/// The names of the tags at an address, as far as the login of this computer may see them. It
/// asks nobody and changes nothing. `dir` only is a place to stand in.
pub fn tags(address: &str, dir: &Path) -> Result<Vec<String>> {
    let mut git = online(dir)?;
    git.args(["ls-remote", "--tags", "--refs", "--", address]);
    let limit = Limit {
        time: Duration::from_secs(30),
        cancel: &AtomicBool::new(false),
        hooks: true,
    };
    let answer = run::gather_within(&mut git, vec![], limit)?;
    if answer.code != Some(0) {
        return Err(run::explain(&answer.err));
    }
    let all = String::from_utf8_lossy(&answer.out);
    let names = all
        .lines()
        .filter_map(|line| line.split_once("\trefs/tags/"));
    Ok(names.map(|(_, name)| name.to_owned()).collect())
}
pub(super) fn fetch(
    job: &mut Job<'_>,
    root: &Path,
    remote: &str,
) -> std::result::Result<Ended, Failure> {
    let mut git = online(root)?;
    git.args(["fetch", "--progress", "--", remote]);
    let ended = job.watch(&mut git, Phase::Fetch, &Temp::new()?, &mut |_| {})?;
    if ended.end == End::Done(Some(0)) {
        return Ok(ended);
    }
    Err(failed(
        ended,
        false,
        "Alma işlemi durduruldu. Dosyaların aynı kaldı.",
    ))
}

/// The web page that opens a pull or merge request for the current branch. None when the
/// address does not belong to GitHub, GitLab or Bitbucket. It holds no login.
pub fn pull_request_page(dir: &Path) -> Option<String> {
    let place = Place::find(dir).ok()?;
    let (Head::Branch(branch), _) = head(&place.root).ok()? else {
        return None;
    };
    let settings = Remotes::read(&place.root).ok()?;
    let target = settings.target(&place, &branch)?;
    let addresses = settings.addresses(&place.root, &target.remote, true).ok()?;
    page(addresses.first()?, &target.name)
}

fn shown(addresses: &[String]) -> String {
    let each = addresses.iter().map(|a| without_login(&clean(a)));
    each.collect::<Vec<_>>().join(", ")
}

/// Commits that `from` has and `not` does not. `not` may be empty or an option like `--remotes`.
fn range<'a>(from: &'a str, not: &'a str) -> Vec<&'a str> {
    match not {
        "" => vec![from, "--"],
        not => vec![from, "--not", not, "--"],
    }
}
pub(in crate::git) fn count(root: &Path, from: &str, not: &str) -> Result<u32> {
    let args = ["rev-list", "--count", "--max-count=99999"];
    let count = run::text(root, &[&args[..], &range(from, not)].concat())?;
    count
        .parse()
        .map_err(|_| "Commit’ler sayılamadı. Tekrar dene.".into())
}
pub(in crate::git) fn subjects(root: &Path, from: &str, not: &str) -> Result<Vec<String>> {
    let mut found = Vec::new();
    let most = format!("--max-count={COMMITS}");
    let mut git = run::local(root);
    git.args(["log", "-z", "--format=%s", "--encoding=UTF-8"])
        .args(["--no-show-signature", &most])
        .args(range(from, not));
    run::records(&mut git, &mut |subject| {
        found.push(title(&String::from_utf8_lossy(subject)));
        true
    })?;
    Ok(found)
}

/// A command that contacts the remote. Whatever would open a prompt fails at once instead:
/// nobody could answer it, and the window would wait forever.
pub(super) fn online(root: &Path) -> Result<Command> {
    let mut git = run::user(root);
    run::english(&mut git)
        .env("GIT_ASKPASS", "")
        .env_remove("SSH_ASKPASS")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GCM_INTERACTIVE", "never")
        .args(["-c", "core.askPass=", "-c", "credential.interactive=false"]);
    if let Some(ssh) = quiet_ssh(root)? {
        git.env("GIT_SSH_COMMAND", ssh);
    }
    Ok(git)
}
/// On macOS a passphrase can come from the keychain, but probably not in batch mode. There ssh
/// has neither a terminal nor a helper to ask with, which is enough. Windows has no such way
/// to take the terminal from a program.
fn quiet_ssh(root: &Path) -> Result<Option<String>> {
    if cfg!(target_os = "macos") {
        return Ok(None);
    }
    let var = |name| {
        let value = env::var(name).ok();
        value.filter(|v| !v.is_empty() && !cfg!(test))
    };
    let own = match var("GIT_SSH_COMMAND") {
        Some(command) => Some(command),
        None => run::maybe(root, &["config", "--get", "core.sshCommand"])?,
    };
    let path = || var("GIT_SSH").map(|path| format!("'{path}'"));
    Ok(batch(&own.or_else(path).unwrap_or_else(|| "ssh".into())))
}
/// Adds the option that forbids questions, when the command is OpenSSH and not something else
/// such as plink.
fn batch(command: &str) -> Option<String> {
    let text = command.trim_start();
    let program = match text.chars().next()? {
        quote @ ('\'' | '"') => text[1..].split(quote).next()?,
        _ => text.split_whitespace().next()?,
    };
    let name = program.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    matches!(&*name, "ssh" | "ssh.exe").then(|| format!("{command} -oBatchMode=yes"))
}

fn failed(ended: Ended, push: bool, stopped: &str) -> Failure {
    let known = || cause(&ended.output, push).map(Into::into);
    let missing = || {
        ended.lacks_program().then(|| "Bağlantı için gereken bir program bulunamadı, adı çıktıda yazıyor. Program kuruluysa Huddlemux’u terminalden aç, sonra tekrar dene.".into())
    };
    let message = match ended.end {
        End::Cancelled => stopped.into(),
        End::Late => format!("Uzak depo zamanında yanıt vermedi. {stopped}"),
        _ => ended
            .refused()
            .or_else(known)
            .or_else(missing)
            .unwrap_or_else(|| run::explain(&ended.output)),
    };
    Failure {
        message,
        output: ended.output,
    }
}
/// The remote branch is ahead. A pull is the way on.
pub const BEHIND: &str =
    "Uzak dalda sende olmayan commit’ler var. Önce onları al, sonra tekrar gönder.";
pub(super) const SIGN_IN: &str = "Uzak depo giriş istiyor, ama kayıtlı geçerli bir giriş yok. Terminalde bir kez git fetch çalıştırıp giriş yap, sonra tekrar dene.";
/// The usual reasons, recognised in the English messages of Git, ssh and curl.
const CAUSES: [(&[&str], &str); 9] = [
    (&["(fetch first)", "(non-fast-forward)"], BEHIND),
    (
        &["[remote rejected]"],
        "Uzak depo gönderiyi kabul etmedi. Dal korumalı olabilir. Nedeni çıktıda yazıyor.",
    ),
    (
        &["Host key verification failed"],
        "Sunucunun SSH kimliği bu bilgisayarda onaylı değil. Terminalde sunucuya bir kez ssh ile bağlan, kimliğini kontrol edip onayla.",
    ),
    (
        &["Permission denied ("],
        "Sunucu SSH anahtarını kabul etmedi. Terminalde ssh-add -l ile anahtarına bak, yoksa ssh-add ile ekle.",
    ),
    (
        &[
            "returned error: 403",
            "Write access to repository not granted",
        ],
        "Bu depo için iznin yok. Doğru hesapla giriş yaptığını kontrol et.",
    ),
    (
        &[
            "could not read Username",
            "could not read Password",
            "unable to get password from user",
            "Authentication failed",
            "Cannot prompt because",
        ],
        SIGN_IN,
    ),
    (
        &[
            "Could not resolve host",
            "Connection refused",
            "Connection timed out",
            "Operation timed out",
            "Network is unreachable",
            "No route to host",
            "Failed to connect",
            "Couldn't connect to server",
        ],
        "Sunucuya ulaşılamadı. İnternet bağlantını ve uzak deponun adresini kontrol et.",
    ),
    (
        &["SSL certificate problem", "certificate verification failed"],
        "Sunucunun güvenlik sertifikası doğrulanamadı. Ağını ve bilgisayarının saatini kontrol et.",
    ),
    (
        &[
            "Repository not found",
            "does not appear to be a git repository",
            "' not found",
        ],
        "Uzak depo bulunamadı ya da onu görme iznin yok. Adresini ve hesabını kontrol et.",
    ),
];
/// How many of them, at the start of the list, only answer a push.
const PUSHED: usize = 2;
pub(super) fn cause(output: &str, push: bool) -> Option<&'static str> {
    let causes = &CAUSES[if push { 0 } else { PUSHED }..];
    let found = causes.iter().find(|(marks, _)| {
        let mut marks = marks.iter();
        marks.any(|mark| output.contains(mark))
    });
    found.map(|(_, text)| *text)
}

/// The same reasons for somebody who sits at another computer and not at this one.
const AWAY: [(&str, &str); 4] = [
    (SIGN_IN, SIGN_IN_THERE),
    (super::connect::ASKS, SIGN_IN_THERE),
    (
        "Sunucunun SSH kimliği bu bilgisayarda onaylı değil. Terminalde sunucuya bir kez ssh ile bağlan, kimliğini kontrol edip onayla.",
        "Uzak bilgisayar, depo sunucusunun SSH kimliğini tanımıyor. O bilgisayarın terminalinde sunucuya bir kez ssh ile bağlan, kimliğini kontrol edip onayla.",
    ),
    (
        "Sunucu SSH anahtarını kabul etmedi. Terminalde ssh-add -l ile anahtarına bak, yoksa ssh-add ile ekle.",
        "Depo sunucusu, uzak bilgisayarın SSH anahtarını kabul etmedi. O bilgisayarın terminalinde ssh-add -l ile anahtarına bak, yoksa ssh-add ile ekle.",
    ),
];
const SIGN_IN_THERE: &str = "Uzak bilgisayar bu depoya giriş yapamadı. O bilgisayarın terminalinde bir kez git fetch çalıştırıp giriş yap, sonra tekrar dene.";
/// A failure of this computer in words for somebody at another one.
pub fn told_away(message: &str) -> String {
    let named = AWAY.iter().find(|(here, _)| message.contains(here));
    named.map_or_else(
        || message.into(),
        |(here, there)| message.replace(here, there),
    )
}

#[cfg(test)]
mod tests;
