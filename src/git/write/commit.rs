//! Commits chosen files as they are on disk, and leaves everything else that is staged alone.
use super::super::branch::{fresh, ready};
use super::super::run::{self, End, Place};
use super::super::status::{Head, Row, base, head, settled, short, tip};
use super::index::Index;
use super::{Done, Ended, Failure, Job, Path, PathBuf, Phase, Result, Step, Temp, WRITING, listed};
use crate::model::{clean, title};
use std::{fs, sync::atomic::AtomicBool};

pub(super) mod choice;
mod last;
mod parts;
use choice::{Print, chosen, look};
use last::Last;
pub use parts::{Part, stamp};

const MESSAGE: usize = 64 * 1024;
const HOOKS: &str = "Git kancaları incelenen içeriği değiştirebilir. Otomatik commit durduruldu. Kancalarla devam etmek için incelemeyi kapatıp elle commit et.";
const CHANGED: &str = "Dosyalar ya da dal bu arada değişti. Listeyi yenile, sonra tekrar dene.";
const CANCELLED: &str = "Commit iptal edildi. Dal ve hazırlık alanı eskisi gibi.";
const FOREIGN: &str =
    "Bu sırada depoda başka bir commit oluştu, seninki oluşmadı. Listeyi yenileyip tekrar dene.";
const MIXED: &str = "Bu sırada depoda başka commit’ler de oluştu ve seninki onlarla karıştı. Terminalde git log ile son commit’lere bak.";

/// A hook may already have committed more on top of the new commit.
struct Landed {
    new: String,
    head: String,
}
/// A commit that came after the one everything started from.
struct Made<'a> {
    tree: &'a str,
    id: &'a str,
    /// Only the first one. Empty for the first commit of a repository.
    parent: &'a str,
    subject: &'a str,
}
impl<'a> Made<'a> {
    fn read(row: &'a str) -> Option<Self> {
        let (ids, subject) = row.split_once('\t').unwrap_or((row, ""));
        let mut ids = ids.split(' ');
        Some(Self {
            tree: ids.next()?,
            id: ids.next()?,
            parent: ids.next().unwrap_or_default(),
            subject,
        })
    }
}

