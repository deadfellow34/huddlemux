//! A merge, a rebase or the like that stopped in the middle. It goes on once every conflict is
//! solved, or it is given up.
use super::super::run::{self, End, Place};
use super::super::status::{Kind, Operation, Take, operation, scan, some};
use super::sync::Outcome;
use super::{Ended, Job, Path, Phase, Result, Step, Temp, WRITING};
use std::{fs, sync::atomic::AtomicBool};

const OVER: &str = "Yarım kalan işlem bu arada bitti ya da değişti. Listeyi yenile.";

/// The files that nobody has solved yet, and every other one that differs from HEAD in the index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Files {
    pub torn: Vec<String>,
    pub staged: Vec<String>,
    /// Changed, and nobody has staged it.
    pub loose: Vec<String>,
}
pub(super) fn files(place: &Place) -> Result<Files> {
    let mut found = Files::default();
    scan(place, false, &mut |row| {
        let name = row.change.path.clone();
        if row.change.kind == Kind::Conflict {
            found.torn.push(name)
        } else if row.change.staged {
            found.staged.push(name)
        } else {
            found.loose.push(name)
        }
        Take::Skip
    })?
    .ok_or(run::LATE)?;
    Ok(found)
}
pub(super) fn names(list: &[String]) -> String {
    some(&list.iter().map(String::as_str).collect::<Vec<_>>())
}

/// How it is said that something is done.
fn finished(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => "Birleştirme tamamlandı.",
        Operation::Rebase => "Rebase tamamlandı.",
        Operation::CherryPick => "Cherry-pick tamamlandı.",
        Operation::Revert => "Geri alma tamamlandı.",
        Operation::Am => "Yama uygulandı.",
        Operation::Bisect => "Hata araması bitti.",
    }
}
/// The command of Git that knows how to go on.
fn verb(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => "merge",
        Operation::Rebase => "rebase",
        Operation::CherryPick => "cherry-pick",
        Operation::Revert => "revert",
        Operation::Am => "am",
        Operation::Bisect => "bisect",
    }
}

/// A step of a rebase for which Git opens an editor. The window has none for it, and the old
/// message would stay without a word.
fn asks(place: &Place) -> bool {
    let read = |name: &str| {
        let text = fs::read_to_string(place.git.join("rebase-merge").join(name));
        text.unwrap_or_default()
    };
    let wants = |line: &str| {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("reword" | "r" | "squash" | "s") => true,
            Some("fixup" | "f") => words.next() == Some("-c"),
            _ => false,
        }
    };
    let (done, left) = (read("done"), read("git-rebase-todo"));
    // The last one of the first list is what stopped.
    let now = done.lines().rfind(|l| !l.trim().is_empty());
    now.into_iter().chain(left.lines()).any(wants)
}

