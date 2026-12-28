//! Invert one archived text change after a restart. Recompute and compare the
//! reviewed change before using the same checked writer as live turn undo.
use super::super::{age::Moment, replace};
use super::*;

const CONFLICT: &str = "Dosya değişti veya çakışma var. Hiçbir değişiklik yapılmadı.";
/// A zero-context diff separates even nearby changes. Use Git's line ranges
/// to splice the original strings, preserving missing final newlines and CRLF.
pub(super) fn blocks(
    tmp: &Path,
    current: &str,
    proposed: &str,
) -> Result<Vec<(usize, usize, String)>> {
    system::atomic(&tmp.join("now"), current.as_bytes()).map_err(error)?;
    system::atomic(&tmp.join("next"), proposed.as_bytes()).map_err(error)?;
    let mut git = crate::git::command(tmp);
    git.args([
        "diff",
        "--no-index",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--text",
        "--unified=0",
        "--",
        "now",
        "next",
    ]);
    let reply = run::start(git, vec![], MAX_POINT, None)
        .and_then(|r| r.finish(Instant::now() + compare::TIME))
        .map_err(|_| CONFLICT)?;
    if reply.code != Some(1) {
        return Err(CONFLICT.into());
    }
    let offsets = |s: &str| {
        let mut pos = vec![0];
        for line in s.split_inclusive('\n') {
            pos.push(pos.last().unwrap() + line.len());
        }
        pos
    };
    let a = offsets(current);
    let b = offsets(proposed);
    let range = |word: &str, pos: &[usize]| -> Result<(usize, usize)> {
        let (n, len) = word
            .get(1..)
            .ok_or(BAD)?
            .split_once(',')
            .unwrap_or((&word[1..], "1"));
        let len = len.parse::<usize>().map_err(|_| BAD)?;
        let at = n
            .parse::<usize>()
            .map_err(|_| BAD)?
            .checked_sub(usize::from(len > 0))
            .ok_or(BAD)?;
        Ok((*pos.get(at).ok_or(BAD)?, *pos.get(at + len).ok_or(BAD)?))
    };
    let diff = std::str::from_utf8(&reply.out).map_err(|_| BAD)?;
    let mut rows = Vec::new();
    for header in diff.lines().filter_map(|s| s.strip_prefix("@@ ")) {
        let mut fields = header.split_whitespace();
        let (start, end) = range(fields.next().ok_or(BAD)?, &a)?;
        let (from, to) = range(fields.next().ok_or(BAD)?, &b)?;
        rows.push((start, end, proposed[from..to].to_owned()));
    }
    if rows.is_empty() {
        return Err(CONFLICT.into());
    }
    Ok(rows)
}

pub(super) fn preview(
    current: &str,
    rows: &[(usize, usize, String)],
    block: Option<usize>,
) -> String {
    let mut preview = String::new();
    for (i, (start, end, text)) in rows.iter().enumerate() {
        preview.push_str(&format!("@@ #{} @@\n", block.unwrap_or(i) + 1));
        for (prefix, lines) in [('-', &current[*start..*end]), ('+', text.as_str())] {
            for line in lines.split_inclusive('\n') {
                preview.push(prefix);
                preview.push_str(line);
                if !line.ends_with('\n') {
                    preview.push_str("\n\\ No newline at end of file\n");
                }
            }
        }
    }
    preview
}

/// The file lies in the project itself, not behind a link. Its name is not compared: a disk can
/// write the same letters in another way than Git does.
fn plain(dir: &Path, name: &str) -> bool {
    let mut at = dir.to_path_buf();
    let parts = Path::new(name).components().all(|part| {
        at.push(part);
        matches!(part, std::path::Component::Normal(_))
            && fs::symlink_metadata(&at).is_ok_and(|m| !m.is_symlink())
    });
    parts && dir.canonicalize().is_ok_and(|real| real == dir)
}

impl Archive {
    fn revisions(&self, id: &str) -> Result<BTreeMap<String, (String, String)>> {
        let b = read(&self.find(id)?.path, MAX_POINT)?;
        let mut entries = BTreeMap::new();
        for line in std::str::from_utf8(&b).map_err(|_| BAD)?.lines().skip(1) {
            let mut cols = line.splitn(4, '\t');
            let oid = cols.next().filter(|s| valid_oid(s)).ok_or(BAD)?;
            let flag = cols.next().ok_or(BAD)?;
            let _size = cols.next().ok_or(BAD)?;
            let name = cols.next().filter(|s| safe(s)).ok_or(BAD)?;
            let pair = entries
                .entry(name.to_owned())
                .or_insert_with(|| (String::new(), String::new()));
            if flag == "before" {
                pair.0 = oid.to_owned()
            } else {
                pair.1 = oid.to_owned()
            }
        }
        entries.retain(|_, (a, b)| !a.is_empty() && !b.is_empty());
        Ok(entries)
    }