/// Refuses when Git does not know whose name to write into a commit.
pub(super) fn named(place: &Place) -> Result<()> {
    let who = ["var", "GIT_COMMITTER_IDENT"];
    if run::gather(run::local(&place.root).args(who), vec![])?.code == Some(0) {
        return Ok(());
    }
    Err("Git senin adını ve e-postanı bilmiyor. Terminalde git config --global user.name \"Adın\" ve git config --global user.email \"adresin\" çalıştır.".into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    place: Place,
    head: Head,
    oid: String,
    message: String,
    files: Vec<Row>,
    prints: Vec<Print>,
    branch: Option<String>,
    /// The commit that this one takes the place of.
    last: Option<Last>,
    /// Files of which only some blocks go in, each with the patch for them.
    parts: Vec<(Part, Vec<u8>)>,
}
impl Commit {
    /// `paths` are names from `status`. With `branch` a new branch is opened for the commit.
    pub fn prepare(
        dir: &Path,
        message: &str,
        paths: &[String],
        branch: Option<&str>,
    ) -> Result<Self> {
        let message = wording(message)?;
        if paths.is_empty() {
            return Err("Commit için en az bir dosya seç.".into());
        }
        let place = Place::find(dir)?;
        settled(&place)?;
        let list = chosen(&place, paths)?;
        if let Some(name) = branch {
            if list.head.branch() == Some(name) {
                return Err(format!(
                    "Zaten {} dalındasın. Başka bir ad yaz.",
                    clean(name)
                ));
            }
            fresh(&place, name)?;
        }
        named(&place)?;
        Ok(Self {
            prints: look(&place.root, &list.rows)?,
            place,
            head: list.head,
            oid: list.oid,
            message,
            files: list.rows,
            branch: branch.map(Into::into),
            last: None,
            parts: vec![],
        })
    }
    /// Refuses when another branch is open than the one that somebody has seen. An empty name
    /// means that none was. Without one nothing is compared: an older window does not tell it.
    pub fn on(self, seen: Option<&str>) -> Result<Self> {
        let now = self.head.branch().unwrap_or_default();
        // A window of another computer may have the name without its odd characters.
        let Some(seen) = seen.filter(|seen| *seen != now && *seen != clean(now)) else {
            return Ok(self);
        };
        let open = match &self.head {
            Head::Branch(name) | Head::Unborn(name) => clean(name),
            Head::Detached(id) => format!("ayrık HEAD {id}"),
        };
        Err(match seen {
            "" => format!(
                "Hiçbir dalda değilken commit edecektin, şimdi {open} açık. Listeye bakıp tekrar dene."
            ),
            seen => format!(
                "{} dalına commit edecektin, şimdi {open} açık. Listeye bakıp tekrar dene.",
                clean(seen)
            ),
        })
    }
    /// The commit that the new one comes after. Empty for the first one.
    fn parent(&self) -> &str {
        self.last.as_ref().map_or(&self.oid, |last| &last.parent)
    }
    pub fn title(&self) -> String {
        if self.last.is_some() {
            return "Son commit’i düzelt".into();
        }
        format!("{} dosyayı commit et", self.files.len())
    }
    pub fn detail(&self) -> String {
        let from = match &self.head {
            Head::Branch(name) | Head::Unborn(name) => clean(name),
            Head::Detached(id) => format!("ayrık HEAD {id}"),
        };
        let mut text = match (&self.branch, &self.head) {
            (Some(new), _) => format!("Yeni dal · {new}\nAyrıldığı yer · {from}"),
            (None, Head::Detached(id)) => format!(
                "Dal · yok, ayrık HEAD {id}\nBu commit hiçbir dalda görünmez. Kaybolmaması için yeni bir dal aç."
            ),
            _ => format!("Dal · {from}"),
        };
        text.push_str(&format!("\nMesaj · {}", title(self.subject())));
        let rows = self.files.iter().map(|row| {
            let c = &row.change;
            match c.from.as_str() {
                "" => format!("{} · {}", clean(&c.path), c.kind.label()),
                old => format!(
                    "{} · {}, önce {}",
                    clean(&c.path),
                    c.kind.label(),
                    clean(old)
                ),
            }
        });
        let rows = rows.collect::<Vec<_>>();
        listed(&mut text, "Dosya", &rows, rows.len(), 50);
        text
    }
    fn subject(&self) -> &str {
        self.message.lines().next().unwrap_or_default()
    }

    /// Use the same temporary index and partial patches that a commit would use.
    pub fn review(&self) -> Result<(String, bool)> {
        self.check_review_hooks()?;
        let temp = Temp::new()?;
        let cancel = AtomicBool::new(false);
        let mut report = |_| ();
        let job = Job::new(&mut report, &cancel, WRITING);
        let base = base(&self.place.root, &self.oid)?;
        let index = Index::build(&self.place, base, &self.files, &self.parted(), &temp, &job)?;
        self.review_index(&index)
    }

    fn review_index(&self, index: &Index<'_>) -> Result<(String, bool)> {
        let mut cmd = run::local(&self.place.root);
        cmd.env("GIT_INDEX_FILE", index.path()).args([
            "diff",
            "--cached",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--full-index",
            "--no-renames",
            "--unified=3",
            &base(&self.place.root, self.parent())?,
            "--",
        ]);
        let answer = run::gather(&mut cmd, vec![])?;
        if answer.code != Some(0) {
            return Err(run::explain(&answer.err));
        }
        let limit = 64 * 1024;
        let bytes = &answer.out[..answer.out.len().min(limit)];
        let text = String::from_utf8_lossy(bytes);
        let partial = answer.cut
            || answer.out.len() > limit
            || std::str::from_utf8(bytes).is_err()
            || text.lines().any(|l| l.starts_with("Binary files "));
        Ok((text.into_owned(), partial))
    }

    /// Blocks until the hooks are done. Without a commit, index and branch are as before.
    /// Meanwhile nobody else can stage or commit, just as with `git commit --only`.
    pub fn run(
        self,
        report: &mut dyn FnMut(Step),
        cancel: &AtomicBool,
    ) -> std::result::Result<Done, Failure> {
        self.run_reviewed(None, report, cancel)
    }

    /// Git resolves core.hooksPath (including relative paths and linked
    /// worktrees). Refuse ambiguous metadata as well as executable hooks.
    fn check_review_hooks(&self) -> Result<()> {
        let root = &self.place.root;
        let sample = run::text(root, &["rev-parse", "--git-path", "hooks/pre-commit"])?;
        let dir = root.join(sample);
        let dir = dir.parent().ok_or(HOOKS)?;
        let names = [
            "pre-commit",
            "prepare-commit-msg",
            "commit-msg",
            "post-index-change",
            "reference-transaction",
            "post-commit",
            "post-rewrite",
        ];
        // Git also supports hooks registered as configuration events.
        let events = run::maybe(root, &["config", "--get-regexp", r"^hook\..*\.event$"])?;
        if events.is_some_and(|s| {
            s.lines().any(|line| {
                line.split_whitespace()
                    .last()
                    .is_some_and(|event| names.contains(&event))
            })
        }) {
            return Err(HOOKS.into());
        }
        for name in names {
            let path = dir.join(name);
            let meta = match fs::metadata(&path) {
                Ok(meta) => meta,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    #[cfg(windows)]
                    if path.with_extension("exe").try_exists().map_err(|_| HOOKS)? {
                        return Err(HOOKS.into());
                    }
                    continue;
                }
                Err(_) => return Err(HOOKS.into()),
            };
            #[cfg(unix)]
            if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 == 0 {
                continue;
            }
            if meta.is_file() {
                return Err(HOOKS.into());
            }
        }
        Ok(())
    }

    pub fn run_reviewed(
        self,
        reviewed: Option<&str>,
        report: &mut dyn FnMut(Step),
        cancel: &AtomicBool,
    ) -> std::result::Result<Done, Failure> {
        let mut job = Job::new(report, cancel, WRITING);
        job.say(Phase::Prepare);
        if reviewed.is_some() {
            self.check_review_hooks()?;
        }
        let temp = Temp::new()?;
        let mut index = self.collect(&temp, &job)?;
        if let Some(expected) = reviewed {
            let (actual, partial) = self.review_index(&index)?;
            if partial || actual.is_empty() || actual != expected {
                return Err(CHANGED.to_owned().into());
            }
            self.check_review_hooks()?;
            return self.write_index(&mut index, &temp, &mut job, true);
        }
        self.write(&mut index, &temp, &mut job)
    }
    fn write(
        &self,
        index: &mut Index<'_>,
        temp: &Temp,
        job: &mut Job<'_>,
    ) -> std::result::Result<Done, Failure> {
        self.write_index(index, temp, job, false)
    }
    fn write_index(
        &self,
        index: &mut Index<'_>,
        temp: &Temp,
        job: &mut Job<'_>,
        reviewed: bool,
    ) -> std::result::Result<Done, Failure> {
        let text = temp.file("message");
        fs::write(&text, &self.message)
            .map_err(|e| format!("Mesaj yazılamadı. Diskte yer olduğunu kontrol et. {e}"))?;
        self.branch_off()?;
        let mut git = run::user(&self.place.root);
        if reviewed {
            // Pin the checked absence of hooks against late filesystem changes.
            let mut hooks = std::ffi::OsString::from("core.hooksPath=");
            hooks.push(temp.file("empty-hooks"));
            git.arg("-c").arg(hooks);
        }
        git.env("GIT_INDEX_FILE", index.path())
            // Git's own cleanup would take this index for the real one and delete what is
            // staged only there. The next fetch or pull does it instead.
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
            .args(["-c", "i18n.commitEncoding=UTF-8", "commit", "--quiet"])
            // As typed: otherwise a line that starts with # could be dropped as a comment.
            .args(["--cleanup=whitespace", "--file"])
            .arg(&text);
        if self.last.is_some() {
            git.arg("--amend");
        }
        let mut seen = None;
        let ended = job.watch(&mut git, Phase::Commit, temp, &mut |phase| {
            if matches!(phase, Phase::Hook(name) if name == "post-commit") {
                seen.get_or_insert_with(|| self.follow(index));
            }
        });
        // That hook only runs once there is a commit.
        let success = seen.is_some() || matches!(&ended, Ok(e) if e.end == End::Done(Some(0)));
        let landed = self.landed(index, seen.flatten(), success);
        let output = ended.as_ref().map(|e| e.output.clone());
        let output = output.unwrap_or_default();
        let message = match (landed, ended) {
            (Ok(Some(landed)), ended) => {
                let message = self.success(index, &landed, ended.map(|e| e.end));
                return Ok(Done::new(message, output));
            }
            (Ok(None), Ok(ended)) => reason(&ended),
            (Ok(None), Err(e)) | (Err(e), _) => e,
        };
        Err(Failure {
            message: message + &self.undo(),
            output,
        })
    }
    /// Looks at everything once more and collects the files. Nothing in the repository moves.
    fn collect(&self, temp: &Temp, job: &Job<'_>) -> Result<Index<'_>> {
        let root = &self.place.root;
        let paths = self.files.iter().map(|r| r.change.path.clone());
        let paths = paths.collect::<Vec<_>>();
        let again = match &self.last {
            Some(last) => Self::amend(root, &last.oid, &self.message, &paths),
            None => Self::prepare(root, &self.message, &paths, self.branch.as_deref()),
        };
        if again?.with(&self.picked())? != *self {
            return Err(CHANGED.into());
        }
        let base = base(root, &self.oid)?;
        let index = Index::build(&self.place, base, &self.files, &self.parted(), temp, job);
        if job.cancelled() {
            return Err(CANCELLED.into());
        }
        let mut index = index?;
        if self.last.is_none() && index.is_empty()? {
            return Err("Seçtiğin dosyaların son commit’ten farkı yok. Listeyi yenile.".into());
        }
        for _ in 0..3 {
            index.lock()?;
            // Large files take time. What was collected must be what was confirmed.
            if look(root, &self.files)? != self.prints || !self.unmoved(self.head.branch())? {
                return Err(CHANGED.into());
            }
            if index.locked() {
                break;
            }
        }
        Ok(index)
    }

    /// HEAD is still at the same commit, and on the given branch.
    fn unmoved(&self, branch: Option<&str>) -> Result<bool> {
        let (now, oid) = head(&self.place.root)?;
        Ok(now.branch() == branch && oid == self.oid)
    }

    /// Both branches start at the same commit, so files and index stay as they are. That is
    /// why no `git switch` is needed, which would touch the index and could not be undone.
    fn branch_off(&self) -> Result<()> {
        let Some(new) = &self.branch else {
            return Ok(());
        };
        let full = format!("refs/heads/{new}");
        if !self.oid.is_empty() {
            let none = "0".repeat(self.oid.len());
            let message = "branch: Created from HEAD";
            self.git(&["update-ref", "-m", message, &full, &self.oid, &none])?;
        }
        let moved = self.git(&["symbolic-ref", "-m", &self.passage().0, "HEAD", &full]);
        if moved.is_err() && !self.oid.is_empty() {
            self.git(&["update-ref", "-d", &full, &self.oid])?;
        }
        moved
    }
    /// What the history of HEAD says about going to the new branch and coming back.
    fn passage(&self) -> (String, String) {
        let new = self.branch.as_deref().unwrap_or_default();
        let old = self.head.branch().unwrap_or(&self.oid);
        let text = |a: &str, b: &str| format!("checkout: moving from {a} to {b}");
        (text(old, new), text(new, old))
    }
    /// Undoes `branch_off`, also in the history of HEAD, where `git switch -` would find it.
    fn go_back(&self) -> Result<()> {
        let Some(new) = &self.branch else {
            return Ok(());
        };
        if !self.unmoved(Some(new))? {
            return Err("HEAD bu arada başka bir işlemle değişti.".into());
        }
        let (forth, back) = self.passage();
        match self.head.branch() {
            Some(old) => {
                let old = format!("refs/heads/{old}");
                self.git(&["symbolic-ref", "-m", &back, "HEAD", &old])?;
            }
            None => self.git(&["update-ref", "--no-deref", "-m", &back, "HEAD", &self.oid])?,
        }
        if self.oid.is_empty() {
            return Ok(());
        }
        self.git(&["update-ref", "-d", &format!("refs/heads/{new}"), &self.oid])?;
        for expected in [back, forth] {
            let last = ["reflog", "show", "--max-count=1", "--format=%gs", "HEAD"];
            if run::text(&self.place.root, &last)? == expected {
                self.git(&["reflog", "delete", "HEAD@{0}"])?;
            }
        }
        Ok(())
    }
    fn git(&self, args: &[&str]) -> Result<()> {
        run::feed(run::local(&self.place.root).args(args), vec![])
    }

    /// Called when the hook after the commit starts. It can take minutes, and like Git itself
    /// this lets the index follow before it. Returns the commit, unless the hook was faster and
    /// has already added another one.
    fn follow(&self, index: &mut Index<'_>) -> Option<String> {
        let log = ["log", "--max-count=1", "--no-show-signature"];
        let log = [&log[..], &["--format=%H %P", "HEAD", "--"]].concat();
        let log = run::text(&self.place.root, &log).ok()?;
        let (new, old) = log.split_once(' ')?;
        // On top of somebody else's commit it will be taken back.
        if old.split(' ').next() != Some(self.parent()) {
            return None;
        }
        // Tried again at the end when it does not work.
        let _ = index.settle(new);
        Some(new.into())
    }

    /// The new commit, if there is one. HEAD decides and not the exit code: a request to stop
    /// can come after the commit, while a last hook is still running.
    fn landed(
        &self,
        index: &Index<'_>,
        seen: Option<String>,
        success: bool,
    ) -> Result<Option<Landed>> {
        let root = &self.place.root;
        let head = tip(root, "HEAD")?.unwrap_or_default();
        if head == self.oid {
            return Ok(None);
        }
        let range = match self.oid.as_str() {
            "" => head.clone(),
            old => format!("{old}..{head}"),
        };
        let log = ["log", "--first-parent", "--max-count=20"];
        let rows = ["--format=%T %H %P%x09%s", "--encoding=UTF-8"];
        let rest = ["--no-show-signature", &range];
        let log = run::text(root, &[&log[..], &rows, &rest].concat())?;
        let chain = log.lines().filter_map(Made::read).collect::<Vec<_>>();
        let trees = index.trees();
        let same = |made: &Made<'_>| {
            seen.as_deref() == Some(made.id) || trees.iter().any(|tree| tree == made.tree)
        };
        let new = self.ours(&chain, &same, success)?.id.into();
        Ok(Some(Landed { new, head }))
    }
    /// Finds the new commit among those since the beginning, newest first. `same` tells whether
    /// one holds our files.
    fn ours<'a>(
        &self,
        chain: &'a [Made<'a>],
        same: &dyn Fn(&Made<'_>) -> bool,
        success: bool,
    ) -> Result<&'a Made<'a>> {
        let newest = chain.first().ok_or(FOREIGN)?;
        let says = |made: &Made<'_>| made.subject.contains(self.subject());
        match chain.iter().find(|made| made.parent == self.parent()) {
            Some(made) if same(made) => Ok(made),
            _ if !success => Err(FOREIGN.into()),
            // Hooks changed the files before and after the commit. Then the message has to do.
            Some(made) if says(made) && !says(newest) => Ok(made),
            _ if !chain.iter().any(same) => Ok(newest),
            // Somebody else committed in the moment before. Our files are older than theirs, so
            // this commit would silently undo what they did.
            Some(theirs) if same(newest) && says(newest) && !says(theirs) => {
                let (id, parent) = (newest.id, newest.parent);
                let message = format!("reset: moving to {parent}");
                let back = self.git(&["update-ref", "-m", &message, "HEAD", parent, id]);
                Err(back.map_or(MIXED, |()| FOREIGN).into())
            }
            _ => Err(MIXED.into()),
        }
    }
    fn success(&self, index: &mut Index<'_>, landed: &Landed, end: Result<End>) -> String {
        let mut message = match &self.branch {
            Some(name) => format!("{name} dalı açıldı, commit oluşturuldu"),
            None if self.last.is_some() => "Son commit düzeltildi".into(),
            None => "Commit oluşturuldu".into(),
        };
        message.push_str(&format!(" · {}", short(&landed.new)));
        match end {
            Ok(End::Cancelled) => message.push_str("\nİptal ettiğinde commit zaten oluşmuştu."),
            Ok(End::Late) => message.push_str("\nSonraki hook 10 dakikada bitmedi ve durduruldu."),
            _ => {}
        }
        if let Err(e) = index.settle(&landed.head) {
            message.push_str(&format!(
                "\nHazırlık alanı güncellenemedi. {e} Bu dosyalar hâlâ listedeyse terminalde git add ile ekle."
            ));
        }
        index.refresh();
        message
    }
    /// Goes back to the old branch. Says so when that did not work.
    fn undo(&self) -> String {
        match (self.go_back(), &self.branch) {
            (Err(e), Some(new)) => {
                format!("\n{new} dalı geri alınamadı. {e} Hangi dalda olduğunu kontrol et.")
            }
            _ => String::new(),
        }
    }
}

