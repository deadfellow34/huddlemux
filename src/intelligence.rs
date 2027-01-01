//! Zero-token developer intelligence, Sandbox worktrees, dependency supply-chain guard,
//! orphan file detector, error-to-fix recall, build regression tracking, A/B benchmark arena,
//! cross-repo reference graft, standup generator, and OS clipboard beam (local & SSH).
use crate::{
    json::{self, Value, quote},
    system, time,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

// ─────────────────────────────────────────────────────────────────────────────
// #3 Error-to-Fix Recall (local fingerprint index, 0 LLM tokens)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorFix {
    pub id: u64,
    pub at: i64,
    pub repo: String,
    pub fingerprint: String,
    pub fix_summary: String,
    pub files: String,
}

/// Extracts a normalized error fingerprint from compiler/runtime output (strips line numbers/paths).
pub fn fingerprint_error(text: &str) -> Option<String> {
    for raw in text.lines() {
        let line = raw.trim();
        if line.len() < 8 {
            continue;
        }
        let low = line.to_lowercase();
        let is_err = low.contains("error[e")
            || low.starts_with("error:")
            || low.contains("typeerror:")
            || low.contains("referenceerror:")
            || low.contains("syntaxerror:")
            || low.contains("panicked at")
            || low.contains("cannot find ")
            || low.contains("no such file")
            || low.contains("failed:")
            || low.contains("exit code");
        if is_err {
            let norm = normalize_fp(line);
            if norm.len() >= 8 {
                return Some(norm);
            }
        }
    }
    None
}

fn normalize_fp(line: &str) -> String {
    let mut out = String::with_capacity(line.len().min(160));
    let mut prev_space = false;
    for ch in line.chars() {
        if out.len() >= 140 {
            break;
        }
        if ch.is_ascii_digit() {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch.to_ascii_lowercase());
            prev_space = false;
        }
    }
    out.trim().to_owned()
}

const ERROR_FIXES: &str = "error-fixes";

/// Only a missing file has none. One that cannot be read or is damaged is an error.
fn load_error_fixes(home: &Path) -> Result<Vec<ErrorFix>, String> {
    let list = |v: &Value<'_>| matches!(v["items"], Value::Array(_));
    let bytes = system::record(&home.join(format!("{ERROR_FIXES}.json")), list)?;
    let Some(v) = bytes.as_deref().and_then(json::parse) else {
        return Ok(Vec::new());
    };
    let all = v["items"].items().iter().filter_map(|it| {
        let fp = it["fingerprint"].text().trim().to_owned();
        if fp.is_empty() {
            return None;
        }
        Some(ErrorFix {
            id: it["id"].number().unwrap_or(0),
            at: it["at"].number().unwrap_or(0),
            repo: it["repo"].text().to_owned(),
            fingerprint: fp,
            fix_summary: it["fix_summary"].text().to_owned(),
            files: it["files"].text().to_owned(),
        })
    });
    Ok(all.collect())
}

fn save_error_fixes(home: &Path, items: &[ErrorFix]) -> Result<(), String> {
    let path = home.join(format!("{ERROR_FIXES}.json"));
    system::atomic(&path, encode_error_fixes(items).as_bytes())
        .map_err(|e| format!("Hata hafızası yazılamadı: {e}"))
}

fn record_error_fix(
    home: &Path,
    repo: &Path,
    error_text: &str,
    fix_summary: &str,
    files: &str,
) -> Result<Vec<ErrorFix>, String> {
    let fp = fingerprint_error(error_text)
        .unwrap_or_else(|| normalize_fp(error_text.lines().next().unwrap_or(error_text)));
    if fp.is_empty() || fix_summary.trim().is_empty() {
        return Err("Hata imzası ve çözüm özeti boş olamaz.".into());
    }
    system::private(home).map_err(|e| format!("Hata hafızası yazılamadı: {e}"))?;
    let _lock = system::hold(home, ERROR_FIXES)?;
    let mut items = load_error_fixes(home)?;
    let next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
    let repo_name = repo
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    items.retain(|i| i.fingerprint != fp);
    items.insert(
        0,
        ErrorFix {
            id: next_id,
            at: time::now(),
            repo: repo_name,
            fingerprint: fp,
            fix_summary: fix_summary.trim().chars().take(400).collect(),
            files: files.trim().chars().take(240).collect(),
        },
    );
    items.truncate(200);
    save_error_fixes(home, &items)?;
    Ok(items)
}

fn recall_error_fixes(home: &Path, query: &str) -> Result<Vec<ErrorFix>, String> {
    let all = load_error_fixes(home)?;
    let q = query.trim();
    if q.is_empty() {
        return Ok(all.into_iter().take(20).collect());
    }
    let fp = fingerprint_error(q).unwrap_or_else(|| normalize_fp(q));
    let tokens: Vec<&str> = fp.split_whitespace().filter(|w| w.len() >= 3).collect();
    let mut scored: Vec<(usize, ErrorFix)> = all
        .into_iter()
        .filter_map(|item| {
            let hay =
                format!("{} {} {}", item.fingerprint, item.fix_summary, item.files).to_lowercase();
            if hay.contains(&fp) {
                return Some((1000, item));
            }
            let hits = tokens.iter().filter(|t| hay.contains(**t)).count();
            (hits > 0 && hits * 2 >= tokens.len().max(1)).then_some((hits, item))
        })
        .collect();
    scored.sort_by_key(|(s, item)| (std::cmp::Reverse(*s), std::cmp::Reverse(item.at)));
    Ok(scored.into_iter().take(10).map(|(_, it)| it).collect())
}

