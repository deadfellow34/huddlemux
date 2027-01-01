//! Git's --- and +++ markers each carry one path. A space within it is literal.
use std::path::{Component, Path};

pub(super) fn literal(name: &str) -> Option<String> {
    let safe = !name.is_empty()
        && !name.contains(|c: char| {
            c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        && Path::new(name).components().all(|c| {
            matches!(c,
            Component::Normal(s) if !s.eq_ignore_ascii_case(".git"))
        });
    safe.then(|| name.to_owned())
}

pub(super) fn name(marker: &str) -> Option<String> {
    let (text, prefix) = if let Some(text) = marker.strip_prefix("--- ") {
        (text, "a/")
    } else {
        (marker.strip_prefix("+++ ")?, "b/")
    };
    let path = text.split('\t').next()?;
    let decoded;
    let path = if path.starts_with('"') {
        // With core.quotePath=false Git still C-quotes double quotes
        // and backslashes. Do not normalize the spaces inside a name.
        decoded = super::json::parse(path.as_bytes())?;
        decoded.text()
    } else {
        path
    };
    literal(path.strip_prefix(prefix)?)
}

/// Reversing a content hunk must leave an unrelated executable-bit
/// change in place. Keep creation and deletion modes for whole files.
pub(super) fn content(patch: &str) -> String {
    let Some((head, body)) = patch.split_once("\n@@ ") else {
        return patch.to_owned();
    };
    let header = head
        .lines()
        .filter(|s| !s.starts_with("old mode ") && !s.starts_with("new mode "));
    format!("{}\n@@ {body}", header.collect::<Vec<_>>().join("\n"))
}

#[cfg(unix)]
pub(super) struct Access {
    path: std::path::PathBuf,
    mode: Option<u32>,
}

#[cfg(unix)]
impl Access {
    pub fn before(
        git: &mut std::process::Command,
        root: &Path,
        name: &str,
    ) -> Result<Self, String> {
        use std::os::unix::fs::PermissionsExt;
        let path = root.join(name);
        let mode = match path.symlink_metadata() {
            Ok(meta) if meta.is_file() => Some(meta.permissions().mode() & 0o777),
            Ok(_) => None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        if let Some(mode) = mode {
            crate::git::restrict_creation(git, mode);
        }
        Ok(Self { path, mode })
    }
    pub fn restore(self) -> Result<(), String> {
        use std::{
            fs,
            os::unix::fs::{MetadataExt, PermissionsExt},
        };
        let Some(mode) = self.mode else { return Ok(()) };
        let meta = match self.path.symlink_metadata() {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.to_string()),
        };
        if meta.mode() & 0o777 == mode {
            return Ok(());
        }
        let file = fs::File::open(&self.path).map_err(|e| e.to_string())?;
        let actual = file.metadata().map_err(|e| e.to_string())?;
        if (actual.dev(), actual.ino()) != (meta.dev(), meta.ino()) {
            return Err("Dosya değişti. Blokları yenile.".into());
        }
        file.set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|e| e.to_string())
    }
}