fn reason(ended: &Ended) -> String {
    match ended.end {
        End::Cancelled => CANCELLED.into(),
        End::Late => "Commit 10 dakikada bitmedi ve durduruldu. Takılan bir hook olabilir. Dal ve hazırlık alanı eskisi gibi.".into(),
        _ if ended.failed == Some(Phase::Sign) && ended.lacks_program() => "Commit imzalanamadı, çünkü imza programı bulunamadı. Program kuruluysa Huddlemux’u terminalden aç, sonra tekrar dene.".into(),
        _ if ended.failed == Some(Phase::Sign) => "Commit imzalanamadı. Anahtarın parola istiyorsa terminalde bir kez imzalı commit oluştur, sonra tekrar dene.".into(),
        _ if ended.output.contains("would make\nit empty") => last::EMPTY.into(),
        _ => ended.refused().unwrap_or_else(|| run::explain(&ended.output)),
    }
}

/// The message as it will be stored. Git takes care of blank lines and trailing spaces.
fn wording(message: &str) -> Result<String> {
    let text = message.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim();
    if text.is_empty() {
        return Err("Commit mesajı boş. Ne değiştiğini kısaca yaz.".into());
    }
    if text.len() > MESSAGE {
        return Err("Commit mesajı 64 KiB sınırını aşıyor. Kısaltıp tekrar dene.".into());
    }
    if text.contains('\0') {
        return Err("Commit mesajında görünmeyen bir karakter var. Mesajı yeniden yaz.".into());
    }
    Ok(format!("{text}\n"))
}

#[cfg(test)]
mod tests;