pub fn encode_error_fixes(items: &[ErrorFix]) -> String {
    let rows: Vec<String> = items
        .iter()
        .map(|i| {
            format!(
                r#"{{"id":{},"at":{},"repo":{},"fingerprint":{},"fix_summary":{},"files":{}}}"#,
                i.id,
                i.at,
                quote(&i.repo),
                quote(&i.fingerprint),
                quote(&i.fix_summary),
                quote(&i.files)
            )
        })
        .collect();
    format!(r#"{{"items":[{}]}}"#, rows.join(","))
}

// ─────────────────────────────────────────────────────────────────────────────
// #4 Mistake-to-Rule Catcher (AGENTS.md, CLAUDE.md, GEMINI.md, or ALL)
// ─────────────────────────────────────────────────────────────────────────────

/// Detects user correction / standing-rule hints locally (0 LLM tokens).
pub fn detect_rule_hint(prompt: &str) -> Option<String> {
    let trimmed = prompt.trim();
    if trimmed.len() < 12 || trimmed.len() > 320 {
        return None;
    }
    let low = trimmed.to_lowercase();
    let triggers = [
        "bir daha ",
        "asla ",
        "her zaman ",
        "kullanma",
        "sakın ",
        "hep ",
        "never ",
        "always ",
        "don't use ",
        "do not use ",
        "stop using ",
    ];
    if triggers.iter().any(|t| low.contains(t)) {
        let first = trimmed.lines().next().unwrap_or(trimmed).trim();
        return Some(first.chars().take(180).collect());
    }
    None
}

pub mod bench;
mod packages;
mod rules;
pub use rules::{append_learned_rule, rule_targets};

mod sandbox;
pub use sandbox::{
    SandboxInfo, sandbox_apply, sandbox_create, sandbox_diff, sandbox_list, sandbox_remove,
};

fn run_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = crate::git::command(dir);
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    system::background(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| format!("git çalıştırılamadı: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            "git komutu başarısız oldu.".into()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn encode_sandboxes(items: &[SandboxInfo]) -> String {
    let rows: Vec<String> = items
        .iter()
        .map(|s| {
            format!(
                r#"{{"name":{},"path":{},"branch":{},"changed_files":{}}}"#,
                quote(&s.name),
                quote(&s.path),
                quote(&s.branch),
                s.changed_files
            )
        })
        .collect();
    format!(r#"{{"sandboxes":[{}]}}"#, rows.join(","))
}

// ─────────────────────────────────────────────────────────────────────────────
// #6 Dependency & Supply-Chain Diff Guard (0 LLM tokens)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct DepWarning {
    pub file: String,
    pub package: String,
    pub severity: String,
    pub reason: String,
}

const POPULAR_PKGS: &[&str] = &[
    "serde",
    "tokio",
    "reqwest",
    "clap",
    "anyhow",
    "thiserror",
    "rand",
    "chrono",
    "regex",
    "react",
    "next",
    "express",
    "lodash",
    "axios",
    "typescript",
    "vite",
    "eslint",
    "zod",
    "requests",
    "numpy",
    "pandas",
    "fastapi",
    "pydantic",
    "pytest",
    "django",
    "flask",
];

fn edit_distance_1(a: &str, b: &str) -> bool {
    if a == b || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j, mut diffs) = (0, 0, 0);
    while i < ab.len() && j < bb.len() {
        if ab[i] == bb[j] {
            i += 1;
            j += 1;
        } else {
            diffs += 1;
            if diffs > 1 {
                return false;
            }
            if ab.len() > bb.len() {
                i += 1;
            } else if bb.len() > ab.len() {
                j += 1;
            } else {
                i += 1;
                j += 1;
            }
        }
    }
    diffs + (ab.len() - i) + (bb.len() - j) == 1
}

/// A file that names the packages of a project.
fn names_packages(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(
        name,
        "Cargo.toml" | "package.json" | "pyproject.toml" | "go.mod"
    ) || name.starts_with("requirements") && name.ends_with(".txt")
}

pub fn scan_dependency_diff(dir: &Path) -> Result<Vec<DepWarning>, String> {
    // Git takes paths here as they stand, without any patterns.
    let changed = run_git(dir, &["diff", "--name-only", "--relative", "-z", "HEAD"])?;
    let mut warnings: Vec<DepWarning> = Vec::new();
    for file in changed.split('\0').filter(|f| names_packages(f)) {
        let name = file.rsplit('/').next().unwrap_or(file);
        // A file that is new has no old side, and one that is gone names nothing any more.
        let old = run_git(dir, &["show", &format!("HEAD:./{file}")]).unwrap_or_default();
        let new = match fs::read_to_string(dir.join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{file} okunamadı: {e}"));
            }
            text => text.unwrap_or_default(),
        };
        let before = packages::named(name, &old).unwrap_or_default();
        let now = packages::named(name, &new).ok_or_else(|| format!("{file} okunamadı."))?;
        for package in now {
            let mut same = before.iter().filter(|old| old.name == package.name);
            if same.clone().any(|old| old.says == package.says) {
                continue;
            }
            let known = package.instead || same.next().is_some();
            let Some((severity, reason)) = doubt(&package, known) else {
                continue;
            };
            let told =
                |w: &DepWarning| w.file == file && w.package == package.name && w.reason == reason;
            if !warnings.iter().any(told) {
                warnings.push(DepWarning {
                    file: file.to_owned(),
                    package: package.name,
                    severity: severity.into(),
                    reason,
                });
            }
        }
    }
    warnings.truncate(40);
    Ok(warnings)
}

