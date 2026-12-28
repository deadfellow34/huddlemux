//! #10 Safe project file browser: read and write, here and over SSH.
use super::*;
use std::{io::ErrorKind, path::Component};

/// The host answers `replace`, and `look` for a file that may be missing.
pub const REPLACE: &str = "fs-replace-v1";
/// The file has changed since somebody has looked at it.
pub const CHANGED: &str = "Dosya bu arada değişti. Yeniden bak.";
const MOST: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

pub fn fs_list(dir: &Path, subdir: &str) -> Result<Vec<FsEntry>, String> {
    let canon_root = dir
        .canonicalize()
        .map_err(|_| "Proje klasörü bulunamadı.")?;
    let target = if subdir.trim().is_empty() {
        canon_root.clone()
    } else {
        canon_root
            .join(subdir.trim().trim_start_matches('/'))
            .canonicalize()
            .map_err(|_| "Klasör bulunamadı.")?
    };
    if !target.starts_with(&canon_root) || !target.is_dir() {
        return Err("Klasör proje sınırları dışında.".into());
    }
    let mut out = Vec::new();
    let entries = fs::read_dir(&target).map_err(|e| e.to_string())?;
    for entry in entries.flatten().take(300) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".git" || name == "node_modules" || name == "target" {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        let rel = path
            .strip_prefix(&canon_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push(FsEntry {
            path: rel,
            is_dir: meta.is_dir(),
            size: if meta.is_dir() { 0 } else { meta.len() },
        });
    }
    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.path.cmp(&b.path)));
    Ok(out)
}

pub fn fs_read(dir: &Path, rel: &str) -> Result<String, String> {
    let canon_root = dir
        .canonicalize()
        .map_err(|_| "Proje klasörü bulunamadı.")?;
    let full = canon_root
        .join(rel.trim().trim_start_matches('/'))
        .canonicalize()
        .map_err(|_| "Dosya bulunamadı.")?;
    if !full.starts_with(&canon_root) || !full.is_file() {
        return Err("Dosya proje klasörü dışında.".into());
    }
    let meta = fs::metadata(&full).map_err(|e| e.to_string())?;
    if meta.len() > MOST as u64 {
        return Err("Dosya burada göstermek için çok büyük (256 KB sınırı).".into());
    }
    let bytes = fs::read(&full).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|_| "Bu dosya metin dosyası değil.".into())
}

/// What a file holds now. None: there is none.
pub fn fs_look(dir: &Path, rel: &str) -> Result<Option<String>, String> {
    let full = place(dir, rel)?;
    match fs::symlink_metadata(&full) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
        Ok(_) => fs_read(dir, rel).map(Some),
    }
}

/// Where a file of the project lies or would lie. It creates nothing.
fn place(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    const BAD: &str = "Geçersiz dosya yolu veya boyut.";
    let root = dir
        .canonicalize()
        .map_err(|_| "Proje klasörü bulunamadı.")?;
    let rel = Path::new(rel.trim().trim_start_matches('/'));
    // What lies in `.git` can be a command that Git runs.
    let normal = |c| matches!(c, Component::Normal(n) if !n.eq_ignore_ascii_case(".git"));
    if rel.as_os_str().is_empty() || !rel.components().all(normal) {
        return Err(BAD.into());
    }
    let full = root.join(rel);
    let there = full.ancestors().find(|p| fs::symlink_metadata(p).is_ok());
    let real = there.ok_or(BAD)?.canonicalize().map_err(|_| BAD)?;
    if !real.starts_with(&root) {
        return Err("Hedef yol proje klasörü dışında.".into());
    }
    Ok(full)
}

/// Writes a file that is still as `expected` says, where None means that there is none.
/// Without `new` the file is taken away again.
pub fn fs_replace(
    dir: &Path,
    rel: &str,
    expected: Option<&str>,
    new: Option<&str>,
) -> Result<(), String> {
    if new.is_some_and(|text| text.len() > MOST) {
        return Err("Geçersiz dosya yolu veya boyut.".into());
    }
    let full = place(dir, rel)?;
    if fs_look(dir, rel)?.as_deref() != expected {
        return Err(CHANGED.into());
    }
    let Some(new) = new else {
        return match expected {
            Some(_) => fs::remove_file(&full).map_err(|e| e.to_string()),
            None => Ok(()),
        };
    };
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?
    }
    system::overwrite(&full, new.as_bytes()).map_err(|e| e.to_string())
}

/// Writes a file, whatever is there. Only for windows that do not know [`fs_replace`].
pub fn fs_write(dir: &Path, rel: &str, content: &str) -> Result<(), String> {
    let old = fs_look(dir, rel)?;
    fs_replace(dir, rel, old.as_deref(), Some(content))
}

