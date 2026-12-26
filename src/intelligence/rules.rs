//! Validate every selected instruction file before publishing any rule.
use crate::{cache::hash, json::quote, system};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

pub fn rule_targets(target: &str) -> Vec<&'static str> {
    match target.trim().to_lowercase().as_str() {
        "claude" | "claude.md" => vec!["CLAUDE.md"],
        "gemini" | "gemini.md" | "agy" => vec!["GEMINI.md"],
        "agents" | "agents.md" | "codex" => vec!["AGENTS.md"],
        "all" | "tumu" | "hepsi" => vec!["AGENTS.md", "CLAUDE.md", "GEMINI.md"],
        _ => Vec::new(),
    }
}

struct Edit {
    name: &'static str,
    path: PathBuf,
    original: Option<String>,
    addition: String,
}

fn read(path: &Path) -> Result<Option<String>, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
        return Err("En fazla 4 MiB boyutunda normal bir dosya gerekli.".into());
    }
    let text = fs::read_to_string(path).map_err(|e| format!("UTF-8 metni okunamadı. {e}"))?;
    if text.contains('\0') {
        return Err("Dosya UTF-8 metni içermiyor.".into());
    }
    Ok(Some(text))
}

fn prepare(dir: &Path, target: &str, rule: &str) -> Result<Vec<Edit>, String> {
    let clean = rule.trim().trim_start_matches(['-', '*', ' ']).trim();
    if clean.is_empty() || clean.len() > 500 || clean.chars().any(char::is_control) {
        return Err("Geçerli bir kural metni yaz.".into());
    }
    if !dir.is_dir() {
        return Err("Proje klasörü bulunamadı.".into());
    }
    let targets = rule_targets(target);
    if targets.is_empty() {
        return Err("Geçersiz kural hedefi.".into());
    }
    let mut edits = Vec::new();
    let bullet = format!("- {clean}");
    for name in targets {
        let path = dir.join(name);
        let original = read(&path).map_err(|e| format!("{name} · {e}"))?;
        if original.is_some() && path.metadata().is_ok_and(|m| m.permissions().readonly()) {
            return Err(format!("{name} salt okunur."));
        }
        let text = original.as_deref().unwrap_or_default();
        if text.lines().any(|l| l.trim().eq_ignore_ascii_case(&bullet)) {
            continue;
        }
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let mut addition = String::new();
        if !text.is_empty() && !text.ends_with('\n') {
            addition.push_str(eol);
        }
        let title = text.lines().rev().find(|line| line.starts_with('#'));
        if !matches!(title, Some("## Learned Rules" | "## Öğrenilen Kurallar")) {
            if !text.is_empty() {
                addition.push_str(eol);
            }
            addition.push_str(&format!("## Öğrenilen Kurallar{eol}{eol}"));
        }
        addition.push_str(&bullet);
        addition.push_str(eol);
        edits.push(Edit {
            name,
            path,
            original,
            addition,
        });
    }
    Ok(edits)
}

fn revision(edits: &[Edit]) -> String {
    let parts: Vec<_> = edits
        .iter()
        .map(|e| (&e.path, &e.original, &e.addition))
        .collect();
    format!("{:016x}", hash(parts))
}

pub(super) fn preview(dir: &Path, target: &str, rule: &str) -> Result<String, String> {
    let edits = prepare(dir, target, rule)?;
    let mut diff = String::new();
    for e in &edits {
        diff.push_str(&format!("+++ {}\n", e.name));
        for line in e.addition.lines() {
            diff.push_str(&format!("+ {line}\n"));
        }
    }
    Ok(format!(
        r#"{{"diff":{},"revision":{},"changed":{}}}"#,
        quote(&diff),
        quote(&revision(&edits)),
        !edits.is_empty()
    ))
}

struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Edit {
    fn stage(&self) -> io::Result<Stage> {
        let tmp = self.path.with_extension(format!(
            "hmx-{}-{:x}",
            std::process::id(),
            hash(SystemTime::now())
        ));
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        let stage = Stage(tmp);
        if let Some(original) = &self.original {
            file.write_all(original.as_bytes())?;
            file.set_permissions(self.path.metadata()?.permissions())?;
        }
        file.write_all(self.addition.as_bytes())?;
        file.sync_all()?;
        Ok(stage)
    }

    fn restore(&self) -> Result<(), String> {
        let expected = format!(
            "{}{}",
            self.original.as_deref().unwrap_or_default(),
            self.addition
        );
        if read(&self.path)?.as_ref() != Some(&expected) {
            return Err("Dosya değişti.".into());
        }
        if let Some(original) = &self.original {
            let mode = self
                .path
                .metadata()
                .map_err(|e| e.to_string())?
                .permissions();
            system::atomic(&self.path, original.as_bytes())
                .and_then(|()| fs::set_permissions(&self.path, mode))
        } else {
            fs::remove_file(&self.path)
        }
        .map_err(|e| e.to_string())
    }
}