/// Goes on with an operation in which everything is solved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finish {
    place: Place,
    pub operation: Operation,
    /// The commit that is next has nothing left that HEAD does not have.
    empty: bool,
}
impl Finish {
    pub fn prepare(dir: &Path) -> Result<Self> {
        let place = Place::find(dir)?;
        let operation = operation(&place)?.ok_or(OVER)?;
        if operation == Operation::Bisect {
            return Err("Hata aramasını Huddlemux sürdüremez. Terminalde git bisect good ya da git bisect bad çalıştır.".into());
        }
        let files = files(&place)?;
        if !files.torn.is_empty() {
            return Err(format!("Önce çakışmaları çöz: {}.", names(&files.torn)));
        }
        if operation == Operation::Rebase && asks(&place) {
            return Err("Bu rebase kalan adımlarda commit mesajı yazmanı istiyor. Terminalde git rebase --continue ile sürdür.".into());
        }
        // `git am` leaves nothing staged also when the patch did not fit at all. Going on would
        // drop it, and say that it is applied.
        if operation == Operation::Am && files.staged.is_empty() {
            return Err(match files.loose.is_empty() {
                true => "Yama bu dosyalara uygulanamadı. İptal et ya da yalnızca bu yamayı atlamak için terminalde git am --skip çalıştır.".into(),
                false => format!("Önce yamanın değişikliklerini commit’e hazırla: {}.", names(&files.loose)),
            });
        }
        Ok(Self {
            // A merge is a commit of its own also without any change.
            empty: files.staged.is_empty()
                && !matches!(operation, Operation::Merge | Operation::Rebase),
            place,
            operation,
        })
    }
    /// Blocks until the hooks are done.
    pub fn run(self, report: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Outcome {
        let mut job = Job::new(report, cancel, WRITING);
        job.say(Phase::Commit);
        let root = &self.place.root;
        if Self::prepare(root)? != self {
            return Err(OVER.into());
        }
        let temp = Temp::new()?;
        let mut git = run::user(root);
        match self.operation {
            // The remarks about the conflicts are no part of the message.
            Operation::Merge => git.args(["commit", "--no-edit", "--cleanup=strip", "--quiet"]),
            other => git.args([
                verb(other),
                if self.empty { "--skip" } else { "--continue" },
            ]),
        };
        let ended = job.watch(&mut git, Phase::Commit, &temp, &mut |_| {})?;
        let output = ended.output.clone();
        let halted = |message: String| super::Done {
            message,
            output: output.clone(),
            halted: true,
        };
        let mut words = match self.empty {
            true => "Bu commit’ten geriye değişiklik kalmadığı için atlandı. ".to_owned(),
            false => String::new(),
        };
        if operation(&self.place)? != Some(self.operation) {
            words.push_str(finished(self.operation));
            return Ok(super::Done::new(words, output));
        }
        let torn = files(&self.place)?.torn;
        if !torn.is_empty() {
            words.push_str(&format!(
                "Sıradaki commit’te de çakışma var: {}.",
                names(&torn)
            ));
            return Ok(halted(words));
        }
        if ended.end == End::Done(Some(0)) {
            words.push_str("İşlem bir sonraki adımda bekliyor.");
            return Ok(halted(words));
        }
        Err(super::Failure {
            message: reason(&ended),
            output,
        })
    }
}
pub(super) fn reason(ended: &Ended) -> String {
    match ended.end {
        End::Cancelled => {
            "Durduruldu. İşlem yarım duruyor, sürdürebilir ya da iptal edebilirsin.".into()
        }
        End::Late => {
            "10 dakikada bitmedi ve durduruldu. Takılan bir hook olabilir. İşlem yarım duruyor."
                .into()
        }
        _ if ended.failed == Some(Phase::Sign) => {
            "Commit imzalanamadı. Terminalde bir kez imzalı commit oluşturmayı dene, sonra sürdür."
                .into()
        }
        _ => ended
            .refused()
            .unwrap_or_else(|| run::explain(&ended.output)),
    }
}

/// Gives an operation up: the files go back to where they were before it began.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiveUp {
    place: Place,
    pub operation: Operation,
    files: Files,
}
impl GiveUp {
    pub fn prepare(dir: &Path) -> Result<Self> {
        let place = Place::find(dir)?;
        let operation = operation(&place)?.ok_or(OVER)?;
        Ok(Self {
            files: files(&place)?,
            place,
            operation,
        })
    }
    /// The files whose present content goes away.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        // Only a rebase also takes what is not staged. The others keep it, or stop before it.
        let loose = &self.files.loose[..];
        let loose = match self.operation {
            Operation::Rebase => loose,
            _ => &[],
        };
        let all = self.files.torn.iter().chain(&self.files.staged);
        let all = all.chain(loose);
        all.map(String::as_str)
    }
    pub fn run(self, report: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Outcome {
        let mut job = Job::new(report, cancel, WRITING);
        // Half of the files would be old otherwise, so nobody can stop this.
        job.say(Phase::Update);
        let root = &self.place.root;
        if Self::prepare(root)? != self {
            return Err(OVER.into());
        }
        let temp = Temp::new()?;
        let mut git = run::user(root);
        git.args(match self.operation {
            Operation::Bisect => ["bisect", "reset"],
            other => [verb(other), "--abort"],
        });
        let ended = job.watch(&mut git, Phase::Update, &temp, &mut |_| {})?;
        if operation(&self.place)? != Some(self.operation) {
            let words = match self.operation {
                Operation::Bisect => "Hata araması bitti. Aramadan önceki yerdesin.",
                _ => "İptal edildi. Dosyalar işlemden önceki halinde.",
            };
            return Ok(super::Done::new(words, ended.output));
        }
        let touched = ended.output.contains("not uptodate");
        let message = if touched {
            "Git, sonradan değiştirdiğin bir dosyayı silmemek için durdu. Dosyanın adı çıktıda. Düzenlemeni commit’e hazırla ya da geri al, sonra tekrar dene.".into()
        } else {
            reason(&ended)
        };
        Err(super::Failure {
            message,
            output: ended.output,
        })
    }
}

#[cfg(test)]
mod tests;
