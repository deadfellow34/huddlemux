//! A preview is bound to the exact project, filename and bytes read.
use super::{EXCLUDE_END, EXCLUDE_START, TEMPLATES};
use crate::suite::place::Place;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::Command,
};

const CHANGED: &str = "Dosya değişti. Önizlemeyi yenile.";
const GIT_ERROR: &str = "Git dışlaması doğrulanamadı. Şablon kurulmadı.";

#[derive(Clone, Debug)]
pub struct Edit {
    /// The folder of the project, or what names it on another computer.
    pub project: PathBuf,
    /// Its files are on another computer.
    far: Option<Place>,
    pub idx: usize,
    pub before: Option<String>,
    written: Option<String>,
    exclude: Option<FileChange>,
}

#[derive(Clone, Debug)]
struct FileChange {
    path: PathBuf,
    before: Option<String>,
    after: String,
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
        Ok(m) if !m.is_file() || m.len() > 1024 * 1024 => {
            Err("Dosya güvenle önizlenemiyor.".into())
        }
        Ok(_) => fs::read_to_string(path)
            .map(Some)
            .map_err(|e| e.to_string()),
    }
}

fn save(path: &Path, expected: Option<&str>, new: Option<&str>) -> Result<(), String> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|e| e.to_string())?;
    if let Some(text) = new {
        if text.len() > 1024 * 1024 {
            return Err("Dosya güvenle önizlenemiyor.".into());
        }
        tmp.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        if expected.is_some() {
            let permissions = fs::metadata(path).map_err(|e| e.to_string())?.permissions();
            tmp.as_file()
                .set_permissions(permissions)
                .map_err(|e| e.to_string())?;
        }
    }
    if read(path)?.as_deref() != expected {
        return Err(CHANGED.into());
    }
    if new.is_none() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    } else if expected.is_none() {
        tmp.persist_noclobber(path).map_err(|e| e.to_string())?;
    } else {
        tmp.persist(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl FileChange {
    fn undo(&self) -> Result<(), String> {
        save(&self.path, Some(&self.after), self.before.as_deref())
    }
}

fn protect(project: &Path, rel: &str) -> Result<Option<FileChange>, String> {
    let git = |args: &[&str]| {
        let mut cmd = Command::new("git");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.current_dir(project)
            .args(["-c", "core.fsmonitor=false", "--no-optional-locks"])
            .args(args)
            .output()
            .map_err(|_| GIT_ERROR.to_owned())
    };
    let tracked = git(&["ls-files", "--", rel])?;
    if !tracked.status.success() {
        return Err(GIT_ERROR.into());
    }
    if !tracked.stdout.is_empty() {
        return Err("Git bu dosyayı izliyor. Yalnızca yerelde tutulamaz.".into());
    }
    let ignored = || git(&["check-ignore", "-q", "--", rel]).is_ok_and(|out| out.status.success());
    if ignored() {
        return Ok(None);
    }
    let location = git(&["rev-parse", "--git-path", "info/exclude"])?;
    if !location.status.success() {
        return Err(GIT_ERROR.into());
    }
    let file = std::str::from_utf8(&location.stdout)
        .map_err(|_| GIT_ERROR)?
        .trim_end();
    let path = project.join(file);
    if !path.ends_with("info/exclude") || path.parent().is_none_or(|parent| parent.is_symlink()) {
        return Err(GIT_ERROR.into());
    }
    fs::create_dir_all(path.parent().unwrap()).map_err(|_| GIT_ERROR)?;
    let before = read(&path).map_err(|_| GIT_ERROR)?;
    let after = format!(
        "{}\n{EXCLUDE_START}\n{rel}\n{EXCLUDE_END}\n",
        before.as_deref().unwrap_or_default()
    );
    save(&path, before.as_deref(), Some(&after)).map_err(|_| GIT_ERROR)?;
    let change = FileChange {
        path,
        before,
        after,
    };
    if !ignored() {
        change.undo()?;
        return Err(GIT_ERROR.into());
    }
    Ok(Some(change))
}

impl Edit {
    pub fn preview(project: PathBuf, idx: usize) -> Result<Self, String> {
        let before = read(&project.join(TEMPLATES[idx].rel_path))?;
        Ok(Self {
            project,
            far: None,
            idx,
            before,
            written: None,
            exclude: None,
        })
    }
    /// The same for a project behind an SSH connection, which `project` only names.
    pub fn preview_far(project: PathBuf, place: Place, idx: usize) -> Result<Self, String> {
        let before = place.look(TEMPLATES[idx].rel_path)?;
        Ok(Self {
            project,
            far: Some(place),
            idx,
            before,
            written: None,
            exclude: None,
        })
    }
    fn save(&self, expected: Option<&str>, new: Option<&str>) -> Result<(), String> {
        let rel = TEMPLATES[self.idx].rel_path;
        match &self.far {
            Some(place) => place.replace(rel, expected, new),
            None => save(&self.project.join(rel), expected, new),
        }
    }

    // A single replacement hunk with common prefix/suffix as context. The
    // template is small and fixed, even if the current file is much larger.
    pub fn diff(&self) -> String {
        let old: Vec<_> = self
            .before
            .as_deref()
            .unwrap_or_default()
            .split_inclusive('\n')
            .collect();
        let new: Vec<_> = TEMPLATES[self.idx].content.split_inclusive('\n').collect();
        let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let mut out = String::new();
        for (mark, lines) in [
            ("  ", &old[..prefix]),
            ("- ", &old[prefix..old.len() - suffix]),
            ("+ ", &new[prefix..new.len() - suffix]),
            ("  ", &old[old.len() - suffix..]),
        ] {
            for line in lines {
                out.push_str(mark);
                out.push_str(line);
                if !line.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
        out
    }

    pub fn applied(&self) -> bool {
        self.written.is_some()
    }

    pub fn apply(mut self, merge: bool, local: bool) -> Result<Self, String> {
        let tpl = &TEMPLATES[self.idx];
        let new = if merge {
            let old = self.before.as_deref().unwrap_or_default();
            if old.contains(tpl.content.trim()) || tpl.rel_path.ends_with(".toml") {
                return Err("Şablon otomatik birleştirilemiyor.".into());
            }
            format!("{old}\n\n{}", tpl.content)
        } else {
            tpl.content.to_owned()
        };
        if local && self.far.is_none() {
            self.exclude = protect(&self.project, tpl.rel_path)?;
        }
        if let Err(reason) = self.save(self.before.as_deref(), Some(&new)) {
            if let Some(change) = self.exclude {
                change.undo()?;
            }
            return Err(reason);
        }
        self.written = Some(new);
        Ok(self)
    }

    pub fn undo(&self) -> Result<(), String> {
        self.save(self.written.as_deref(), self.before.as_deref())?;
        if let Some(change) = &self.exclude {
            change.undo()?;
        }
        Ok(())
    }
}