    pub(super) fn invert(&self, id: &str, name: &str, confirm: &str) -> Result<(String, String)> {
        self.invert_block(id, name, confirm, None)
    }

    fn invert_block(
        &self,
        id: &str,
        name: &str,
        confirm: &str,
        block: Option<usize>,
    ) -> Result<(String, String)> {
        let dir = Path::new(&self.project);
        let target = dir.join(name);
        let (before, after) = self.revisions(id)?.remove(name).ok_or(BAD)?;
        if !plain(dir, name) {
            return Err(BAD.into());
        }
        let observed = replace::Look::at(&target).ok_or(BAD)?;
        let live = read(&target, MIB)?;
        let to_text = |bytes: Vec<u8>| {
            String::from_utf8(bytes)
                .ok()
                .filter(|t| !t.contains('\0'))
                .ok_or(BAD)
        };
        let current = to_text(live)?;
        let base = to_text(read(&self.object(&after), MIB)?)?;
        let prior = to_text(read(&self.object(&before), MIB)?)?;
        let tmp = self
            .root
            .join(format!("merge-{:016x}", hash(SystemTime::now())));
        fs::create_dir(&tmp).map_err(error)?;
        let result = (|| {
            let crlf = current.contains("\r\n")
                || (!current.contains('\n')
                    && prior.contains("\r\n")
                    && !prior.replace("\r\n", "").contains('\n'));
            if crlf && current.replace("\r\n", "").contains('\n') {
                return Err(CONFLICT.into());
            }
            // Merge only the requested inverse into the live file. A conflict
            // elsewhere must not block a disjoint edit.
            let mut prior = prior;
            if let Some(i) = block {
                let changes = blocks(&tmp, &base, &prior)?;
                let (start, end, text) = changes.get(i).ok_or(BAD)?;
                prior.clone_from(&base);
                prior.replace_range(*start..*end, text);
            }
            for (file, s) in [("live", &current), ("after", &base), ("before", &prior)] {
                system::atomic(&tmp.join(file), s.replace("\r\n", "\n").as_bytes())
                    .map_err(error)?;
            }
            let mut cmd = crate::git::command(&tmp);
            cmd.args(["merge-file", "-p", "--", "live", "after", "before"]);
            let Ok(merged) = run::run(cmd, Vec::new(), MIB, Instant::now() + compare::TIME) else {
                if block.is_none() && confirm.is_empty() {
                    let choices = blocks(&tmp, &base, &prior)?;
                    if choices.len() > 1 {
                        // No confirmation key until a clean single-block preview exists.
                        return Ok((String::new(), preview(&base, &choices, None)));
                    }
                }
                return Err(CONFLICT.into());
            };
            let mut proposed = to_text(merged)?;
            if crlf {
                proposed = proposed.replace('\n', "\r\n")
            }
            if proposed == current {
                return Err(CONFLICT.into());
            }
            let rows = blocks(&tmp, &current, &proposed)?;
            let key = format!("{:016x}", hash((id, name, block, &current, &proposed)));
            if confirm.is_empty() {
                return Ok((key, preview(&current, &rows, block)));
            }
            if key != confirm
                || target.canonicalize().map_err(error)? != target
                || read(&target, MIB)? != current.as_bytes()
            {
                return Err(CONFLICT.into());
            }
            let content = tmp.join("result");
            system::atomic(&content, proposed.as_bytes()).map_err(error)?;
            #[cfg(unix)]
            let mode = {
                use std::os::unix::fs::PermissionsExt;
                Some(target.metadata().map_err(error)?.permissions().mode() & 0o777)
            };
            #[cfg(not(unix))]
            let mode = None;
            let step = replace::Step {
                path: name.to_owned(),
                now: Some(observed),
                back: Some(replace::Back {
                    at: 0,
                    len: proposed.len() as u64,
                    link: false,
                    mixed: false,
                    crlf: false,
                    mode,
                }),
            };
            let left = replace::all(
                dir,
                &[step],
                &content,
                Moment::now(&tmp.join("mark")),
                &HashSet::new(),
            )?;
            Ok((
                String::new(),
                left.map_or_else(|| name.to_owned(), |p| p.display().to_string()),
            ))
        })();
        let _ = fs::remove_dir_all(tmp);
        result
    }
}

