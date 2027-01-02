//! Recheck the working tree after waiting for the backup list. Keep the old
//! files until checkout has finished, never ask Git to overwrite a late save.
use super::{Index, Move, NOTHING, Taken, clean};
use std::{fs, io, path::Path, time::SystemTime};

const CHANGED: &str =
    "Dosyalar bu arada değişti. Hiçbirine dokunulmadı. Listeyi yenileyip yeniden dene.";

#[derive(PartialEq, Eq)]
struct Stamp {
    kind: fs::FileType,
    size: u64,
    modified: SystemTime,
    permissions: fs::Permissions,
    #[cfg(unix)]
    inode: u64,
}
fn stamp(path: &Path) -> io::Result<Stamp> {
    let info = path.symlink_metadata()?;
    Ok(Stamp {
        kind: info.file_type(),
        size: info.len(),
        modified: info.modified()?,
        permissions: info.permissions(),
        #[cfg(unix)]
        inode: std::os::unix::fs::MetadataExt::ino(&info),
    })
}

pub(super) fn checked(
    base: &Path,
    index: &Index<'_>,
    before: &Taken,
    target: &str,
    moves: &[Move],
    backup: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let existing = moves.iter().filter(|m| m.old != NOTHING);
    let files = existing.map(|m| {
        let seen = stamp(&index.top.join(&m.path)).map_err(|_| CHANGED.to_owned())?;
        Ok::<_, String>((m, seen))
    });
    let files = files.collect::<Result<Vec<_>, _>>()?;
    // Start with a fresh index: the old one's cached timestamps could hide
    // a second save of the same size. Check ignored files again as well.
    let fresh = Index::new(base, index.top)?;
    if fresh.work_tree()? != *before
        || fresh.changed(fresh.moves(&before.tree, target)?) != moves
        || moves.iter().any(|m| m.obstacle(index.top).is_some())
    {
        return Err(CHANGED.into());
    }
    backup()?;
    let names = moves.iter().flat_map(|m| [m.path.as_bytes(), &[0]]);
    let names = names.flatten().copied().collect::<Vec<_>>();
    replace(index.top, &files, || {
        index.git(&["checkout-index", "-z", "--stdin"], Some(&names))?;
        for item in moves {
            let meta = index.top.join(&item.path).symlink_metadata();
            if !meta.is_ok_and(|m| m.is_file() || m.is_symlink()) {
                return Err(format!("{} tam bu sırada değişti.", clean(&item.path)));
            }
        }
        Ok(())
    })
}

fn replace(
    top: &Path,
    files: &[(&Move, Stamp)],
    checkout: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let scratch = top.join(format!(".huddlemux-geri-{}", crate::remote::random_code()?));
    let dir = fs::DirBuilder::new();
    #[cfg(unix)]
    let dir = {
        use std::os::unix::fs::DirBuilderExt;
        let mut dir = dir;
        dir.mode(0o700);
        dir
    };
    dir.create(&scratch).map_err(|e| e.to_string())?;
    let mut moved = Vec::new();
    let run = || {
        fs::write(scratch.join(".gitignore"), "*\n").map_err(|e| e.to_string())?;
        for (item, seen) in files {
            let path = top.join(&item.path);
            let old = scratch.join("old").join(&item.path);
            if let Some(parent) = old.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            if item.obstacle(top).is_some() || stamp(&path).ok().as_ref() != Some(seen) {
                return Err(format!("{} tam bu sırada değişti.", clean(&item.path)));
            }
            fs::rename(&path, &old).map_err(|e| e.to_string())?;
            moved.push((*item, seen));
            if stamp(&old).ok().as_ref() != Some(seen) {
                return Err(format!("{} tam bu sırada değişti.", clean(&item.path)));
            }
        }
        checkout()
    };
    let result = run();
    finish(top, &scratch, &moved, result)
}

/// A competing writer may have used a vacant name or kept an old file
/// open. Leave both versions in that case, and say where the old one lies.
fn finish(
    top: &Path,
    scratch: &Path,
    moved: &[(&Move, &Stamp)],
    result: Result<(), String>,
) -> Result<(), String> {
    let mut left = Vec::new();
    for (item, seen) in moved {
        let old = scratch.join("old").join(&item.path);
        if result.is_err() {
            // Hard linking back never overwrites a file that appeared in between.
            if item.obstacle(top).is_some() || fs::hard_link(&old, top.join(&item.path)).is_err() {
                left.push(clean(&item.path));
            }
        } else if stamp(&old).ok().as_ref() != Some(seen) {
            left.push(clean(&item.path));
        }
    }
    if !left.is_empty() {
        let reason = result.err().unwrap_or_default();
        return Err(format!(
            "{reason} Geri alma yarıda kaldı. Şunlar yerine konamadı: {}. Kaldırılan dosyalar burada duruyor, onları elle geri taşı: {}",
            left.join(", "),
            scratch.join("old").display()
        ));
    }
    fs::remove_dir_all(scratch).map_err(|_| {
        format!(
            " Geçici klasör silinemedi, onu elle sil: {}",
            scratch.display()
        )
    })?;
    result.map_err(|why| {
        format!("Bazı dosyalar geri alınamadı. Önceki halin listenin başında. {why}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_checkout_puts_back_only_files_without_a_new_owner() {
        let dir = std::env::temp_dir().join(crate::remote::random_code().unwrap());
        fs::create_dir(&dir).unwrap();
        let entry = |path: &str| Move {
            path: path.to_owned(),
            old: "100644".into(),
            new: "100644".into(),
            blob: String::new(),
        };
        let moves = [entry("first"), entry("second")];
        let files = moves.each_ref().map(|m| {
            let file = dir.join(&m.path);
            fs::write(&file, "backup").unwrap();
            (m, stamp(&file).unwrap())
        });
        let result = replace(&dir, &files, || {
            fs::write(dir.join("first"), "newer").unwrap();
            Err("busy".into())
        });
        let why = result.unwrap_err();
        assert_eq!(fs::read(dir.join("first")).unwrap(), b"newer");
        assert_eq!(fs::read(dir.join("second")).unwrap(), b"backup");
        let old = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir())
            .unwrap();
        assert!(why.contains(&*old.to_string_lossy()));
        assert_eq!(fs::read(old.join("old/first")).unwrap(), b"backup");
        fs::remove_dir_all(dir).unwrap();
    }
}
