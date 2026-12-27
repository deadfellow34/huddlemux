//! Zero-token operational engines (local + SSH parity):
//! - #4 Live Log / Crash Watcher
//! - #5 Git Hunk Parser & Single-Hunk Reverter
//! - #7 GitHub Actions CI Runs & Failed Logs
//! - #8 GitHub PR Review Comments
//! - #10 Safe Project File Browser & Read/Write (for SSH parity)
//! - #12 Docker / Services & Listening TCP Ports
//! - #16 Strictly Read-Only DB Schema & Query Inspector
use crate::{
    json::{self, Value, quote},
    model::clean,
    system,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn run_cmd(dir: &Path, bin: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    system::background(&mut cmd)
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cmd
        .output()
        .map_err(|_| format!("`{bin}` bulunamadı veya çalıştırılamadı."))?;
    if !out.status.success() {
        let err = clean(&String::from_utf8_lossy(&out.stderr));
        return Err(if err.is_empty() {
            format!("`{bin}` komutu başarısız oldu.")
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// --- #7 GitHub Actions CI ---

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CiRun {
    pub id: u64,
    pub name: String,
    pub branch: String,
    pub status: String,
    pub conclusion: String,
    pub url: String,
}

pub fn ci_runs(dir: &Path) -> Result<Vec<CiRun>, String> {
    let raw = run_cmd(
        dir,
        "gh",
        &[
            "run",
            "list",
            "--limit",
            "12",
            "--json",
            "databaseId,displayTitle,headBranch,status,conclusion,url",
        ],
    )?;
    Ok(json::parse(raw.as_bytes())
        .map(|v| {
            v.items()
                .iter()
                .filter_map(|x| {
                    Some(CiRun {
                        id: x["databaseId"].number()?,
                        name: clean(x["displayTitle"].text()),
                        branch: clean(x["headBranch"].text()),
                        status: clean(x["status"].text()),
                        conclusion: clean(x["conclusion"].text()),
                        url: clean(x["url"].text()),
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}

pub fn ci_failed_log(dir: &Path, run_id: u64) -> Result<String, String> {
    let id_s = run_id.to_string();
    let out = run_cmd(dir, "gh", &["run", "view", &id_s, "--log-failed"])?;
    Ok(tail_chars(&out, 6000))
}

pub fn encode_ci(runs: &[CiRun]) -> String {
    let rows = runs
        .iter()
        .map(|r| {
            format!(
                r#"{{"id":{},"name":{},"branch":{},"status":{},"conclusion":{},"url":{}}}"#,
                r.id,
                quote(&r.name),
                quote(&r.branch),
                quote(&r.status),
                quote(&r.conclusion),
                quote(&r.url)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"runs":[{rows}]}}"#)
}

pub fn decode_ci(v: &Value<'_>) -> Vec<CiRun> {
    v["runs"]
        .items()
        .iter()
        .take(30)
        .filter_map(|x| {
            Some(CiRun {
                id: x["id"].number()?,
                name: clean(x["name"].text()),
                branch: clean(x["branch"].text()),
                status: clean(x["status"].text()),
                conclusion: clean(x["conclusion"].text()),
                url: clean(x["url"].text()),
            })
        })
        .collect()
}

// --- #8 GitHub PR Review Comments ---

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrComment {
    pub author: String,
    pub path: String,
    pub line: u64,
    pub body: String,
}

pub fn pr_comments(dir: &Path, pr_number: u64) -> Result<Vec<PrComment>, String> {
    let endpoint = format!("repos/{{owner}}/{{repo}}/pulls/{pr_number}/comments");
    let raw = run_cmd(dir, "gh", &["api", &endpoint])?;
    Ok(json::parse(raw.as_bytes())
        .map(|v| {
            v.items()
                .iter()
                .take(40)
                .map(|x| PrComment {
                    author: clean(x["user"]["login"].text()),
                    path: clean(x["path"].text()),
                    line: x["line"]
                        .number()
                        .or_else(|| x["original_line"].number())
                        .unwrap_or(0),
                    body: clean(x["body"].text()).chars().take(600).collect(),
                })
                .filter(|c| !c.body.is_empty())
                .collect()
        })
        .unwrap_or_default())
}

pub fn encode_pr_comments(items: &[PrComment]) -> String {
    let rows = items
        .iter()
        .map(|c| {
            format!(
                r#"{{"author":{},"path":{},"line":{},"body":{}}}"#,
                quote(&c.author),
                quote(&c.path),
                c.line,
                quote(&c.body)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"comments":[{rows}]}}"#)
}

pub fn decode_pr_comments(v: &Value<'_>) -> Vec<PrComment> {
    v["comments"]
        .items()
        .iter()
        .take(50)
        .map(|x| PrComment {
            author: clean(x["author"].text()),
            path: clean(x["path"].text()),
            line: x["line"].number().unwrap_or(0),
            body: clean(x["body"].text()),
        })
        .filter(|c| !c.body.is_empty())
        .collect()
}

// --- #12 Docker / Services & Listening Ports ---

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceItem {
    pub name: String,
    pub kind: String,
    pub state: String,
    pub detail: String,
}

pub fn list_services(dir: &Path) -> Vec<ServiceItem> {
    let mut items = Vec::new();
    if let Ok(out) = run_cmd(
        dir,
        "docker",
        &[
            "ps",
            "-a",
            "--format",
            "{{.Names}}\t{{.State}}\t{{.Status}}\t{{.Ports}}",
        ],
    ) {
        for line in out.lines().take(30) {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 3 {
                items.push(ServiceItem {
                    name: clean(parts[0]),
                    kind: "docker".into(),
                    state: clean(parts[1]),
                    detail: clean(parts.get(3).filter(|s| !s.is_empty()).unwrap_or(&parts[2])),
                });
            }
        }
    }
    // Listening local TCP ports
    #[cfg(target_os = "macos")]
    let port_out = run_cmd(dir, "lsof", &["-nP", "-iTCP", "-sTCP:LISTEN"]);
    #[cfg(target_os = "linux")]
    let port_out = run_cmd(dir, "ss", &["-tlnp"]);
    #[cfg(windows)]
    let port_out = run_cmd(dir, "netstat", &["-ano", "-p", "TCP"]);
    if let Ok(out) = port_out {
        let mut seen = Vec::new();
        for line in out.lines().skip(1).take(60) {
            if let Some((proc_name, port)) = parse_listening_line(line)
                && !seen.contains(&port)
            {
                seen.push(port);
                items.push(ServiceItem {
                    name: format!(":{port}"),
                    kind: "port".into(),
                    state: "listening".into(),
                    detail: proc_name,
                });
            }
        }
    }
    items
}

fn parse_listening_line(line: &str) -> Option<(String, u16)> {
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 4 {
        return None;
    }
    for col in &cols {
        if let Some((_, p_str)) = col.rsplit_once(':')
            && let Ok(p) = p_str
                .trim_end_matches(|c: char| !c.is_ascii_digit())
                .parse::<u16>()
            && p >= 1024
        {
            return Some((clean(cols[0]), p));
        }
    }
    None
}

pub fn docker_action(dir: &Path, name: &str, action: &str) -> Result<String, String> {
    if !matches!(action, "start" | "stop" | "restart")
        || name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err("Geçersiz konteyner adı veya işlem.".into());
    }
    run_cmd(dir, "docker", &[action, name])
}

pub fn docker_logs(dir: &Path, name: &str) -> Result<String, String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err("Geçersiz konteyner adı.".into());
    }
    let out = run_cmd(dir, "docker", &["logs", "--tail", "80", name])?;
    Ok(tail_chars(&out, 6000))
}

pub fn encode_services(items: &[ServiceItem]) -> String {
    let rows = items
        .iter()
        .map(|s| {
            format!(
                r#"{{"name":{},"kind":{},"state":{},"detail":{}}}"#,
                quote(&s.name),
                quote(&s.kind),
                quote(&s.state),
                quote(&s.detail)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"items":[{rows}]}}"#)
}

pub fn decode_services(v: &Value<'_>) -> Vec<ServiceItem> {
    v["items"]
        .items()
        .iter()
        .take(60)
        .map(|x| ServiceItem {
            name: clean(x["name"].text()),
            kind: clean(x["kind"].text()),
            state: clean(x["state"].text()),
            detail: clean(x["detail"].text()),
        })
        .filter(|s| !s.name.is_empty())
        .collect()
}

// --- #5 Git Hunk Parser & Single-Hunk Reverter ---

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    pub file: String,
    pub header: String,
    pub preview: String,
    /// Full single-hunk unified patch ready for `git apply -R`.
    pub patch: String,
}

pub fn hunk_tree(dir: &Path) -> Result<String, String> {
    let root = crate::git::top(dir)?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    root.into_os_string()
        .into_string()
        .map_err(|_| "Geçersiz proje yolu.".into())
}

pub fn list_hunks(dir: &Path) -> Result<Vec<DiffHunk>, String> {
    let diff = run_cmd(
        dir,
        "git",
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--full-index",
            "--unified=3",
        ],
    )?;
    Ok(parse_hunks(&diff))
}

pub fn parse_hunks(diff: &str) -> Vec<DiffHunk> {
    let mut out = Vec::new();
    let mut file_header = Vec::<String>::new();
    let mut cur_file = String::new();
    let mut cur_hunk = Vec::<String>::new();
    let mut cur_head = String::new();

    let flush = |out: &mut Vec<DiffHunk>,
                 cur_file: &str,
                 file_header: &[String],
                 cur_head: &str,
                 cur_hunk: &mut Vec<String>| {
        if cur_hunk.is_empty() || cur_file.is_empty() {
            cur_hunk.clear();
            return;
        }
        let mut patch = file_header.join("\n");
        patch.push('\n');
        patch.push_str(&cur_hunk.join("\n"));
        patch.push('\n');
        let preview = cur_hunk
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        out.push(DiffHunk {
            file: cur_file.to_owned(),
            header: cur_head.to_owned(),
            preview,
            patch,
        });
        cur_hunk.clear();
    };

    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            flush(&mut out, &cur_file, &file_header, &cur_head, &mut cur_hunk);
            file_header.clear();
            file_header.push(line.to_owned());
            cur_file = line.split(" b/").nth(1).unwrap_or("").trim().to_owned();
        } else if line.starts_with("@@ ") {
            flush(&mut out, &cur_file, &file_header, &cur_head, &mut cur_hunk);
            cur_head = line.to_owned();
            cur_hunk.push(line.to_owned());
        } else if cur_hunk.is_empty() {
            if !file_header.is_empty() {
                file_header.push(line.to_owned());
            }
        } else {
            cur_hunk.push(line.to_owned());
        }
    }
    flush(&mut out, &cur_file, &file_header, &cur_head, &mut cur_hunk);
    out.truncate(60);
    out
}

pub fn revert_hunk(dir: &Path, patch: &str) -> Result<(), String> {
    if patch.trim().is_empty() || patch.len() > 256 * 1024 {
        return Err("Geçersiz yama bloğu.".into());
    }
    let root = crate::git::top(dir)?;
    if !list_hunks(&root)?.iter().any(|h| h.patch == patch) {
        return Err("Dosya değişti. Blokları yenile.".into());
    }
    let mut cmd = Command::new("git");
    system::background(&mut cmd)
        .current_dir(root)
        .args(["apply", "-R", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("git apply başlatılamadı: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(patch.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "Blok geri alınamadı: {}",
            clean(&String::from_utf8_lossy(&out.stderr))
        ));
    }
    Ok(())
}

pub fn encode_hunks(items: &[DiffHunk]) -> String {
    let rows = items
        .iter()
        .map(|h| {
            format!(
                r#"{{"file":{},"header":{},"preview":{},"patch":{}}}"#,
                quote(&h.file),
                quote(&h.header),
                quote(&h.preview),
                quote(&h.patch)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"hunks":[{rows}]}}"#)
}

pub fn decode_hunks(v: &Value<'_>) -> Vec<DiffHunk> {
    v["hunks"]
        .items()
        .iter()
        .take(60)
        .map(|x| DiffHunk {
            file: clean(x["file"].text()),
            header: clean(x["header"].text()),
            preview: x["preview"].text().to_owned(),
            patch: x["patch"].text().to_owned(),
        })
        .filter(|h| !h.file.is_empty() && !h.patch.is_empty())
        .collect()
}

// --- #4 Live Log / Crash Watcher ---

pub fn scan_log_errors(dir: &Path, source: &str) -> Result<String, String> {
    let src = source.trim();
    if src.is_empty() {
        return Err("Log dosyası yolu veya `docker:<konteyner>` yaz.".into());
    }
    let raw = if let Some(container) = src.strip_prefix("docker:") {
        docker_logs(dir, container.trim())?
    } else {
        let canon_root = dir
            .canonicalize()
            .map_err(|_| "Proje klasörü bulunamadı.")?;
        let candidate = PathBuf::from(src);
        let full = if candidate.is_absolute() {
            candidate
        } else {
            canon_root.join(&candidate)
        };
        let canon = full.canonicalize().map_err(|_| "Log dosyası bulunamadı.")?;
        if !canon.starts_with(&canon_root) || !canon.is_file() {
            return Err("Log dosyası proje klasörü içinde olmalı.".into());
        }
        let bytes = fs::read(&canon).map_err(|e| e.to_string())?;
        let start = bytes.len().saturating_sub(64 * 1024);
        String::from_utf8_lossy(&bytes[start..]).into_owned()
    };
    let lines: Vec<&str> = raw.lines().collect();
    let hit = lines.iter().rposition(|l| {
        let u = l.to_ascii_uppercase();
        u.contains("ERROR")
            || u.contains("PANIC")
            || u.contains("EXCEPTION")
            || u.contains("FATAL")
            || u.contains("TRACEBACK")
    });
    match hit {
        Some(idx) => {
            let from = idx.saturating_sub(15);
            let to = (idx + 35).min(lines.len());
            Ok(lines[from..to].join("\n"))
        }
        None => Ok(String::new()),
    }
}

// --- #16 Strictly Read-Only DB Schema & Query Inspector ---

pub fn is_readonly_sql(sql: &str) -> bool {
    let cleaned = sql.trim();
    if cleaned.is_empty() || cleaned.contains(';') && cleaned.trim_end_matches(';').contains(';') {
        return false;
    }
    let first = cleaned
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if !matches!(
        first.as_str(),
        "SELECT" | "EXPLAIN" | "PRAGMA" | "SHOW" | "WITH"
    ) {
        return false;
    }
    let upper = cleaned.to_ascii_uppercase();
    for forbidden in [
        "INSERT ",
        "UPDATE ",
        "DELETE ",
        "DROP ",
        "ALTER ",
        "CREATE ",
        "TRUNCATE ",
        "REPLACE ",
        "ATTACH ",
        "DETACH ",
        "VACUUM",
        "GRANT ",
        "REVOKE ",
    ] {
        if upper.contains(forbidden) {
            return false;
        }
    }
    true
}

pub fn db_schema(dir: &Path, target: &str) -> Result<String, String> {
    let target = target.trim();
    if target.starts_with("postgres://") || target.starts_with("postgresql://") {
        return run_cmd(dir, "psql", &[target, "-c", "\\dt+"]).map(|s| tail_chars(&s, 8000));
    }
    let path = resolve_db_file(dir, target)?;
    let p_str = path.to_string_lossy().into_owned();
    run_cmd(dir, "sqlite3", &[&p_str, ".schema"]).map(|s| tail_chars(&s, 8000))
}

pub fn db_query(dir: &Path, target: &str, sql: &str) -> Result<String, String> {
    if !is_readonly_sql(sql) {
        return Err("Yalnızca tek satırlık salt-okunur SELECT / EXPLAIN / PRAGMA / SHOW sorgularına izin verilir.".into());
    }
    let target = target.trim();
    if target.starts_with("postgres://") || target.starts_with("postgresql://") {
        return run_cmd(dir, "psql", &[target, "-c", sql]).map(|s| tail_chars(&s, 8000));
    }
    let path = resolve_db_file(dir, target)?;
    let p_str = path.to_string_lossy().into_owned();
    run_cmd(
        dir,
        "sqlite3",
        &["-readonly", "-header", "-column", &p_str, sql],
    )
    .map(|s| tail_chars(&s, 8000))
}

fn resolve_db_file(dir: &Path, target: &str) -> Result<PathBuf, String> {
    let canon_root = dir
        .canonicalize()
        .map_err(|_| "Proje klasörü bulunamadı.")?;
    if target.is_empty() {
        // Auto-detect first .sqlite / .db in project root
        if let Ok(entries) = fs::read_dir(&canon_root) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file()
                    && matches!(
                        p.extension().and_then(|x| x.to_str()),
                        Some("sqlite" | "sqlite3" | "db")
                    )
                {
                    return Ok(p);
                }
            }
        }
        return Err("Veritabanı dosyası (.sqlite / .db) veya postgres:// adresi yaz.".into());
    }
    let candidate = canon_root.join(target);
    let canon = candidate
        .canonicalize()
        .map_err(|_| "Veritabanı dosyası bulunamadı.")?;
    if !canon.starts_with(&canon_root) || !canon.is_file() {
        return Err("Veritabanı dosyası proje klasörü içinde olmalı.".into());
    }
    Ok(canon)
}

// --- #10 Safe Project File Browser & Read/Write (SSH Parity) ---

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
    if meta.len() > 256 * 1024 {
        return Err("Dosya burada göstermek için çok büyük (256 KB sınırı).".into());
    }
    let bytes = fs::read(&full).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|_| "Bu dosya metin dosyası değil.".into())
}

pub fn fs_write(dir: &Path, rel: &str, content: &str) -> Result<(), String> {
    let rel_clean = rel.trim().trim_start_matches('/');
    if rel_clean.is_empty() || rel_clean.contains("..") || content.len() > 256 * 1024 {
        return Err("Geçersiz dosya yolu veya boyut.".into());
    }
    let canon_root = dir
        .canonicalize()
        .map_err(|_| "Proje klasörü bulunamadı.")?;
    let full = canon_root.join(rel_clean);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let canon_parent = parent.canonicalize().map_err(|e| e.to_string())?;
        if !canon_parent.starts_with(&canon_root) {
            return Err("Hedef yol proje klasörü dışında.".into());
        }
    }
    system::atomic(&full, content.as_bytes()).map_err(|e| e.to_string())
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

fn tail_chars(text: &str, max: usize) -> String {
    text.chars()
        .rev()
        .take(max)
        .collect::<String>()
        .chars()
        .rev()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_strict_readonly_sql_and_parses_hunks() {
        assert!(is_readonly_sql("SELECT * FROM users LIMIT 10"));
        assert!(is_readonly_sql("PRAGMA table_info(users)"));
        assert!(!is_readonly_sql("DELETE FROM users"));
        assert!(!is_readonly_sql("SELECT 1; DROP TABLE users"));
        assert!(!is_readonly_sql(
            "WITH x AS (DELETE FROM a) SELECT * FROM x"
        ));

        let diff = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@\n-old\n+new\n@@ -10,2 +10,2 @@\n-x\n+y\n";
        let hunks = parse_hunks(diff);
        assert_eq!(hunks.len(), 2);
        assert_eq!(hunks[0].file, "src/a.rs");
        assert!(hunks[1].patch.contains("+y"));
    }

    #[test]
    fn fs_browser_blocks_parent_escape() {
        let root = std::env::temp_dir().join(format!("huddlemux-fs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs_write(&root, "notes/a.txt", "merhaba").unwrap();
        assert_eq!(fs_read(&root, "notes/a.txt").unwrap(), "merhaba");
        assert!(fs_write(&root, "../escape.txt", "bad").is_err());
        let list = fs_list(&root, "").unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].is_dir);
        let _ = fs::remove_dir_all(&root);
    }
}
