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

mod data;
mod files;
pub use data::{db_query, db_schema, is_readonly_sql};
pub use files::*;

fn missing(bin: &str) -> String {
    format!("`{bin}` bulunamadı veya çalıştırılamadı.")
}
fn run_cmd(dir: &Path, bin: &str, args: &[&str]) -> Result<String, String> {
    Ok(run_both(dir, bin, args, &[])?.0)
}
/// Both streams of a command that went well.
fn run_both(
    dir: &Path,
    bin: &str,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<(String, String), String> {
    let mut cmd = match bin {
        // The settings of a project can name programs that Git would run for a mere look.
        "git" => crate::git::command(dir),
        _ => Command::new(crate::discovery::tool(bin, dir)),
    };
    cmd.envs(env.iter().copied());
    system::background(&mut cmd)
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cmd.output().map_err(|_| missing(bin))?;
    if !out.status.success() {
        let err = clean(&String::from_utf8_lossy(&out.stderr));
        return Err(if err.is_empty() {
            format!("`{bin}` komutu başarısız oldu.")
        } else {
            err
        });
    }
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Ok((text(&out.stdout), text(&out.stderr)))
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Services {
    pub items: Vec<ServiceItem>,
    /// Docker is installed but gave no answer, so its containers are missing here.
    pub docker_silent: bool,
}

/// The containers, and whether Docker is there but gave no answer.
fn containers(dir: &Path, docker: &str) -> (Vec<ServiceItem>, bool) {
    let format = "{{.Names}}\t{{.State}}\t{{.Status}}\t{{.Ports}}";
    let out = match run_cmd(dir, docker, &["ps", "-a", "--format", format]) {
        Ok(out) => out,
        // Not everybody has Docker, and that is no error.
        Err(e) => return (Vec::new(), e != missing(docker)),
    };
    let mut items = Vec::new();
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
    (items, false)
}

pub fn list_services(dir: &Path) -> Services {
    let (mut items, docker_silent) = containers(dir, "docker");
    // Listening local TCP ports
    #[cfg(target_os = "macos")]
    let port_out = run_cmd(dir, "lsof", &["-nP", "-iTCP", "-sTCP:LISTEN"]);
    #[cfg(target_os = "linux")]
    let port_out = run_cmd(dir, "ss", &["-tlnp"]);
    #[cfg(windows)]
    let port_out = run_cmd(dir, "netstat", &["-ano", "-p", "TCP"]).map(|out| waiting(&out));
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
    Services {
        items,
        docker_silent,
    }
}

/// `netstat` translates its states, so the ports that wait are known by the other side: they
/// have none.
#[cfg(any(windows, test))]
fn waiting(all: &str) -> String {
    let none = |line: &&str| {
        let other = line.split_whitespace().nth(2).unwrap_or_default();
        matches!(other, "0.0.0.0:0" | "[::]:0")
    };
    let mut rows = vec!["TCP"];
    rows.extend(all.lines().filter(none));
    rows.join("\n")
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

/// A name that Docker gives. One that begins with `-` would be an option.
fn names_container(name: &str) -> bool {
    let fits = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    name.starts_with(|c: char| c.is_ascii_alphanumeric()) && name.bytes().all(fits)
}
pub fn docker_action(dir: &Path, name: &str, action: &str) -> Result<String, String> {
    if !matches!(action, "start" | "stop" | "restart") || !names_container(name) {
        return Err("Geçersiz konteyner adı veya işlem.".into());
    }
    run_cmd(dir, "docker", &[action, name])
}

pub fn docker_logs(dir: &Path, name: &str) -> Result<String, String> {
    if !names_container(name) {
        return Err("Geçersiz konteyner adı.".into());
    }
    // A program writes its errors to the other stream, which Docker hands on as it is.
    let (out, err) = run_both(dir, "docker", &["logs", "--tail", "80", name], &[])?;
    let half = if err.trim().is_empty() { 6000 } else { 3000 };
    let (out, err) = (tail_chars(&out, half), tail_chars(&err, half));
    let gap = if out.is_empty() || out.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    Ok(format!("{out}{gap}{err}"))
}

pub fn encode_services(all: &Services) -> String {
    let rows = all
        .items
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
    let silent = all.docker_silent;
    format!(r#"{{"items":[{rows}],"docker_silent":{silent}}}"#)
}

pub fn decode_services(v: &Value<'_>) -> Services {
    let items = v["items"]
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
        .collect();
    Services {
        items,
        docker_silent: v["docker_silent"].yes(),
    }
}

// --- #5 Git Hunk Parser & Single-Hunk Reverter ---

mod hunk_file;
#[cfg(test)]
mod hunk_tests;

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
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--no-relative",
            "--src-prefix=a/",
            "--dst-prefix=b/",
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

    // A line keeps its CR: without it the block would not fit the file any more. An empty one
    // is an empty line of the file, for whoever has told Git to write it without a blank.
    for line in diff.strip_suffix('\n').unwrap_or(diff).split('\n') {
        if line.starts_with("diff --git ") {
            flush(&mut out, &cur_file, &file_header, &cur_head, &mut cur_hunk);
            file_header.clear();
            file_header.push(line.to_owned());
            cur_file.clear();
        } else if line.starts_with("@@ ") {
            flush(&mut out, &cur_file, &file_header, &cur_head, &mut cur_hunk);
            cur_head = line.to_owned();
            cur_hunk.push(line.to_owned());
        } else if cur_hunk.is_empty() {
            if !file_header.is_empty() {
                if let Some(name) = hunk_file::name(line) {
                    cur_file = name;
                }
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
    let block = list_hunks(&root)?
        .into_iter()
        .find(|h| h.patch == patch)
        .ok_or("Dosya değişti. Blokları yenile.")?;
    let mut git = crate::git::command(&root);
    #[cfg(unix)]
    let access = hunk_file::Access::before(&mut git, &root, &block.file)?;
    let patch = hunk_file::content(&block.patch);
    let mut child = git
        .args(["apply", "--whitespace=nowarn", "-R", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("git apply başlatılamadı: {e}"))?;
    let sent = child
        .stdin
        .take()
        .map(|mut input| input.write_all(patch.as_bytes()))
        .transpose();
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "Blok geri alınamadı: {}",
            clean(&String::from_utf8_lossy(&out.stderr))
        ));
    }
    sent.map_err(|e| e.to_string())?;
    #[cfg(unix)]
    access.restore()?;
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
            file: hunk_file::literal(x["file"].text()).unwrap_or_default(),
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

    #[cfg(unix)]
    #[test]
    fn a_look_at_the_changes_runs_no_program_of_the_project() {
        use std::os::unix::fs::PermissionsExt;
        let r = crate::git::fixture::Repo::new();
        let spy = r.beside("casus.sh");
        std::fs::write(&spy, "#!/bin/sh\ntouch ../çalıştı\n").unwrap();
        std::fs::set_permissions(&spy, std::fs::Permissions::from_mode(0o755)).unwrap();
        r.write("a.txt", "eski\n");
        r.git(&["add", "a.txt"]);
        r.git(&["commit", "-qm", "ilk"]);
        r.git(&["config", "core.fsmonitor", "../casus.sh"]);
        r.write("a.txt", "yeni\n");
        assert_eq!(list_hunks(&r.dir).unwrap().len(), 1);
        assert!(!r.beside("çalıştı").exists());
    }

    #[test]
    fn inherited_git_environment_cannot_redirect_a_hunk() {
        const TARGET: &str = "HMUX_HUNK_TARGET_TEST";
        if let Some(root) = std::env::var_os(TARGET) {
            let root = PathBuf::from(root);
            let blocks = list_hunks(&root).unwrap();
            assert_eq!(blocks.len(), 1);
            revert_hunk(&root, &blocks[0].patch).unwrap();
            return;
        }
        let chosen = crate::git::fixture::Repo::new();
        let other = crate::git::fixture::Repo::new();
        for repo in [&chosen, &other] {
            repo.write("a.txt", "edit\n");
        }
        other.write("alt/b.txt", "another edit\n");
        let outcome = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(TARGET, &chosen.dir)
            .env("GIT_DIR", other.path(".git"))
            .env("GIT_WORK_TREE", &other.dir)
            .output()
            .unwrap();
        assert!(outcome.status.success(), "{outcome:?}");
        assert_eq!(other.read("a.txt"), "edit\n");
        assert_eq!(chosen.read("a.txt"), "bir\niki\nüç\n");
    }

    #[test]
    fn a_block_of_a_file_with_crlf_is_reverted() {
        let r = crate::git::fixture::Repo::new();
        r.git(&["config", "core.autocrlf", "false"]);
        r.write("w.txt", "bir\r\niki\r\nüç\r\n");
        r.commit("crlf");
        r.write("w.txt", "bir\r\niki!\r\nüç\r\n");
        let blocks = list_hunks(&r.dir).unwrap();
        assert_eq!(blocks.len(), 1);
        revert_hunk(&r.dir, &blocks[0].patch).unwrap();
        assert_eq!(r.read("w.txt"), "bir\r\niki\r\nüç\r\n");
    }

    #[test]
    fn docker_that_does_not_answer_is_told_apart_from_none() {
        let dir = std::env::temp_dir();
        // Git stands for a program that is there and says no to these words.
        assert_eq!(containers(&dir, "git"), (Vec::new(), true));
        assert_eq!(containers(&dir, "huddlemux-no-docker"), (Vec::new(), false));
        for docker_silent in [true, false] {
            let all = Services {
                items: Vec::new(),
                docker_silent,
            };
            let sent = encode_services(&all);
            assert_eq!(decode_services(&json::parse(sent.as_bytes()).unwrap()), all);
        }
    }

    #[test]
    fn only_ports_that_wait_are_listed_on_windows() {
        let all = "\nEtkin Bağlantılar\n\n  Proto  Yerel Adres  Yabancı Adres  Durum  PID\n\
                     TCP    0.0.0.0:3000    0.0.0.0:0    DİNLENİYOR    12\n\
                     TCP    10.0.0.2:51000  1.1.1.1:443  KURULDU       13\n\
                     TCP    [::]:8080       [::]:0       DİNLENİYOR    14\n";
        let rows = waiting(all);
        let ports: Vec<_> = rows
            .lines()
            .skip(1)
            .filter_map(parse_listening_line)
            .collect();
        let ports: Vec<_> = ports.into_iter().map(|(_, port)| port).collect();
        assert_eq!(ports, [3000, 8080]);
    }

    #[test]
    fn hunks_of_a_patch_are_told_apart() {
        let diff = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@\n-old\n+new\n@@ -10,2 +10,2 @@\n-x\n+y\n";
        let hunks = parse_hunks(diff);
        assert_eq!(hunks.len(), 2);
        assert_eq!(hunks[0].file, "src/a.rs");
        assert!(hunks[1].patch.contains("+y"));
        // Git can be told to write an empty line of the file as one without a blank.
        let bare = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,3 @@\n x\n\n-y\n+z\n";
        assert_eq!(parse_hunks(bare)[0].patch, bare);
        assert!(parse_hunks("").is_empty());
    }
}
