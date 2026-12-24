//! Cooperative leases for declared write targets, held for the child process lifetime.
use crate::{cache, system};
use std::path::{Path, PathBuf};

fn resolve(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = dir.join(name);
    let target = match p.symlink_metadata() {
        Ok(_) => p.canonicalize().ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => p
            .parent()
            .and_then(|d| Some(d.canonicalize().ok()?.join(p.file_name()?))),
        _ => None,
    }
    .ok_or("Yazma hedefi doğrulanamadı.")?;
    if !target.starts_with(dir) || target == dir || target.is_dir() {
        return Err("Proje içinde bir dosya belirt.".into());
    }
    Ok(target)
}
pub fn parse(cwd: &Path, args: &mut Vec<String>) -> Result<Vec<PathBuf>, String> {
    let dir = cwd.canonicalize().map_err(|_| "Proje açılamadı.")?;
    let mut names = Vec::new();
    let mut i = 0;
    while args.get(i).is_some_and(|s| s == "--writes") {
        names.push(resolve(
            &dir,
            args.get(i + 1).ok_or("--writes DOSYA PROGRAM")?,
        )?);
        i += 2;
    }
    args.drain(..i);
    let bin = args
        .first()
        .filter(|s| !s.is_empty())
        .ok_or("Program adı gerekli.")?;
    let command = Path::new(bin)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    for (i, name) in args.iter().enumerate().skip(1) {
        let output = matches!(args[i - 1].as_str(), "-o" | "--output")
            || matches!(
                command,
                "tee" | "touch" | "rm" | "truncate" | "unlink" | "mv"
            )
            || (matches!(command, "cp" | "install" | "ln") && i + 1 == args.len());
        if output
            && !name.starts_with('-')
            && let Ok(p) = resolve(&dir, name)
        {
            names.push(p)
        }
    }
    names.sort();
    names.dedup();
    if names.len() > 64 {
        return Err("En fazla 64 yazma hedefi seç.".into());
    }
    Ok(names)
}
pub fn acquire(base: &Path, targets: &[PathBuf]) -> Result<Vec<system::Lock>, String> {
    if targets.is_empty() {
        return Ok(vec![]);
    }
    let locks = base.join("write-locks");
    system::private(&locks).map_err(|e| e.to_string())?;
    let mut ids = targets
        .iter()
        .map(|p| {
            if cfg!(any(windows, target_os = "macos")) {
                cache::hash(p.to_string_lossy().to_lowercase())
            } else {
                cache::hash(p)
            }
        })
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().map(|id|system::lock(&locks.join(format!("{id:016x}.lock")),false)
        .map_err(|_|"Yazma hedefi kilitli. Aynı dosyaya yazan görevi bekle veya /worktree AD ile ayrı çalış.".into())).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collision_across_jobs_and_release() {
        let base = std::env::temp_dir().join(format!("ortak-writes-{}", std::process::id()));
        std::fs::create_dir(&base).unwrap();
        let mut args = vec!["--writes".into(), "ç dosya".into(), "tool".into()];
        let targets = parse(&base, &mut args).unwrap();
        assert_eq!(args, ["tool"]);
        let a = acquire(&base, &targets).unwrap();
        let b = parse(&base, &mut vec!["touch".into(), "./ç dosya".into()]).unwrap();
        assert!(acquire(&base, &b).is_err());
        assert!(resolve(&base, "../dışarı").is_err());
        drop(a);
        drop(acquire(&base, &b).unwrap());
        std::fs::remove_dir_all(base).unwrap();
    }
}
