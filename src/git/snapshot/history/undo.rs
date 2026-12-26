//! Invert one archived text change after a restart. Recompute and compare the
//! reviewed change before using the same checked writer as live turn undo.
use super::super::{age::Moment, replace};
use super::*;

const CONFLICT: &str = "Dosya değişti veya çakışma var. Hiçbir değişiklik yapılmadı.";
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
        let dir = Path::new(&self.project);
        let target = dir.join(name);
        let (before, after) = self.revisions(id)?.remove(name).ok_or(BAD)?;
        if target.canonicalize().map_err(error)? != target {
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
            let crlf = current.contains("\r\n");
            if crlf && current.replace("\r\n", "").contains('\n') {
                return Err(CONFLICT.into());
            }
            for (file, s) in [("live", &current), ("after", &base), ("before", &prior)] {
                system::atomic(&tmp.join(file), s.replace("\r\n", "\n").as_bytes())
                    .map_err(error)?;
            }
            let mut cmd = crate::git::command(&tmp);
            cmd.args(["merge-file", "-p", "--", "live", "after", "before"]);
            let merged = run::run(cmd, Vec::new(), MIB, Instant::now() + compare::TIME)
                .map_err(|_| CONFLICT)?;
            let mut proposed = to_text(merged)?;
            if crlf {
                proposed = proposed.replace('\n', "\r\n")
            }
            if proposed == current {
                return Err(CONFLICT.into());
            }
            let key = format!("{:016x}", hash((id, name, &current, &proposed)));
            let n = current
                .lines()
                .zip(proposed.lines())
                .take_while(|(x, y)| x == y)
                .count();
            let line = |s: &str| {
                crate::model::clean(
                    &s.lines()
                        .nth(n)
                        .unwrap_or("∅")
                        .chars()
                        .take(100)
                        .collect::<String>(),
                )
            };
            let preview = format!("L{} · {} → {}", n + 1, line(&current), line(&proposed));
            if confirm.is_empty() {
                return Ok((key, preview));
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
