//! What the assistant is shown: the branch, the chosen files, as much of their patches as fits
//! and how earlier commits were called. Looks only.
use super::super::{
    likely_secret,
    log::log,
    opinion::{open_name, safe},
    patch::{LARGE, since},
    run::Place,
    status::{Change, Kind, Status, base, settled, some, status},
    write::Part,
};
use super::{
    Path, Patience, Result,
    cut::{self, Sifted, long},
    stamp,
};
use crate::{model::clean, stream::visible};
use std::collections::{HashMap, HashSet};

/// Characters for the list of files and for all patches together.
pub(super) const SUMMARY: usize = 8_000;
pub(super) const PATCH: usize = 40_000;
/// So many earlier subjects show the language and the style of a repository.
const SUBJECTS: u32 = 10;
/// Each patch costs two Git processes. Behind so many files the names have to do.
const FILES: usize = 100;
/// The beginning of a longer change, such as that of a generated file, says nothing.
const LINES: u32 = 4_000;
/// Every file may use this much, also when that leaves nothing for the last ones.
const SHARE: usize = 1_000;
/// Less than this holds no patch that is worth the look.
const LEAST: usize = 200;

pub(super) struct Material {
    pub branch: String,
    pub subjects: Vec<String>,
    pub summary: String,
    pub patch: String,
    /// What was not sent, for the user. Empty when that is nothing.
    pub note: String,
    pub stamp: u64,
    /// It is about a whole branch, for a pull request.
    pub whole: bool,
}
/// Where the patch of a file comes from, and what helps when there is a key in one.
pub(super) struct Source<'a> {
    pub patch: &'a dyn Fn(&Change) -> Result<String>,
    pub advice: &'static str,
}

/// How much of a file goes along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    Whole(String),
    Part(String),
    /// Only the name: a hidden file or one that may hold a key.
    Held,
    /// Only the name: there are no lines, or nobody can read them.
    Blank,
    /// Only the name: too long, or there was no room left.
    Long,
}
pub(super) struct File<'a> {
    change: &'a Change,
    pub fate: Fate,
}

pub(super) fn collect(
    dir: &Path,
    paths: &[String],
    parts: &[Part],
    patience: &Patience<'_>,
) -> Result<Material> {
    if paths.is_empty() {
        return Err("Mesajın anlatacağı bir şey yok. Önce en az bir dosya seç.".into());
    }
    settled(&Place::find(dir)?)?;
    let status = status(dir)?;
    let chosen = chosen(&status, paths)?;
    // Before the look into the files: what changes meanwhile must not go unnoticed.
    let stamp = stamp(&status, paths);
    let base = base(&status.root, &status.oid)?;
    let source = Source {
        patch: &|change| {
            let patch = since(&status.root, &base, change)?;
            let part = parts.iter().find(|part| part.path == change.path);
            // What stays out of the commit does not go out either.
            part.map_or(Ok(patch.clone()), |part| part.of(&patch))
        },
        advice: "Satırı düzelt ya da dosyanın seçimini kaldır.",
    };
    let (files, lines) = read(&source, &chosen, patience)?;
    if files.iter().all(|f| f.fate == Fate::Held) {
        return Err("Seçtiğin dosyalar gizli dosya ya da anahtar sayılıyor. İçerikleri gönderilmedi, mesajı kendin yaz.".into());
    }
    let subjects = log(dir, 0, SUBJECTS)?.into_iter().map(|e| e.subject);
    Ok(Material {
        stamp,
        ..gathered(status.branch(), subjects, &files, lines)
    })
}
pub(super) fn gathered(
    branch: Option<&str>,
    subjects: impl Iterator<Item = String>,
    files: &[File<'_>],
    lines: usize,
) -> Material {
    let subjects = subjects.filter(|s| !s.is_empty() && safe(s));
    let patches = files.iter().filter_map(|f| match &f.fate {
        Fate::Whole(text) | Fate::Part(text) => Some(text.as_str()),
        _ => None,
    });
    Material {
        branch: named(branch),
        subjects: subjects.map(|s| format!("- {s}")).collect(),
        summary: summary(files),
        patch: patches.collect(),
        note: note(files, lines),
        stamp: 0,
        whole: false,
    }
}

/// The changes behind the names, if a commit could take them.
fn chosen<'a>(status: &'a Status, paths: &[String]) -> Result<Vec<&'a Change>> {
    let open = status.changes.iter().filter(|c| c.kind == Kind::Conflict);
    let open = open.map(|c| c.path.as_str()).collect::<Vec<_>>();
    if !open.is_empty() {
        return Err(format!(
            "Çözülmemiş çakışma var: {}. Önce çakışmayı çöz.",
            some(&open)
        ));
    }
    let wanted = paths.iter().map(String::as_str).collect::<HashSet<_>>();
    let known = status.changes.iter().map(|c| (c.path.as_str(), c));
    let known = known.collect::<HashMap<_, _>>();
    if let Some(name) = wanted.iter().find(|name| !known.contains_key(**name)) {
        return Err(format!(
            "{} değişiklik listesinde yok. Listeyi yenile, sonra tekrar dene.",
            clean(name)
        ));
    }
    if wanted.iter().any(|name| likely_secret(name)) {
        return Err("Bir dosyanın adında anahtar ya da parola olabilir, bu yüzden hiçbir şey gönderilmedi. Dosyanın adını değiştir ya da seçimini kaldır.".into());
    }
    let changes = status.changes.iter();
    Ok(changes.filter(|c| wanted.contains(&*c.path)).collect())
}

