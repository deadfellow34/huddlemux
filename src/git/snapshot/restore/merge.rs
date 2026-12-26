//! Undo (or redo) a text delta without clobbering unrelated later edits.
use super::*;
use std::io::Write;

impl Restore {
    /// Like `look`, with a bounded three-way merge for modified text. Conflicts,
    /// opaque blobs and unsupported formats stay in `left`. Git never writes
    /// into the user's project. Only `run` installs confirmed changes.
    pub fn selective(
        store: &Store,
        dir: &Path,
        before: &Snapshot,
        after: &Snapshot,
        paths: &[String],
    ) -> Result<Self, String> {
        let mut plan = Self::look(store, dir, before, after, paths)?;
        let changed: HashSet<_> = plan
            .left
            .iter()
            .filter(|l| l.reason == CHANGED)
            .map(|l| l.path.as_str())
            .collect();
        let candidates: Vec<_> = plan
            .compared
            .files
            .iter()
            .filter(|f| f.kind == Kind::Modified && changed.contains(f.path.as_str()))
            .take(32)
            .cloned()
            .collect();
        if candidates.is_empty() {
            return Ok(plan);
        }
        let Some(current) = store.take(dir)? else {
            return Ok(plan);
        };
        store.0.pair(after, &current)?;
        let entries = entries(&current.0)?;
        let until = Instant::now() + TIME;
        let merged: Vec<_> = candidates
            .into_iter()
            .filter(|f| {
                entries
                    .get(f.path.as_bytes())
                    .is_some_and(|e| plan.merge_one(&f.path, &current, e, until).is_some())
            })
            .collect();
        if !merged.is_empty() {
            let checked = plan.check(merged)?;
            plan.left
                .retain(|l| !checked.files.iter().any(|f| f.path == l.path));
            plan.files.extend(checked.files);
        }
        Ok(plan)
    }

    /// First changed line (current → proposed), for the confirmation dialog.
    pub fn merge_preview(&self, path: &str) -> Option<&str> {
        self.merged.get(path).map(|(_, s)| s.as_str())
    }

    fn merge_one(
        &mut self,
        path: &str,
        current: &Snapshot,
        now: &Entry,
        until: Instant,
    ) -> Option<()> {
        let pair = self.compared.pairs.get(path.as_bytes())?;
        let (old, new) = (pair.old.as_ref()?, pair.new.as_ref()?);
        if !matches!(now.mode, 0o100644 | 0o100755)
            || [&current.0, &self.before.0, &self.after.0]
                .iter()
                .any(|r| r.opaque.contains_key(path.as_bytes()))
        {
            return None;
        }
        // git merge-file takes OURS, BASE, THEIRS. To undo, apply the inverse
        // patch after → before on top of the current working copy.
        let mut files = Vec::new();
        let mut present = String::new();
        for (i, entry) in [now, new, old].into_iter().enumerate() {
            if entry.mode != now.mode || u64::from(entry.size) > MIB || Instant::now() >= until {
                return None;
            }
            let mut cmd = if i == 0 {
                self.inner.reading(&self.after.0, &current.0)
            } else {
                self.inner.reading(&self.before.0, &self.after.0)
            };
            cmd.args(["cat-file", "blob", &entry.id.to_string()]);
            let data = run::run(cmd, Vec::new(), MIB, until).ok()?;
            if data.len() != entry.size as usize || data.contains(&0) {
                return None;
            }
            let text = String::from_utf8(data).ok()?;
            let tmp = self.inner.index(&current.0.place);
            fs::write(&tmp.path, text.as_bytes()).ok()?;
            files.push(tmp);
            if i == 0 {
                present = text;
            }
        }
        let mut cmd = self.inner.reading(&self.after.0, &current.0);
        cmd.args(["merge-file", "-p", "--"])
            .args(files.iter().map(|f| &f.path));
        // A nonzero exit includes conflicts. Never install conflict markers.
        let out = run::run(cmd, Vec::new(), MIB, until).ok()?;
        let result = std::str::from_utf8(&out).ok()?;
        if present == result {
            return None;
        }
        let n = present
            .lines()
            .zip(result.lines())
            .take_while(|(a, b)| a == b)
            .count();
        let line = |s: &str| {
            clean(
                &s.lines()
                    .nth(n)
                    .unwrap_or("∅")
                    .chars()
                    .take(48)
                    .collect::<String>(),
            )
        };
        let preview = format!("L{} · {} → {}", n + 1, line(&present), line(result));
        let mut target = fs::OpenOptions::new()
            .append(true)
            .open(&self.content.file.path)
            .ok()?;
        let at = target.metadata().ok()?.len();
        target.write_all(&out).ok()?;
        let back = self.content.back.get_mut(path)?;
        back.mode = current
            .0
            .modes
            .get(path.as_bytes())
            .copied()
            .or_else(|| usual(&self.inner.empty, now.mode & 0o111 != 0));
        back.at = at;
        back.len = out.len() as u64;
        back.crlf = false;
        back.mixed = false;
        self.merged.insert(path.to_owned(), (now.clone(), preview));
        Some(())
    }
}