pub fn modified(dir: &Path, id: &str) -> Result<Vec<String>> {
    Ok(open(dir)?.revisions(id)?.into_keys().collect())
}
pub fn undo(dir: &Path, id: &str, name: &str, confirm: &str) -> Result<(String, String)> {
    open(dir)?.invert(id, name, confirm)
}

pub fn undo_block(
    dir: &Path,
    id: &str,
    name: &str,
    confirm: &str,
    block: usize,
) -> Result<(String, String)> {
    open(dir)?.invert_block(id, name, confirm, Some(block))
}

#[test]
fn separated_edits_keep_line_boundaries() {
    let dir = std::env::temp_dir().join(format!("archive-blocks-{:016x}", hash(SystemTime::now())));
    fs::create_dir(&dir).unwrap();
    let mut current = "new\nline\nnewer\nlater".to_owned();
    let changes = blocks(&dir, &current, "old\nline\nolder\nlater").unwrap();
    assert_eq!(changes.len(), 2);
    let (from, to, text) = &changes[1];
    current.replace_range(*from..*to, text);
    assert_eq!(current, "new\nline\nolder\nlater");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn selected_inverse_ignores_other_conflicts_and_empty_files_restore_crlf() {
    let root = std::env::temp_dir().join(format!("inverse-block-{:016x}", hash(SystemTime::now())));
    let dir = root.join("repo");
    fs::create_dir_all(&dir).unwrap();
    assert!(
        crate::git::command(&dir)
            .args(["init", "--quiet", "--template="])
            .status()
            .unwrap()
            .success()
    );
    let a = Archive::open(&root, &dir).unwrap();
    let store = Store::open(&root.join("turns")).unwrap();
    let file = dir.join("file");
    let empty = dir.join("empty");
    fs::write(&file, "old\n2\n3\n4\n5\nold\n").unwrap();
    fs::write(&empty, "one\r\ntwo\r\n").unwrap();
    let before = store.take(&dir).unwrap().unwrap();
    fs::write(&file, "new\n2\n3\n4\n5\nnew\n").unwrap();
    fs::write(&empty, "").unwrap();
    let after = store.take(&dir).unwrap().unwrap();
    a.record(&store, &before, &after, 1).unwrap();
    let id = a.prune(None).unwrap().points.pop().unwrap().id;
    fs::write(&file, "new\n2\n3\n4\n5\nconflict\n").unwrap();
    let (key, choices) = a.invert(&id, "file", "").unwrap();
    assert!(key.is_empty());
    assert!(choices.contains("@@ #2 @@"));
    assert!(a.invert_block(&id, "file", "", Some(1)).is_err());
    let (key, _) = a.invert_block(&id, "file", "", Some(0)).unwrap();
    a.invert_block(&id, "file", &key, Some(0)).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "old\n2\n3\n4\n5\nconflict\n"
    );
    let (key, _) = a.invert(&id, "empty", "").unwrap();
    a.invert(&id, "empty", &key).unwrap();
    assert_eq!(fs::read_to_string(&empty).unwrap(), "one\r\ntwo\r\n");
    drop((before, after, store, a));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_known_by_its_place_and_not_by_the_letters_of_its_name() {
        let base = std::env::temp_dir().join(format!("hmx-plain-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("alt")).unwrap();
        let base = base.canonicalize().unwrap();
        fs::write(base.join("alt/dag\u{306}.txt"), "x").unwrap();
        assert!(plain(&base, "alt/dag\u{306}.txt"));
        // The disk of macOS finds it under the other spelling too.
        let found = base.join("alt/da\u{11f}.txt").exists();
        assert_eq!(plain(&base, "alt/da\u{11f}.txt"), found);
        std::os::unix::fs::symlink(base.join("alt"), base.join("bağ")).unwrap();
        assert!(!plain(&base, "bağ/dag\u{306}.txt"));
        assert!(!plain(&base, "../alt") && !plain(&base, "yok.txt"));
        fs::remove_dir_all(&base).unwrap();
    }
}