/// Lines that change, when somebody counted them.
fn size(c: &Change) -> Option<u32> {
    Some(c.added?.saturating_add(c.removed?))
}
/// The fate that a file has without a look into it.
fn fate(c: &Change) -> Option<Fate> {
    // The rules for the lines of a review by another provider.
    let open = |name: &str| name.is_empty() || safe(name) && open_name(name);
    if !open(&c.path) || !open(&c.from) {
        return Some(Fate::Held);
    }
    match size(c) {
        // Nobody counts the lines of a new file that is binary or very large.
        None if c.kind == Kind::Untracked => Some(Fate::Blank),
        Some(n) if n > LINES => Some(Fate::Long),
        _ => None,
    }
}
/// Decides for every file, and counts the lines that stay here. Small changes come first:
/// what they leave over is there for the large ones.
pub(super) fn read<'a>(
    source: &Source<'_>,
    chosen: &[&'a Change],
    patience: &Patience<'_>,
) -> Result<(Vec<File<'a>>, usize)> {
    let (mut files, mut order) = (Vec::new(), Vec::new());
    for (i, change) in chosen.iter().enumerate() {
        let fate = fate(change).unwrap_or_else(|| {
            order.push(i);
            Fate::Long
        });
        files.push(File { change, fate });
    }
    order.sort_by_key(|i| size(chosen[*i]).unwrap_or(u32::MAX));
    order.truncate(FILES);
    let (mut left, mut lines) = (PATCH, 0);
    for (nth, i) in order.iter().enumerate() {
        patience.check()?;
        if left < LEAST {
            break;
        }
        let file = &mut files[*i];
        let share = (left / (order.len() - nth)).max(SHARE).min(left);
        let (fate, held) = look(source, file.change, share)?;
        if let Fate::Whole(text) | Fate::Part(text) = &fate {
            left -= long(text);
            lines += held;
        }
        file.fate = fate;
    }
    Ok((files, lines))
}
/// Reads the patch of one file and takes from it what may go and fits.
fn look(source: &Source<'_>, change: &Change, room: usize) -> Result<(Fate, usize)> {
    let patch = match (source.patch)(change) {
        Err(e) if e == LARGE => return Ok((Fate::Long, 0)),
        patch => patch?,
    };
    if !patch.starts_with("diff --git ") {
        return Ok((Fate::Blank, 0));
    }
    let (patch, held) = match cut::sift(&patch) {
        Sifted::Open(patch, held) => (patch, held),
        Sifted::Closed => return Ok((Fate::Held, 0)),
        Sifted::Secret(line) => {
            return Err(format!(
                "{} dosyasının {line}. satırında anahtar ya da parola olabilir, bu yüzden hiçbir şey gönderilmedi. {}",
                clean(&change.path),
                source.advice
            ));
        }
    };
    Ok(match cut::fit(&patch, room) {
        Some(text) if text == patch => (Fate::Whole(text), held),
        Some(text) => (Fate::Part(text), held),
        None => (Fate::Long, 0),
    })
}

fn named(branch: Option<&str>) -> String {
    match branch {
        None => "(none, detached)".into(),
        Some(name) if safe(name) => name.into(),
        Some(_) => "(left out)".into(),
    }
}
/// A line for every file, in the words of Git.
fn summary(files: &[File<'_>]) -> String {
    let count = |n: Option<u32>| n.map_or("?".into(), |n| n.to_string());
    let sum = |of: fn(&Change) -> Option<u32>| {
        let all = files.iter().filter_map(|f| of(f.change));
        all.map(u64::from).sum::<u64>()
    };
    let mut out = format!(
        "{} files, +{} -{}\n",
        files.len(),
        sum(|c| c.added),
        sum(|c| c.removed)
    );
    // Room for the line about the others.
    let mut left = SUMMARY - long(&out) - 40;
    for (nth, file) in files.iter().enumerate() {
        let c = file.change;
        let sign = match c.kind {
            Kind::Added | Kind::Untracked => 'A',
            Kind::Deleted => 'D',
            Kind::Renamed => 'R',
            Kind::Type => 'T',
            Kind::Modified | Kind::Conflict => 'M',
        };
        let from = match c.from.as_str() {
            "" => String::new(),
            from => format!("{} -> ", visible(from)),
        };
        let remark = match file.fate {
            Fate::Whole(_) => "",
            Fate::Part(_) => " (patch shortened)",
            Fate::Held => " (content withheld)",
            Fate::Blank => " (binary or very large, no patch)",
            Fate::Long => " (patch not shown)",
        };
        let row = format!(
            "{sign} {from}{} +{} -{}{remark}\n",
            visible(&c.path),
            count(c.added),
            count(c.removed)
        );
        let Some(rest) = left.checked_sub(long(&row)) else {
            out.push_str(&format!("[not shown: {} more files]\n", files.len() - nth));
            break;
        };
        left = rest;
        out.push_str(&row);
    }
    out
}
/// The message can only tell what was sent, so the user should know what was not.
fn note(files: &[File<'_>], lines: usize) -> String {
    let count = |of: fn(&Fate) -> bool| files.iter().filter(|f| of(&f.fate)).count();
    let mut words = Vec::new();
    if lines > 0 {
        words.push(format!("Gizli veri olabilecek {lines} satır gönderilmedi."));
    }
    match count(|f| *f == Fate::Held) {
        0 => {}
        n => words.push(format!(
            "Gizli sayılan {n} dosyanın yalnızca adı gönderildi."
        )),
    }
    match count(|f| matches!(f, Fate::Part(_) | Fate::Long)) {
        0 => {}
        n => words.push(format!("Fark uzun olduğu için {n} dosya eksik gönderildi.")),
    }
    words.join(" ")
}