/// What a window asks for over SSH. Whether it may write is for the caller to know.
pub fn fs_answer(dir: &Path, v: &Value<'_>) -> Result<String, String> {
    let path = v["path"].text();
    match v["action"].text() {
        "read" => {
            let text = fs_read(dir, path)?;
            Ok(format!(r#"{{"content":{}}}"#, quote(&text)))
        }
        "look" => {
            let text = fs_look(dir, path)?;
            let text = text.map_or("null".into(), |t| quote(&t));
            Ok(format!(r#"{{"content":{text}}}"#))
        }
        "write" => fs_write(dir, path, v["content"].text()).map(|()| r#"{"ok":true}"#.into()),
        "replace" => {
            let [old, new] = ["expected", "content"].map(|key| match &v[key] {
                Value::String(text) => Some(&**text),
                _ => None,
            });
            fs_replace(dir, path, old, new).map(|()| r#"{"ok":true}"#.into())
        }
        _ => Ok(encode_fs(&fs_list(dir, v["subdir"].text())?)),
    }
}

pub fn encode_fs(items: &[FsEntry]) -> String {
    let rows = items
        .iter()
        .map(|e| {
            format!(
                r#"{{"path":{},"is_dir":{},"size":{}}}"#,
                quote(&e.path),
                e.is_dir,
                e.size
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"entries":[{rows}]}}"#)
}

pub fn decode_fs(v: &Value<'_>) -> Vec<FsEntry> {
    v["entries"]
        .items()
        .iter()
        .take(300)
        .map(|x| FsEntry {
            path: clean(x["path"].text()),
            is_dir: x["is_dir"].yes(),
            size: x["size"].number().unwrap_or(0),
        })
        .filter(|e| !e.path.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn folder(name: &str) -> Folder {
        let id = std::process::id();
        let root = std::env::temp_dir().join(format!("huddlemux-fs-{name}-{id}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("proje")).unwrap();
        Folder(root)
    }

    #[test]
    fn fs_browser_blocks_parent_escape() {
        let root = folder("escape");
        let dir = root.0.join("proje");
        fs_write(&dir, "notes/a.txt", "merhaba").unwrap();
        assert_eq!(fs_read(&dir, "notes/a.txt").unwrap(), "merhaba");
        for bad in ["../escape.txt", "", "a/../../b", ".git/hooks/pre-commit"] {
            assert!(fs_write(&dir, bad, "bad").is_err(), "{bad}");
        }
        let list = fs_list(&dir, "").unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].is_dir);
        // A name with two dots in it is a name.
        fs_write(&dir, "a..b.txt", "x").unwrap();
    }

    #[test]
    fn a_file_is_replaced_only_as_it_was_seen() {
        let root = folder("replace");
        let dir = root.0.join("proje");
        assert_eq!(fs_look(&dir, "AGENTS.md").unwrap(), None);
        fs_replace(&dir, "AGENTS.md", None, Some("bir")).unwrap();
        assert_eq!(
            fs_replace(&dir, "AGENTS.md", None, Some("iki")).unwrap_err(),
            CHANGED
        );
        assert_eq!(fs_look(&dir, "AGENTS.md").unwrap().unwrap(), "bir");
        fs_replace(&dir, "AGENTS.md", Some("bir"), Some("iki")).unwrap();
        assert_eq!(
            fs_replace(&dir, "AGENTS.md", Some("bir"), None).unwrap_err(),
            CHANGED
        );
        fs_replace(&dir, "AGENTS.md", Some("iki"), None).unwrap();
        assert_eq!(fs_look(&dir, "AGENTS.md").unwrap(), None);
        // What cannot be shown is not replaced either.
        fs::write(dir.join("resim"), [0xff, 0xfe, 0]).unwrap();
        assert!(fs_write(&dir, "resim", "metin").is_err());
        assert_eq!(fs::read(dir.join("resim")).unwrap(), [0xff, 0xfe, 0]);
    }

    #[cfg(unix)]
    #[test]
    fn a_written_file_keeps_its_rights_and_stays_in_the_project() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = folder("rights");
        let dir = root.0.join("proje");
        let mode = |name: &str| dir.join(name).metadata().unwrap().permissions().mode() & 0o777;
        fs::write(dir.join("çalış.sh"), "eski").unwrap();
        fs::set_permissions(dir.join("çalış.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        fs_write(&dir, "çalış.sh", "yeni").unwrap();
        assert_eq!(mode("çalış.sh"), 0o755);
        symlink("çalış.sh", dir.join("bağ")).unwrap();
        fs_write(&dir, "bağ", "bağdan").unwrap();
        assert!(dir.join("bağ").is_symlink());
        assert_eq!(fs_read(&dir, "çalış.sh").unwrap(), "bağdan");
        fs::write(root.0.join("dışarı"), "gizli").unwrap();
        symlink(&root.0, dir.join("kaçış")).unwrap();
        assert!(fs_write(&dir, "kaçış/yeni/dosya", "x").is_err());
        assert!(fs_write(&dir, "kaçış/dışarı", "x").is_err());
        assert!(!root.0.join("yeni").exists());
        assert_eq!(fs::read_to_string(root.0.join("dışarı")).unwrap(), "gizli");
    }
}
