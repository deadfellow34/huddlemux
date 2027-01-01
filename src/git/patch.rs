//! The patch of a single file.
use super::run::{self, Answer, Place};
use super::status::{Change, Kind, base, is_pdf, tip};
use super::{Command, Component, Path, Result, read};

/// Shown instead of the bytes of a binary file.
pub const BINARY: &str = "İkili dosya. İçeriği burada gösterilemiyor.";
/// Shown when index and file changed in opposite directions, so that HEAD has the same.
pub const SAME: &str = "Bu dosyanın son commit’ten farkı yok.";
const NESTED: &str = "Bu klasör ayrı bir Git deposu. Değişikliklerini görmek için o klasörü aç.";
pub(super) const LARGE: &str =
    "Bu dosyanın farkı 2 MiB sınırını aşıyor. Dosyayı düzenleyicinde aç.";
const STALE: &str = "Dosya artık yerinde değil. Değişiklik listesini yenile.";

/// What the change does to HEAD, as a patch. An answer that does not start with `diff --git `
/// is a sentence for the user. Names and content are untrusted and arrive as they are.
pub fn file_diff(dir: &Path, change: &Change) -> Result<String> {
    let root = Place::find(dir)?.root;
    let base = base(&root, &tip(&root, "HEAD")?.unwrap_or_default())?;
    since(&root, &base, change)
}
/// The same for many files in a row, which all have the same root and `base`.
pub(super) fn since(root: &Path, base: &str, change: &Change) -> Result<String> {
    inside(&change.path)?;
    if !change.from.is_empty() {
        inside(&change.from)?;
    }
    if is_pdf(&change.path) && change.kind != Kind::Deleted {
        return Ok(BINARY.into());
    }
    if change.kind != Kind::Untracked {
        let mut names = vec!["--find-renames", base, "--", &change.path];
        if !change.from.is_empty() {
            names.push(&change.from);
        }
        let patch = show(root, &names)?;
        // A file that was added by its name alone may have left the index in the meantime.
        if !patch.is_empty() || !untracked(root, &change.path)?.is_some_and(|p| p == change.path) {
            return Ok(if patch.is_empty() { SAME.into() } else { patch });
        }
    }
    new_file(root, &change.path)
}

/// What all tracked files have changed since the commit `oid`, without the lines around it.
/// None when that is too much.
pub(super) fn whole(root: &Path, oid: &str) -> Result<Option<String>> {
    let base = base(root, oid)?;
    let form = ["--patch", "--unified=0"];
    let patch = diff(root, &form, &["--find-renames", &base, "--"])?;
    Ok((!patch.cut).then(|| String::from_utf8_lossy(&patch.out).into_owned()))
}

/// `git diff` says nothing about a named file that is not tracked yet, nor about a name from
/// the list of changes when the project is a folder inside the repository.
pub(super) fn listed(
    dir: &Path,
    args: &[&str],
    file: &str,
    include_untracked: bool,
) -> Result<String> {
    let root = Place::find(dir)?.root;
    let mut places = vec![dir];
    if dir.canonicalize().ok() != root.canonicalize().ok() {
        let patch = read(&root, args)?;
        if !patch.is_empty() {
            return Ok(patch);
        }
        places.push(&root);
    }
    if include_untracked {
        for place in places {
            if let Some(path) = untracked(place, file)? {
                return new_file(&root, &path);
            }
        }
    }
    Ok(String::new())
}

/// The name of an untracked file relative to the root. A folder does not count.
fn untracked(dir: &Path, file: &str) -> Result<Option<String>> {
    let mut found = None;
    let mut git = run::local(dir);
    git.args(["ls-files", "-z", "--others", "--exclude-standard"])
        .args(["--full-name", "--", file]);
    run::records(&mut git, &mut |name| {
        let name = String::from_utf8_lossy(name);
        // A file is alone in its own list, so the first name decides.
        if name == file || name.ends_with(&format!("/{file}")) {
            found = Some(name.into_owned());
        }
        false
    })?;
    Ok(found)
}