/// What there is to say of a package whose line is new or has changed. One that was `known`
/// before is not told again only because its version is another one.
fn doubt(package: &packages::Package, known: bool) -> Option<(&'static str, String)> {
    let low = package.says.to_lowercase();
    if low.contains("git =") || low.contains("git+http") || low.contains("http://") {
        let why = "Doğrudan bir adresten kuruluyor, içeriği sonradan değişebilir";
        return Some(("high", why.into()));
    }
    if low.contains("\"*\"") || low.contains("\"latest\"") {
        return Some((
            "med",
            "Sürümü sabit değil, her kurulumda değişebilir".into(),
        ));
    }
    let like = POPULAR_PKGS
        .iter()
        .find(|p| edit_distance_1(&package.name, p));
    if let Some(like) = like {
        let why = format!("Adı {like} paketine çok benziyor, yanlış veya sahte olabilir");
        return Some(("high", why));
    }
    (!known).then(|| ("info", "Yeni eklendi".into()))
}

pub fn encode_dep_warnings(items: &[DepWarning]) -> String {
    let rows: Vec<String> = items
        .iter()
        .map(|w| {
            format!(
                r#"{{"file":{},"package":{},"severity":{},"reason":{}}}"#,
                quote(&w.file),
                quote(&w.package),
                quote(&w.severity),
                quote(&w.reason)
            )
        })
        .collect();
    format!(r#"{{"warnings":[{}]}}"#, rows.join(","))
}

// ─────────────────────────────────────────────────────────────────────────────
// #9 Orphan & Leftover File Detector (0 LLM tokens)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct OrphanFile {
    pub path: String,
    pub bytes: u64,
    pub reason: String,
}

