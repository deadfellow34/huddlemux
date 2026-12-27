//! Net changes between the saved end states of two turns.
use super::*;

pub struct Comparison {
    pub first: Point,
    pub last: Point,
    pub rows: Vec<(String, &'static str)>,
    pub patch: Option<String>,
}

#[derive(PartialEq)]
struct Saved {
    oid: String,
    executable: bool,
    size: u64,
}

pub fn inspect(dir: &Path, one: &str, two: &str, selected: &str) -> Result<Comparison> {
    open(dir)?.compare_points(one, two, selected)
}

fn saved(m: &Manifest) -> Result<BTreeMap<String, Saved>> {
    let data = read(&m.path, MAX_POINT)?;
    let mut items = BTreeMap::new();
    for row in std::str::from_utf8(&data).map_err(|_| BAD)?.lines().skip(1) {
        let mut cols = row.splitn(4, '\t');
        let oid = cols.next().filter(|s| valid_oid(s)).ok_or(BAD)?;
        let executable = match cols.next() {
            Some("before") => continue,
            Some("x") => true,
            Some("-") => false,
            _ => return Err(BAD.into()),
        };
        let size = cols.next().and_then(|s| s.parse().ok()).ok_or(BAD)?;
        let name = cols.next().filter(|s| safe(s)).ok_or(BAD)?;
        if items
            .insert(
                name.to_owned(),
                Saved {
                    oid: oid.to_owned(),
                    executable,
                    size,
                },
            )
            .is_some()
        {
            return Err(BAD.into());
        }
    }
    Ok(items)
}

impl Archive {
    fn compare_points(&self, one: &str, two: &str, selected: &str) -> Result<Comparison> {
        if one == two || (!selected.is_empty() && !safe(selected)) {
            return Err(BAD.into());
        }
        // Match against known project manifests. Never join a requested ID to a path.
        let mut matches = self.manifests()?.into_iter().filter(|m| {
            m.point.id.starts_with(&self.prefix) && (m.point.id == one || m.point.id == two)
        });
        let last = matches.next().ok_or(BAD)?;
        let first = matches.next().ok_or(BAD)?;
        if last.point.id == first.point.id || matches.next().is_some() {
            return Err(BAD.into());
        }
        let (before, after) = (saved(&first)?, saved(&last)?);
        let mut rows = Vec::new();
        let mut patch = None;
        let names: std::collections::BTreeSet<_> = before.keys().chain(after.keys()).collect();
        for name in names {
            let (a, b) = (before.get(name), after.get(name));
            let kind = match (a, b) {
                (Some(old), Some(new)) if old == new => continue,
                (Some(_), Some(_)) => "modified",
                (None, Some(_)) if first.point.omitted == 0 => "added",
                (Some(_), None) if last.point.omitted == 0 => "removed",
                _ => "unknown",
            };
            if selected == name && kind != "unknown" {
                patch = self.text_diff(a, b)?;
            }
            rows.push((name.clone(), kind));
        }
        if !selected.is_empty() && !rows.iter().any(|(n, _)| n == selected) {
            return Err(BAD.into());
        }
        Ok(Comparison {
            first: first.point,
            last: last.point,
            rows,
            patch,
        })
    }

    fn text_diff(&self, from: Option<&Saved>, to: Option<&Saved>) -> Result<Option<String>> {
        let content = |item: Option<&Saved>| -> Result<Option<String>> {
            let Some(item) = item else {
                return Ok(Some(String::new()));
            };
            if item.size > MIB {
                return Ok(None);
            }
            let b = read(&self.object(&item.oid), MIB)?;
            Ok(String::from_utf8(b).ok().filter(|s| !s.contains('\0')))
        };
        let (Some(left), Some(right)) = (content(from)?, content(to)?) else {
            return Ok(None);
        };
        if left == right {
            return Ok(Some(String::new()));
        }
        let tmp = self
            .root
            .join(format!("range-{:016x}", hash(SystemTime::now())));
        fs::create_dir(&tmp).map_err(error)?;
        let blocks = undo::blocks(&tmp, &left, &right);
        fs::remove_dir_all(&tmp).map_err(error)?;
        let diff = undo::preview(&left, &blocks?, None);
        Ok(Some(diff))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_states_are_ordered_and_a_reverted_change_disappears() {
        let root = std::env::temp_dir().join(format!("range-{:016x}", hash(SystemTime::now())));
        let dir = root.join("project");
        fs::create_dir_all(&dir).unwrap();
        assert!(
            crate::git::command(&dir)
                .args(["init", "--quiet", "--template="])
                .status()
                .unwrap()
                .success()
        );
        let store = Store::open(&root.join("turns")).unwrap();
        let a = Archive::open(&root, &dir).unwrap();
        let before = store.take(&dir).unwrap().unwrap();
        fs::write(dir.join("stable"), "ok\n").unwrap();
        fs::write(dir.join("edit"), "old\n").unwrap();
        fs::write(dir.join("gone"), "removed\n").unwrap();
        let first = store.take(&dir).unwrap().unwrap();
        a.record(&store, &before, &first, 3).unwrap();
        fs::write(dir.join("stable"), "temporary\n").unwrap();
        let middle = store.take(&dir).unwrap().unwrap();
        a.record(&store, &first, &middle, 1).unwrap();
        fs::write(dir.join("stable"), "ok\n").unwrap();
        fs::write(dir.join("edit"), "new\n").unwrap();
        fs::write(dir.join("added"), "new\n").unwrap();
        fs::remove_file(dir.join("gone")).unwrap();
        let end = store.take(&dir).unwrap().unwrap();
        a.record(&store, &middle, &end, 4).unwrap();
        let all = a.prune(None).unwrap().points;
        let (early, late) = (&all[2].id, &all[0].id);
        fs::write(dir.join("edit"), "unrelated\n").unwrap();
        let d = a.compare_points(late, early, "edit").unwrap();
        assert_eq!(d.first.id, *early);
        assert_eq!(d.last.id, *late);
        assert_eq!(
            d.rows,
            vec![
                ("added".into(), "added"),
                ("edit".into(), "modified"),
                ("gone".into(), "removed")
            ]
        );
        let diff = d.patch.unwrap();
        assert!(diff.contains("-old\n") && diff.contains("+new\n"));
        assert!(!diff.contains("unrelated"));
        for (name, line) in [("gone", "-removed"), ("added", "+new")] {
            assert!(
                a.compare_points(early, late, name)
                    .unwrap()
                    .patch
                    .unwrap()
                    .contains(line)
            );
        }
        assert!(a.compare_points(early, early, "").is_err());
        assert!(a.compare_points(early, "unknown", "").is_err());
        assert!(a.compare_points(early, late, "../escape").is_err());
        drop((before, first, middle, end, store, a));
        fs::remove_dir_all(root).unwrap();
    }
}