fn publish(edits: &[Edit], stages: &[Stage]) -> Result<(), String> {
    for (i, (edit, stage)) in edits.iter().zip(stages).enumerate() {
        let commit = || {
            if read(&edit.path)? != edit.original {
                return Err("Dosya değişti. Yeniden incele.".to_owned());
            }
            fs::rename(&stage.0, &edit.path).map_err(|e| e.to_string())
        };
        if let Err(why) = commit() {
            let mut error = format!("{} yazılamadı. {why}", edit.name);
            for prior in edits[..i].iter().rev() {
                if let Err(e) = prior.restore() {
                    error.push_str(&format!(" {} geri alınamadı. {e}", prior.name));
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

pub(super) fn append(
    dir: &Path,
    target: &str,
    rule: &str,
    expected: Option<&str>,
) -> Result<Vec<String>, String> {
    let edits = prepare(dir, target, rule)?;
    if expected.is_some_and(|r| r != revision(&edits)) {
        return Err("Kural dosyaları değişti. Yeniden incele.".into());
    }
    let stages = edits
        .iter()
        .map(|e| {
            e.stage()
                .map_err(|why| format!("{} hazırlanamadı. {why}", e.name))
        })
        .collect::<Result<Vec<_>, _>>()?;
    publish(&edits, &stages)?;
    Ok(edits.into_iter().map(|e| e.name.to_owned()).collect())
}

pub fn append_learned_rule(dir: &Path, target: &str, rule: &str) -> Result<Vec<String>, String> {
    append(dir, target, rule, None)
}

// Only explicit instructions count. General prose, negative instructions and
// code examples are not evidence of a project-wide package manager choice.
fn directive(line: &str) -> Option<(&'static str, String)> {
    let line = line
        .trim()
        .trim_start_matches(['*', '-', ' '])
        .trim_end_matches(['*', '.']);
    let words = line.replace(['*', '`'], "");
    let lower = words.to_lowercase();
    let manager = if let Some((label, value)) = words.split_once([':', '=']) {
        let value = value.trim();
        if value.is_empty() || value.len() > 512 {
            return None;
        }
        match label.trim().to_lowercase().as_str() {
            "test command" | "test komutu" => return Some(("test", value.to_owned())),
            "working directory" | "çalışma dizini" => return Some(("cwd", value.to_owned())),
            "package manager" | "paket yöneticisi" => value.to_lowercase(),
            _ => return None,
        }
    } else if let Some(name) = lower
        .strip_prefix("always use ")
        .or_else(|| lower.strip_prefix("use "))
    {
        name.trim().to_owned()
    } else {
        lower
            .strip_prefix("her zaman ")
            .unwrap_or(&lower)
            .strip_suffix(" kullan")?
            .trim()
            .to_owned()
    };
    matches!(manager.as_str(), "npm" | "yarn" | "pnpm" | "bun").then_some(("manager", manager))
}

pub(super) fn compare(dir: &Path) -> Result<String, String> {
    use std::collections::BTreeMap;
    let mut fields = BTreeMap::<_, Vec<_>>::new();
    let mut checked = 0;
    for file in rule_targets("all") {
        let Some(text) = read(&dir.join(file)).map_err(|e| format!("{file} · {e}"))? else {
            continue;
        };
        checked += 1;
        let mut fence = None;
        let mut choices = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            let trim = line.trim_start();
            if let Some(marker) = fence {
                if trim.starts_with(marker) {
                    fence = None;
                }
                continue;
            }
            if let Some(marker) = ["```", "~~~"]
                .into_iter()
                .find(|marker| trim.starts_with(marker))
            {
                fence = Some(marker);
                continue;
            }
            if line.starts_with("    ") || line.len() > 1024 {
                continue;
            }
            if let Some((kind, value)) = directive(line) {
                // Multiple competing settings in one file may describe different scopes.
                let entry = choices.entry(kind).or_insert(Some((i + 1, value.clone())));
                if entry.as_ref().is_some_and(|(_, old)| old != &value) {
                    *entry = None;
                }
            }
        }
        for (kind, choice) in choices {
            if let Some((n, value)) = choice {
                fields.entry(kind).or_default().push((file, n, value));
            }
        }
    }
    let mut findings = Vec::new();
    for (kind, entries) in fields {
        if entries.iter().all(|(_, _, v)| v == &entries[0].2) {
            continue;
        }
        // Never return shell command text or paths to a remote client.
        let sources = entries
            .iter()
            .map(|(file, n, v)| {
                if kind == "manager" {
                    format!("{file}:{n} ({v})")
                } else {
                    format!("{file}:{n}")
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        findings.push(format!(
            r#"{{"kind":{},"sources":{}}}"#,
            quote(kind),
            quote(&sources)
        ));
    }
    Ok(format!(
        r#"{{"checked":{checked},"findings":[{}]}}"#,
        findings.join(",")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::fixture::Repo;

    #[test]
    fn unsupported_encoding_in_any_file_cancels_the_whole_batch() {
        let repo = Repo::new();
        repo.write("AGENTS.md", "Keep me");
        fs::write(repo.path("GEMINI.md"), [0xff, 0xfe, b'x', 0]).unwrap();
        assert!(append_learned_rule(&repo.dir, "all", "test").is_err());
        assert_eq!(repo.read("AGENTS.md"), "Keep me");
        assert!(!repo.path("CLAUDE.md").exists());
        assert_eq!(
            fs::read(repo.path("GEMINI.md")).unwrap(),
            [0xff, 0xfe, b'x', 0]
        );
        assert!(append_learned_rule(&repo.dir, "codex", "one\ntwo").is_err());
        assert!(append_learned_rule(&repo.dir, "oops", "one").is_err());
    }

    #[test]
    fn changed_target_is_not_overwritten_and_prior_target_is_restored() {
        let repo = Repo::new();
        repo.write("AGENTS.md", "Keep");
        let edits = prepare(&repo.dir, "all", "Something").unwrap();
        let stages: Vec<_> = edits.iter().map(|e| e.stage().unwrap()).collect();
        repo.write("CLAUDE.md", "Other edit");
        assert!(publish(&edits, &stages).is_err());
        assert_eq!(repo.read("AGENTS.md"), "Keep");
        assert_eq!(repo.read("CLAUDE.md"), "Other edit");
        assert!(!repo.path("GEMINI.md").exists());
        assert!(append(&repo.dir, "all", "Something", Some(&revision(&edits))).is_err());
    }

    #[test]
    fn reviewed_rules_preserve_line_endings_and_skip_duplicates() {
        let repo = Repo::new();
        repo.write("AGENTS.md", "## Learned Rules\r\n- One");
        let rev = revision(&prepare(&repo.dir, "agents", "Two").unwrap());
        append(&repo.dir, "agents", "Two", Some(&rev)).unwrap();
        assert!(
            append_learned_rule(&repo.dir, "agents", "Two")
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            repo.read("AGENTS.md"),
            "## Learned Rules\r\n- One\r\n- Two\r\n"
        );
    }

    #[test]
    fn detects_explicit_differences_with_source_lines_but_never_returns_shell_commands() {
        let repo = Repo::new();
        repo.write("AGENTS.md","## Setup\n- Use `pnpm`.\nTest command: cargo test --token=secret\nWorking directory: ui\n");
        repo.write(
            "CLAUDE.md",
            "- Her zaman npm kullan.\nTest komutu: cargo test\nÇalışma dizini: api\n",
        );
        let result = compare(&repo.dir).unwrap();
        assert!(result.contains("AGENTS.md:2 (pnpm) · CLAUDE.md:1 (npm)"));
        assert!(result.contains("AGENTS.md:3 · CLAUDE.md:2"));
        assert!(result.contains("AGENTS.md:4 · CLAUDE.md:3"));
        assert!(!result.contains("secret"));
    }

    #[test]
    fn ignores_negation_examples_and_ambiguous_scope() {
        let repo = Repo::new();
        repo.write("AGENTS.md", "Use npm\n");
        repo.write("CLAUDE.md","Never use yarn\n```md\nUse pnpm\n```\nAsla bun kullanma\nUse yarn if needed\nPaket yöneticisi: npm\n");
        repo.write("GEMINI.md", "## Web\nUse yarn\n## Native\nUse bun\n");
        assert!(compare(&repo.dir).unwrap().contains(r#""findings":[]"#));
    }

    #[cfg(unix)]
    #[test]
    fn instruction_symlinks_are_left_untouched() {
        let repo = Repo::new();
        std::os::unix::fs::symlink("a.txt", repo.path("AGENTS.md")).unwrap();
        assert!(append_learned_rule(&repo.dir, "codex", "Two").is_err());
        assert!(repo.path("AGENTS.md").is_symlink());
        assert_eq!(repo.read("a.txt"), "bir\niki\nüç\n");
    }
}