pub fn scan_orphans(dir: &Path) -> Vec<OrphanFile> {
    let status =
        run_git(dir, &["ls-files", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
    let mut out = Vec::new();
    for rel in status.split('\0') {
        if rel.is_empty() || rel.starts_with(".huddlemux-sandbox") {
            continue;
        }
        let full = dir.join(rel);
        let Ok(meta) = fs::symlink_metadata(&full) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let low = rel.to_lowercase();
        let file_name = full
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let reason = if meta.len() == 0 {
            Some("Boş dosya")
        } else if file_name.starts_with("tmp_")
            || file_name.starts_with("temp_")
            || low.ends_with(".tmp")
            || low.ends_with(".bak")
            || low.ends_with(".orig")
            || low.ends_with(".swp")
            || file_name == "debug.log"
            || file_name == "test.log"
        {
            Some("Geçici dosya")
        } else {
            None
        };
        if let Some(reason) = reason {
            out.push(OrphanFile {
                path: rel.to_owned(),
                bytes: meta.len(),
                reason: reason.to_owned(),
            });
        }
    }
    out.truncate(50);
    out
}

fn orphan_revision(dir: &Path, rel: &str) -> Result<String, String> {
    if !Path::new(rel)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
        || !scan_orphans(dir).iter().any(|o| o.path == rel)
    {
        return Err("Dosya artık temizlenecekler listesinde yok.".into());
    }
    let path = dir.join(rel);
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    let canon = path.canonicalize().map_err(|e| e.to_string())?;
    if !meta.is_file() || !canon.starts_with(dir.canonicalize().map_err(|e| e.to_string())?) {
        return Err("Geçersiz dosya yolu.".into());
    }
    let changed = meta.modified().map_err(|e| e.to_string())?;
    Ok(format!(
        "{:016x}",
        crate::cache::hash((canon, meta.len(), changed))
    ))
}

pub fn remove_orphan(dir: &Path, rel: &str) -> Result<String, String> {
    let revision = orphan_revision(dir, rel)?;
    remove_reviewed_orphan(dir, rel, &revision)
}

fn remove_reviewed_orphan(dir: &Path, rel: &str, revision: &str) -> Result<String, String> {
    if revision != orphan_revision(dir, rel)? {
        return Err("Dosya değişti. Yeniden incele.".into());
    }
    fs::remove_file(dir.join(rel)).map_err(|e| format!("Silinemedi: {e}"))?;
    Ok(format!("{rel} temizlendi."))
}

pub fn encode_orphans(items: &[OrphanFile]) -> String {
    let rows: Vec<String> = items
        .iter()
        .map(|o| {
            format!(
                r#"{{"path":{},"bytes":{},"reason":{}}}"#,
                quote(&o.path),
                o.bytes,
                quote(&o.reason)
            )
        })
        .collect();
    format!(r#"{{"orphans":[{}]}}"#, rows.join(","))
}

// ─────────────────────────────────────────────────────────────────────────────
// #10 Build / Test Speed & Size Regression Tracker (0 LLM tokens)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct BuildSample {
    pub at: i64,
    pub command: String,
    pub duration_ms: u64,
    pub ok: bool,
}

/// How long the commands of all projects took, each with its folder, the newest first.
fn all_build_samples(home: &Path) -> Result<Vec<(String, BuildSample)>, String> {
    let list = |v: &Value<'_>| matches!(v["samples"], Value::Array(_));
    let bytes = system::record(&home.join("build-metrics.json"), list)?;
    let Some(v) = bytes.as_deref().and_then(json::parse) else {
        return Ok(Vec::new());
    };
    let sample = |it: &Value<'_>| BuildSample {
        at: it["at"].number().unwrap_or(0),
        command: it["command"].text().to_owned(),
        duration_ms: it["duration_ms"].number().unwrap_or(0),
        ok: it["ok"].yes(),
    };
    let all = v["samples"].items().iter();
    Ok(all
        .map(|it| (it["dir"].text().to_owned(), sample(it)))
        .collect())
}

fn load_build_samples(home: &Path, dir: &Path) -> Result<Vec<BuildSample>, String> {
    let key = dir.to_string_lossy();
    let all = all_build_samples(home)?.into_iter();
    Ok(all.filter(|(d, _)| *d == key).map(|(_, s)| s).collect())
}

pub fn record_build_sample(
    dir: &Path,
    command: &str,
    duration_ms: u64,
    ok: bool,
) -> Result<(), String> {
    record_build_sample_in(&system::own()?, dir, command, duration_ms, ok)
}

fn record_build_sample_in(
    home: &Path,
    dir: &Path,
    command: &str,
    duration_ms: u64,
    ok: bool,
) -> Result<(), String> {
    system::private(home).map_err(|e| e.to_string())?;
    let _guard = system::lock(&home.join("build-metrics.lock"), true)?;
    let mut rows = all_build_samples(home)?;
    let sample = BuildSample {
        at: time::now(),
        command: command.chars().take(120).collect(),
        duration_ms,
        ok,
    };
    rows.insert(0, (dir.to_string_lossy().into_owned(), sample));
    rows.truncate(200);
    let encoded: Vec<String> = rows
        .iter()
        .map(|(d, s)| {
            format!(
                r#"{{"dir":{},"at":{},"command":{},"duration_ms":{},"ok":{}}}"#,
                quote(d),
                s.at,
                quote(&s.command),
                s.duration_ms,
                s.ok
            )
        })
        .collect();
    let data = format!(r#"{{"samples":[{}]}}"#, encoded.join(","));
    system::atomic(&home.join("build-metrics.json"), data.as_bytes()).map_err(|e| e.to_string())
}

pub fn build_regression_note(samples: &[BuildSample]) -> Option<String> {
    let (last, before) = samples.split_first()?;
    // Another command says nothing about this one, and one that failed ended early.
    let same = |s: &&BuildSample| s.ok && s.command == last.command;
    let mut prev: Vec<u64> = before
        .iter()
        .filter(same)
        .take(10)
        .map(|s| s.duration_ms)
        .collect();
    if !last.ok || prev.len() < 2 {
        return None;
    }
    let latest = last.duration_ms;
    prev.sort_unstable();
    let median = prev[prev.len() / 2].max(1);
    if latest > median * 14 / 10 && latest.saturating_sub(median) >= 500 {
        let pct = ((latest - median) * 100) / median;
        return Some(format!(
            "Son test öncekilerden %{pct} daha yavaştı ({:.1} sn → {:.1} sn).",
            median as f64 / 1000.0,
            latest as f64 / 1000.0
        ));
    }
    None
}

pub fn encode_build_samples(samples: &[BuildSample]) -> String {
    let note = build_regression_note(samples).unwrap_or_default();
    let rows: Vec<String> = samples
        .iter()
        .take(20)
        .map(|s| {
            format!(
                r#"{{"at":{},"command":{},"duration_ms":{},"ok":{}}}"#,
                s.at,
                quote(&s.command),
                s.duration_ms,
                s.ok
            )
        })
        .collect();
    format!(
        r#"{{"note":{},"samples":[{}]}}"#,
        quote(&note),
        rows.join(",")
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// #13 Cross-Repo Reference Graft (read-only compact snippet, 0 LLM tokens)
// ─────────────────────────────────────────────────────────────────────────────

pub fn graft_reference(target_path: &str, max_lines: usize) -> Result<String, String> {
    let trimmed = target_path.trim();
    if trimmed.is_empty() {
        return Err("Kaynak dosya veya klasör yolu gir.".into());
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() || !path.exists() {
        return Err("Geçerli, var olan tam bir yol gir.".into());
    }
    if path.is_file() {
        let raw = fs::read_to_string(&path).map_err(|e| format!("Dosya okunamadı: {e}"))?;
        let cap = max_lines.clamp(10, 200);
        let lines: Vec<&str> = raw.lines().take(cap).collect();
        let truncated = raw.lines().count() > cap;
        let mut out = format!("// Referans: {}\n{}", path.display(), lines.join("\n"));
        if truncated {
            out.push_str("\n// ... (kısaltıldı)");
        }
        return Ok(out);
    }
    if path.is_dir() {
        let mut names = Vec::new();
        if let Ok(entries) = fs::read_dir(&path) {
            for e in entries.flatten().take(40) {
                let n = e.file_name().to_string_lossy().into_owned();
                if !n.starts_with('.') && n != "target" && n != "node_modules" {
                    let suffix = if e.file_type().is_ok_and(|t| t.is_dir()) {
                        "/"
                    } else {
                        ""
                    };
                    names.push(format!("- {n}{suffix}"));
                }
            }
        }
        names.sort();
        return Ok(format!(
            "### Referans klasör: {}\n{}",
            path.display(),
            names.join("\n")
        ));
    }
    Err("Yol okunamadı.".into())
}

// ─────────────────────────────────────────────────────────────────────────────
// #15 Zero-Token Standup & Visual Changelog Generator
// ─────────────────────────────────────────────────────────────────────────────

/// `2 files changed, 3 insertions(+), 1 deletion(-)` in our words.
fn stat_words(stat: &str) -> String {
    let count = |word: &str| {
        let part = stat.split(',').find(|part| part.contains(word))?;
        part.split_whitespace().next()?.parse::<u64>().ok()
    };
    let files = count("file").unwrap_or(0);
    let (more, less) = (count("insertion"), count("deletion"));
    let lines = format!("+{} −{}", more.unwrap_or(0), less.unwrap_or(0));
    format!("{files} dosyada değişiklik var ({lines})")
}
#[test]
fn the_figures_of_git_are_told_in_our_words() {
    let told = stat_words(" 2 files changed, 3 insertions(+), 1 deletion(-)");
    assert_eq!(told, "2 dosyada değişiklik var (+3 −1)");
    assert_eq!(
        stat_words(" 1 file changed"),
        "1 dosyada değişiklik var (+0 −0)"
    );
}

pub fn generate_standup(dir: &Path, hours: u32) -> Result<String, String> {
    let hours = hours.clamp(1, 24 * 30);
    let since = format!("{hours} hours ago");
    let branch = run_git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|_| "main".into());
    let log = run_git(
        dir,
        &[
            "log",
            &format!("--since={since}"),
            "--pretty=format:- %s (%an, %ad)",
            "--date=format:%d.%m.%Y %H:%M",
            "-n",
            "30",
        ],
    )
    .unwrap_or_default();
    let stat = run_git(dir, &["diff", "--shortstat", "HEAD"]).unwrap_or_default();
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "proje".into());
    let mut md = format!("## Günlük Özet — {name} (`{branch}`, son {hours} sa)\n\n");
    if log.trim().is_empty() {
        md.push_str("- Bu aralıkta commit yok.\n");
    } else {
        md.push_str("### Commit’ler\n");
        md.push_str(log.trim());
        md.push('\n');
    }
    if !stat.trim().is_empty() {
        md.push_str(&format!("\n### Commit’lenmemiş\n- {}\n", stat_words(&stat)));
    }
    Ok(md)
}

// ─────────────────────────────────────────────────────────────────────────────
// #16 OS Clipboard Beam (macOS / Linux / Windows — 0 LLM tokens)
// ─────────────────────────────────────────────────────────────────────────────

/// A program of the clipboard. Those of a Mac read and write UTF-8 only when the language says
/// so, and a host that was started over SSH has none.
fn clipboard(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    if cfg!(target_os = "macos") {
        cmd.env("LC_ALL", "en_US.UTF-8");
    }
    cmd
}
pub fn clipboard_read() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    let attempts: &[(&str, &[&str])] = &[("pbpaste", &[])];
    #[cfg(target_os = "windows")]
    let attempts: &[(&str, &[&str])] =
        &[("powershell", &["-NoProfile", "-Command", "Get-Clipboard"])];
    #[cfg(all(unix, not(target_os = "macos")))]
    let attempts: &[(&str, &[&str])] = &[
        ("wl-paste", &["-n"]),
        ("xclip", &["-selection", "clipboard", "-o"]),
        ("xsel", &["--clipboard", "--output"]),
    ];
    for (bin, args) in attempts {
        let mut cmd = clipboard(bin);
        cmd.args(*args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        system::background(&mut cmd);
        if let Ok(out) = cmd.output()
            && out.status.success()
        {
            return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
        }
    }
    Err("Sistem panosu okunamadı.".into())
}

/// The answer to "clip_get". It has to fit into one reply over SSH, where a control character
/// takes six letters. What does not fit is left out, and the answer says so.
fn clip_reply(text: &str) -> String {
    let mut end = text.len().min(CLIP);
    while !text.is_char_boundary(end) {
        end -= 1
    }
    let cut = end < text.len();
    format!(r#"{{"text":{},"cut":{cut}}}"#, quote(&text[..end]))
}
const CLIP: usize = 512 * 1024;

pub fn clipboard_write(text: &str) -> Result<(), String> {
    if text.len() > 128 * 1024 {
        return Err("Pano metni çok büyük (en çok 128 KB).".into());
    }
    #[cfg(target_os = "macos")]
    let attempts: &[(&str, &[&str])] = &[("pbcopy", &[])];
    #[cfg(target_os = "windows")]
    let attempts: &[(&str, &[&str])] = &[("clip", &[])];
    #[cfg(all(unix, not(target_os = "macos")))]
    let attempts: &[(&str, &[&str])] = &[
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    for (bin, args) in attempts {
        let mut cmd = clipboard(bin);
        cmd.args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        system::background(&mut cmd);
        if let Ok(mut child) = cmd.spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().is_ok_and(|s| s.success()) {
                return Ok(());
            }
        }
    }
    Err("Sistem panosuna yazılamadı.".into())
}

/// Dispatch bridge `"intel"` request on local or remote SSH host.
pub fn bridge_dispatch(dir: &Path, v: &Value<'_>, writable: bool) -> Result<String, String> {
    match v["action"].text() {
        "error_recall" => {
            let items = recall_error_fixes(&system::own()?, v["query"].text())?;
            Ok(encode_error_fixes(&items))
        }
        "error_record" if writable => {
            let (error, fix) = (v["error"].text(), v["fix"].text());
            let items = record_error_fix(&system::own()?, dir, error, fix, v["files"].text())?;
            Ok(encode_error_fixes(&items))
        }
        "rule_compare" => rules::compare(dir),
        "rule_preview" => rules::preview(dir, v["target"].text(), v["rule"].text()),
        "rule_apply_reviewed" if writable => {
            let files = rules::append(
                dir,
                v["target"].text(),
                v["rule"].text(),
                Some(v["revision"].text()),
            )?;
            let joined = files.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
            Ok(format!(r#"{{"files":[{joined}]}}"#))
        }
        "deps" => Ok(encode_dep_warnings(&scan_dependency_diff(dir)?)),
        "orphans" => Ok(encode_orphans(&scan_orphans(dir))),
        "orphan_preview" => {
            let revision = orphan_revision(dir, v["path"].text())?;
            Ok(format!(r#"{{"revision":{}}}"#, quote(&revision)))
        }
        "orphan_remove_reviewed" if writable => {
            let msg = remove_reviewed_orphan(dir, v["path"].text(), v["revision"].text())?;
            Ok(format!(r#"{{"ok":true,"message":{}}}"#, quote(&msg)))
        }
        "metrics" => load_build_samples(&system::own()?, dir).map(|all| encode_build_samples(&all)),
        "bench" if writable => {
            let rounds = v["runs"].number().unwrap_or(bench::ROUNDS);
            bench::run(dir, [v["a"].text(), v["b"].text()], rounds, None)
        }
        "graft" => {
            // The right to read a project is none for the rest of the computer.
            let place = PathBuf::from(v["path"].text().trim()).canonicalize();
            let own = dir.canonicalize().ok().zip(place.ok());
            if !writable && !own.is_some_and(|(dir, place)| place.starts_with(dir)) {
                return Err("Proje dışındaki dosyalar için yazma izni gerekir.".into());
            }
            let snippet = graft_reference(v["path"].text(), v["lines"].number().unwrap_or(80))?;
            Ok(format!(r#"{{"content":{}}}"#, quote(&snippet)))
        }
        "standup" => {
            let hours = v["hours"].number::<u32>().unwrap_or(24);
            let md = generate_standup(dir, hours)?;
            Ok(format!(r#"{{"markdown":{}}}"#, quote(&md)))
        }
        "sandbox_list" => Ok(encode_sandboxes(&sandbox::list(dir)?)),
        "sandbox_create" if writable => {
            let info = sandbox_create(dir, v["name"].text())?;
            Ok(format!(
                r#"{{"name":{},"path":{},"branch":{}}}"#,
                quote(&info.name),
                quote(&info.path),
                quote(&info.branch)
            ))
        }
        "sandbox_diff" => sandbox::preview(dir, v["name"].text()),
        "sandbox_apply_reviewed" | "sandbox_remove_reviewed" if writable => {
            let revision = Some(v["revision"].text());
            let msg = if v["action"].text() == "sandbox_apply_reviewed" {
                sandbox::apply(dir, v["name"].text(), revision)?
            } else {
                sandbox::remove(dir, v["name"].text(), revision)?
            };
            Ok(format!(r#"{{"ok":true,"message":{}}}"#, quote(&msg)))
        }
        "clip_get" => Ok(clip_reply(&clipboard_read()?)),
        "clip_set" if writable => {
            clipboard_write(v["text"].text())?;
            Ok(r#"{"ok":true}"#.into())
        }
        _ => Err("İşlem desteklenmiyor veya yazma izni kapalı.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn notes_of_two_windows_both_stay_and_a_damaged_file_is_left_alone() {
        let home = std::env::temp_dir().join(format!("huddlemux-notes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let fix = |error: &str| record_error_fix(&home, &home, error, "çözüm", "");
        thread::scope(|all| {
            for error in ["error: bir", "error: iki", "error: üç", "error: dört"] {
                all.spawn(move || fix(error).unwrap());
            }
        });
        assert_eq!(recall_error_fixes(&home, "").unwrap().len(), 4);
        let took = |ms| record_build_sample_in(&home, &home, "cargo test", ms, true);
        took(5).unwrap();
        took(7).unwrap();
        assert_eq!(load_build_samples(&home, &home).unwrap()[0].duration_ms, 7);
        let files = ["error-fixes.json", "build-metrics.json"].map(|name| home.join(name));
        for text in ["", "{", r#"{"items":1,"samples":1}"#] {
            files.iter().for_each(|file| fs::write(file, text).unwrap());
            assert!(fix("error: beş").is_err() && took(9).is_err(), "{text}");
            assert!(recall_error_fixes(&home, "").is_err());
            assert!(load_build_samples(&home, &home).is_err());
            for file in &files {
                assert_eq!(fs::read_to_string(file).unwrap(), text);
            }
        }
        let _ = fs::remove_dir_all(&home);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_clipboard_of_a_mac_keeps_its_letters_over_ssh() {
        let cmd = clipboard("pbcopy");
        let all = cmd.get_envs().find(|(name, _)| *name == "LC_ALL");
        let all = all.and_then(|(_, value)| value);
        assert_eq!(all, Some("en_US.UTF-8".as_ref()));
    }

    #[test]
    fn a_long_clipboard_comes_whole_or_says_that_it_was_cut() {
        let sent = |text: &str| {
            let reply = clip_reply(text);
            assert!(reply.len() < crate::remote::bridge::MAX_FRAME - 1024);
            let v = json::parse(reply.as_bytes()).unwrap();
            (v["text"].text().to_owned(), v["cut"].yes())
        };
        let long = "ş\n".repeat(60_000);
        assert!(sent(&long) == (long, false));
        // A control character takes six letters in the reply.
        let huge = "\u{1}ş".repeat(400_000);
        let (part, cut) = sent(&huge);
        assert!(cut && part.len() > 400_000 && huge.starts_with(&part));
    }

    #[test]
    fn a_reader_of_a_project_reads_nothing_beside_it() {
        let dir = std::env::temp_dir().join(format!("hm-graft-{}", std::process::id()));
        let own = dir.join("proje");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("a.rs"), "içeride").unwrap();
        fs::write(dir.join("b.rs"), "dışarıda").unwrap();
        let ask = |path: &Path, writable| {
            let v = format!(
                r#"{{"action":"graft","path":{}}}"#,
                quote(&path.to_string_lossy())
            );
            bridge_dispatch(&own, &json::parse(v.as_bytes()).unwrap(), writable)
        };
        assert!(ask(&own.join("a.rs"), false).unwrap().contains("içeride"));
        for path in [dir.join("b.rs"), own.join("../b.rs"), dir.clone()] {
            assert!(ask(&path, false).is_err(), "{path:?}");
        }
        assert!(ask(&dir.join("b.rs"), true).unwrap().contains("dışarıda"));
        fs::remove_dir_all(dir).unwrap()
    }

    #[test]
    fn fingerprint_and_rule_detection_and_typosquatting() {
        let fp = fingerprint_error("error[E0308]: mismatched types at src/app.rs:42:9").unwrap();
        assert!(fp.contains("error[e]: mismatched types"));
        assert!(detect_rule_hint("Bir daha asla unwrap kullanma").is_some());
        assert!(detect_rule_hint("Merhaba nasılsın").is_none());
        assert!(!edit_distance_1("sered", "serde"));
        assert!(edit_distance_1("serd", "serde"));
        assert!(edit_distance_1("axio", "axios"));
    }

    #[test]
    fn new_packages_of_every_kind_of_project_are_seen() {
        let repo = crate::git::fixture::Repo::new();
        repo.write("requirements.txt", "flask==3.0\n");
        repo.write("go.mod", "module a.b/c\n\nrequire (\n)\n");
        repo.write("pyproject.toml", "dependencies = [\n]\n");
        repo.commit("first");
        assert!(scan_dependency_diff(&repo.dir).unwrap().is_empty());
        repo.write(
            "requirements.txt",
            "flask==3.0\n-r other.txt\nreqests[socks]>=2 ; python_version > \"3\"\n",
        );
        repo.write(
            "go.mod",
            "module a.b/c\n\nrequire (\n\tgithub.com/x/y v1.2.0\n)\n",
        );
        repo.write(
            "pyproject.toml",
            "dependencies = [\n  \"httpx>=0.27\",\n]\n",
        );
        let found = scan_dependency_diff(&repo.dir).unwrap();
        let mut found: Vec<_> = found.iter().map(|w| (&*w.package, &*w.severity)).collect();
        found.sort_unstable();
        assert_eq!(
            found,
            [
                ("github.com/x/y", "info"),
                ("httpx", "info"),
                ("reqests", "high")
            ]
        );
        // Nothing was looked at here, and that is not the same as nothing new.
        assert!(scan_dependency_diff(Path::new("/")).is_err());
    }

    /// The packages that a change of this file brings, and how grave each one is.
    fn brings(file: &str, old: &str, new: &str) -> Vec<(String, String)> {
        let repo = crate::git::fixture::Repo::new();
        repo.write(file, old);
        repo.commit("first");
        repo.write(file, new);
        let found = scan_dependency_diff(&repo.dir).unwrap();
        found.into_iter().map(|w| (w.package, w.severity)).collect()
    }
    fn info(name: &str) -> (String, String) {
        (name.into(), "info".into())
    }

    #[test]
    fn a_new_version_of_a_crate_is_no_new_package() {
        let old = "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n[features]\ndefault = []\n\n\
                   [dependencies]\nserde = \"1.0\"\n\n[profile.release]\nlto = true\n";
        let new = "[package]\nname = \"a\"\nversion = \"0.2.0\"\nedition = \"2024\"\n\n[features]\n\
                   default = [\"x\"]\nx = []\n\n[dependencies]\nserde = \"1.1\"\n\n\
                   [profile.release]\nlto = false\nstrip = true\n";
        assert_eq!(brings("Cargo.toml", old, new), []);
        let more = "[dependencies]\nserde = \"1.0\"\nlibc.workspace = true\n\n\
                    [target.'cfg(unix)'.dependencies]\nnix = { version = \"0.29\" }\n\n\
                    [dev-dependencies.tempfile]\nversion = \"3\"\nfeatures = [\"nightly\"]\n\n\
                    [dependencies.odd]\ngit = \"https://a.b/odd\"\n\n\
                    [patch.crates-io]\nserde = { path = \"../serde\" }\nzip = { git = \"https://a.b/zip\" }\n";
        let high = |name: &str| (name.to_owned(), "high".to_owned());
        assert_eq!(
            brings("Cargo.toml", old, more),
            [
                info("libc"),
                info("nix"),
                info("tempfile"),
                high("odd"),
                high("zip")
            ]
        );
        // One that is there already and now comes from somewhere else is still told.
        let moved = old.replace("\"1.0\"", "{ git = \"https://a.b/serde\" }");
        assert_eq!(brings("Cargo.toml", old, &moved), [high("serde")]);
    }

    #[test]
    fn a_script_of_node_is_no_new_package() {
        let old = r#"{"name":"a","version":"1.0.0","scripts":{"test":"vitest"},"dependencies":{"zod":"^3.0.0"}}"#;
        let new = r#"{
  "name": "a",
  "version": "1.1.0",
  "scripts": {
    "test": "vitest",
    "build": "vite build"
  },
  "engines": { "node": ">=20" },
  "dependencies": {
    "zod": "^3.1.0"
  }
}"#;
        assert_eq!(brings("package.json", old, new), []);
        let more = new.replace("\n  }\n}", ",\n    \"@a/b\": \"1.0.0\"\n  },\n  \"devDependencies\": { \"left-pad\": \"latest\" }\n}");
        let med = ("left-pad".to_owned(), "med".to_owned());
        assert_eq!(brings("package.json", old, &more), [info("@a/b"), med]);
        let repo = crate::git::fixture::Repo::new();
        repo.write("package.json", old);
        repo.commit("first");
        repo.write("package.json", "{ \"dependencies\": {");
        let told = scan_dependency_diff(&repo.dir).unwrap_err();
        assert!(told.contains("package.json"), "{told}");
    }

    #[test]
    fn only_the_lists_of_packages_of_a_python_or_go_project_count() {
        let old = "[project]\nname = \"a\"\nversion = \"1\"\ndependencies = [\"httpx>=0.27\"]\n";
        let new = "[project]\nname = \"a\"\nversion = \"2\"\nclassifiers = [\n  \"Programming Language :: Python :: 3\",\n]\n\
                   dependencies = [\"httpx>=0.28\", \"rich[jupyter]>=13 ; python_version > '3'\"]\n\n\
                   [project.optional-dependencies]\ndev = [\n  \"mypy\",\n]\n\n\
                   [dependency-groups]\nall = [{include-group = \"dev\"}, \"nox\"]\n\n\
                   [tool.poetry.dependencies]\npython = \"^3.11\"\nattrs = \"^23\"\n\n\
                   [tool.ruff.lint]\nselect = [\n  \"E501\",\n]\n";
        let all = ["rich", "mypy", "nox", "attrs"].map(info);
        assert_eq!(brings("pyproject.toml", old, new), all);
        let old = "module a.b/c\n\ngo 1.22\n\nrequire (\n\tgithub.com/x/y v1.2.0\n)\n";
        let new = "module a.b/c\n\ngo 1.23\n\nrequire (\n\tgithub.com/x/y v1.3.0\n\tgithub.com/x/z v0.1.0 // indirect\n)\n\n\
                   exclude (\n\tgithub.com/x/old v1.0.0\n)\n";
        assert_eq!(brings("go.mod", old, new), [info("github.com/x/z")]);
    }

    #[test]
    fn only_runs_of_the_same_command_are_compared() {
        let run = |command: &str, duration_ms, ok| BuildSample {
            at: 0,
            command: command.into(),
            duration_ms,
            ok,
        };
        let quick = || run("true", 10, true);
        assert!(
            build_regression_note(&[run("make", 9000, true), quick(), quick(), quick()]).is_none()
        );
        let make = || run("make", 1000, true);
        assert!(
            build_regression_note(&[run("make", 9000, true), quick(), make(), make()]).is_some()
        );
        assert!(build_regression_note(&[run("make", 9000, false), make(), make()]).is_none());
        assert!(build_regression_note(&[make(), run("make", 5, false), make()]).is_none());
    }

    #[test]
    fn orphan_cleanup_checks_that_the_file_is_still_eligible() {
        let repo = crate::git::fixture::Repo::new();
        assert!(remove_orphan(&repo.dir, "a.txt").is_err());
        repo.write("tmp_out.txt", "first");
        let rev = orphan_revision(&repo.dir, "tmp_out.txt").unwrap();
        repo.write("tmp_out.txt", "new data");
        assert!(remove_reviewed_orphan(&repo.dir, "tmp_out.txt", &rev).is_err());
        assert_eq!(repo.read("tmp_out.txt"), "new data");
        let current = orphan_revision(&repo.dir, "tmp_out.txt").unwrap();
        repo.git(&["add", "tmp_out.txt"]);
        assert!(remove_reviewed_orphan(&repo.dir, "tmp_out.txt", &current).is_err());
        assert_eq!(repo.read("tmp_out.txt"), "new data");
    }

    #[test]
    fn appends_rule_to_multiple_instruction_files() {
        let dir = std::env::temp_dir().join(format!("hmx-intel-rules-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let files = append_learned_rule(&dir, "all", "Her zaman pnpm kullan").unwrap();
        assert_eq!(files, vec!["AGENTS.md", "CLAUDE.md", "GEMINI.md"]);
        assert!(
            fs::read_to_string(dir.join("CLAUDE.md"))
                .unwrap()
                .contains("pnpm")
        );
        assert!(
            fs::read_to_string(dir.join("GEMINI.md"))
                .unwrap()
                .contains("pnpm")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