/// Git itself reads the new file, so that line ends and filters are treated as they will be
/// when the file is added.
/// Whether every folder on the way to a file is a real one. Behind a link it could lie outside of
/// the repository.
pub(super) fn reached(root: &Path, path: &str) -> bool {
    let mut parent = root.to_path_buf();
    let parts = Path::new(path).components().collect::<Vec<_>>();
    parts[..parts.len().saturating_sub(1)].iter().all(|part| {
        parent.push(part);
        parent.symlink_metadata().is_ok_and(|m| m.is_dir())
    })
}
fn new_file(root: &Path, path: &str) -> Result<String> {
    if !reached(root, path) {
        return Err(STALE.into());
    }
    let meta = root.join(path).symlink_metadata().map_err(|_| STALE)?;
    if meta.is_dir() {
        return Ok(NESTED.into());
    }
    if meta.is_symlink() {
        let target = root.join(path).read_link().map_err(|_| STALE)?;
        return Ok(link(path, &target.to_string_lossy()));
    }
    if !meta.is_file() {
        return Err("Bu normal bir dosya değil. İçeriği gösterilemiyor.".into());
    }
    // A single dash alone would mean the standard input.
    let dash = path == "-";
    let path = if dash { "./-" } else { path };
    let patch = show(root, &["--no-index", "--", "/dev/null", path])?;
    if patch.is_empty() {
        return Err(STALE.into());
    }
    // Twice in the first line and once above the content, which an empty file does not have.
    Ok(if dash {
        patch.replacen("/./-", "/-", 3)
    } else {
        patch
    })
}

/// The patch of a new link, whose content is the path it points to. Outside the index Git would
/// follow a link to a folder and wait for a link to a pipe.
fn link(path: &str, target: &str) -> String {
    let (a, b) = (quoted(&format!("a/{path}")), quoted(&format!("b/{path}")));
    let tab = if path.contains(' ') { "\t" } else { "" };
    let rows = target.split('\n').map(|row| format!("+{row}\n"));
    let rows = rows.collect::<Vec<_>>();
    let count = match rows.len() {
        1 => String::new(),
        n => format!(",{n}"),
    };
    format!(
        "diff --git {a} {b}\nnew file mode 120000\n--- /dev/null\n+++ {b}{tab}\n@@ -0,0 +1{count} @@\n{}\\ No newline at end of file\n",
        rows.concat()
    )
}
/// A name in the header of a patch, in quotes when it needs them.
pub(super) fn quoted(name: &str) -> String {
    let special = |c: char| matches!(c, '"' | '\\') || c.is_ascii_control();
    if !name.contains(special) {
        return name.into();
    }
    let mut out = String::from("\"");
    for c in name.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if special(c) => out.push_str(&format!("\\{:03o}", u32::from(c))),
            c => out.push(c),
        }
    }
    out + "\""
}

fn show(root: &Path, what: &[&str]) -> Result<String> {
    let binary = diff(root, &["--numstat", "-z"], what)?;
    if binary
        .out
        .split(|b| *b == 0)
        .any(|r| r.starts_with(b"-\t-\t"))
    {
        return Ok(BINARY.into());
    }
    let patch = diff(root, &["--patch", "--unified=3"], what)?;
    if patch.cut {
        return Err(LARGE.into());
    }
    // Older projects keep files in Windows-1254. A few wrong letters are better than nothing.
    Ok(String::from_utf8_lossy(&patch.out).into_owned())
}
/// The same as `since` gives for a file with other lines, byte by byte.
pub(super) fn bytes(root: &Path, base: &str, path: &str) -> Result<Vec<u8>> {
    let what = ["--find-renames", base, "--", path];
    let patch = diff(root, &["--patch", "--unified=3"], &what)?;
    if patch.cut {
        return Err(LARGE.into());
    }
    Ok(patch.out)
}
/// Compares in the form that everybody here reads.
pub(super) fn show_as(root: &Path, form: &[&str]) -> Command {
    let mut git = run::local(root);
    git.arg("diff").args(form).args([
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--submodule=short",
        "--ignore-submodules=dirty",
    ]);
    git
}
fn diff(root: &Path, form: &[&str], what: &[&str]) -> Result<Answer> {
    let answer = run::gather(show_as(root, form).args(what), vec![])?;
    match answer.code {
        // Two files outside the index are compared as `diff` does it: 1 means different.
        Some(0) => Ok(answer),
        Some(1) if what[0] == "--no-index" => Ok(answer),
        _ => Err(run::explain(&answer.err)),
    }
}

/// A name from the user interface must stay inside the repository and out of `.git`.
pub(super) fn inside(name: &str) -> Result<()> {
    let mut parts = Path::new(name).components().peekable();
    let ok = parts.peek().is_some()
        && !name.contains('\0')
        && parts.all(|part| match part {
            Component::Normal(s) => !s.eq_ignore_ascii_case(".git"),
            _ => false,
        });
    if ok {
        return Ok(());
    }
    Err("Dosya yolu depo içinde değil. Değişiklik listesini yenile.".into())
}
