//! Token-saving context tools (100% opt-in, zero overhead on normal turns):
//! - #9 Semantic symbol search & exact body extraction (`@sym`)
//! - #18 `@url` / `@docs` clean Markdown fetch & local cache
//! - #20 Dynamic prompt template variable expansion (`{{branch}}`, `{{diff}}`, `{{decisions}}`, etc.)
use crate::{
    cache::hash,
    json::{Value, quote},
    model::clean,
    profile::DecisionLog,
    system, time,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MAX_FILES: usize = 600;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_EXTRACT_LINES: usize = 120;
const MAX_WEB_BYTES: usize = 12 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolHit {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub line: usize,
    pub signature: String,
}

/// Searches source files under `dir` for matching function/struct/class/trait symbols.
pub fn search_symbols(dir: &Path, query: &str, limit: usize) -> Vec<SymbolHit> {
    let q = query.trim().to_ascii_lowercase();
    let mut hits = Vec::new();
    let mut visited = 0usize;
    walk_source(dir, dir, &mut visited, &mut |rel, content| {
        if hits.len() >= limit.saturating_mul(3).max(60) {
            return;
        }
        for (idx, line) in content.lines().enumerate() {
            if let Some((kind, name)) = parse_symbol_line(line) {
                if !q.is_empty() && !name.to_ascii_lowercase().contains(&q) {
                    continue;
                }
                hits.push(SymbolHit {
                    name,
                    kind: kind.to_owned(),
                    path: rel.to_owned(),
                    line: idx + 1,
                    signature: clean(line).chars().take(120).collect(),
                });
            }
        }
    });
    hits.sort_by(|a, b| {
        let a_exact = !q.is_empty() && a.name.to_ascii_lowercase().starts_with(&q);
        let b_exact = !q.is_empty() && b.name.to_ascii_lowercase().starts_with(&q);
        b_exact
            .cmp(&a_exact)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.path.cmp(&b.path))
    });
    hits.truncate(limit.max(1));
    hits
}

/// Extracts only the targeted symbol body (up to 120 lines) instead of an entire file.
pub fn extract_symbol(dir: &Path, rel_path: &str, start_line: usize) -> Result<String, String> {
    let canon_root = dir
        .canonicalize()
        .map_err(|_| "Proje klasörü bulunamadı.")?;
    let target = canon_root.join(rel_path);
    let canon_file = target.canonicalize().map_err(|_| "Dosya bulunamadı.")?;
    if !canon_file.starts_with(&canon_root) || !canon_file.is_file() {
        return Err("Dosya proje klasörü dışında.".into());
    }
    let content = fs::read_to_string(&canon_file).map_err(|e| e.to_string())?;
    let lines: Vec<&str> = content.lines().collect();
    if start_line == 0 || start_line > lines.len() {
        return Err("Geçersiz satır numarası.".into());
    }
    let start_idx = start_line - 1;
    let first = lines[start_idx];
    let indent = first.len() - first.trim_start().len();
    let mut end_idx = start_idx;
    let mut depth: i32 = 0;
    let mut saw_brace = false;
    for (i, &l) in lines
        .iter()
        .enumerate()
        .skip(start_idx)
        .take(MAX_EXTRACT_LINES)
    {
        end_idx = i;
        for ch in l.chars() {
            if ch == '{' {
                depth += 1;
                saw_brace = true;
            } else if ch == '}' {
                depth -= 1;
            }
        }
        if saw_brace && depth <= 0 {
            break;
        }
        // Python / indentation-based block end
        if !saw_brace && i > start_idx {
            let trimmed = l.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                let cur_indent = l.len() - l.trim_start().len();
                if cur_indent <= indent {
                    end_idx = i - 1;
                    break;
                }
            }
        }
    }
    let body = lines[start_idx..=end_idx].join("\n");
    let ext = Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    Ok(format!(
        "`{rel_path}:{}-{}`\n```{ext}\n{body}\n```",
        start_idx + 1,
        end_idx + 1
    ))
}

fn parse_symbol_line(raw: &str) -> Option<(&'static str, String)> {
    let t = raw.trim();
    if t.is_empty() || t.starts_with("//") || t.starts_with('#') || t.starts_with('*') {
        return None;
    }
    let stripped = t
        .strip_prefix("pub(crate) ")
        .or_else(|| t.strip_prefix("pub(super) "))
        .or_else(|| t.strip_prefix("pub "))
        .or_else(|| t.strip_prefix("export default "))
        .or_else(|| t.strip_prefix("export "))
        .unwrap_or(t);
    let stripped = stripped.strip_prefix("async ").unwrap_or(stripped);
    for (kw, kind) in [
        ("fn ", "fn"),
        ("struct ", "struct"),
        ("enum ", "enum"),
        ("trait ", "trait"),
        ("function ", "function"),
        ("class ", "class"),
        ("interface ", "interface"),
        ("type ", "type"),
        ("def ", "def"),
        ("func ", "func"),
    ] {
        if let Some(rest) = stripped.strip_prefix(kw) {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if name.len() >= 2 {
                return Some((kind, name));
            }
        }
    }
    None
}

fn walk_source(root: &Path, cur: &Path, visited: &mut usize, cb: &mut impl FnMut(&str, &str)) {
    if *visited >= MAX_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        if *visited >= MAX_FILES {
            return;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.')
            || matches!(
                name.as_str(),
                "target" | "node_modules" | "dist" | "build" | "vendor" | "__pycache__" | ".git"
            )
        {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk_source(root, &path, visited, cb);
        } else if meta.is_file() && meta.len() <= MAX_FILE_BYTES && is_source_ext(&path) {
            *visited += 1;
            if let Ok(content) = fs::read_to_string(&path)
                && let Ok(rel) = path.strip_prefix(root)
            {
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                cb(&rel_s, &content);
            }
        }
    }
}

fn is_source_ext(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some(
            "rs" | "ts"
                | "tsx"
                | "js"
                | "jsx"
                | "py"
                | "go"
                | "java"
                | "kt"
                | "swift"
                | "c"
                | "cpp"
                | "h"
                | "hpp"
                | "cs"
                | "rb"
                | "php"
        )
    )
}

pub fn encode_symbols(items: &[SymbolHit]) -> String {
    let rows = items
        .iter()
        .map(|s| {
            format!(
                r#"{{"name":{},"kind":{},"path":{},"line":{},"signature":{}}}"#,
                quote(&s.name),
                quote(&s.kind),
                quote(&s.path),
                s.line,
                quote(&s.signature)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"items":[{rows}]}}"#)
}

pub fn decode_symbols(v: &Value<'_>) -> Vec<SymbolHit> {
    v["items"]
        .items()
        .iter()
        .take(100)
        .filter_map(|x| {
            let name = clean(x["name"].text());
            let path = clean(x["path"].text());
            (!name.is_empty() && !path.is_empty()).then(|| SymbolHit {
                name,
                kind: clean(x["kind"].text()),
                path,
                line: x["line"].number::<usize>().unwrap_or(1),
                signature: clean(x["signature"].text()),
            })
        })
        .collect()
}

/// #18 Fetches an HTTPS URL, strips HTML/scripts/styles into clean compact text, and caches it.
pub fn fetch_web_doc(url: &str) -> Result<String, String> {
    let url = url.trim();
    if !url.starts_with("https://") || url.len() > 1024 || url.chars().any(char::is_whitespace) {
        return Err("Geçerli bir https:// adresi yaz.".into());
    }
    let cache_file = web_cache_path(url);
    if let Some(ref p) = cache_file
        && let Ok(cached) = fs::read_to_string(p)
        && !cached.is_empty()
    {
        return Ok(cached);
    }
    if cfg!(test) {
        return Ok(format!("# Cached test doc\nSource: {url}"));
    }
    let mut cmd = Command::new("curl");
    system::background(&mut cmd)
        .args(["-fsSL", "--max-time", "10", "--max-filesize", "524288", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cmd.output().map_err(|e| format!("Sayfa alınamadı: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Sayfa indirilemedi: {}",
            clean(&String::from_utf8_lossy(&out.stderr))
        ));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let cleaned = html_to_clean_text(&raw);
    let body: String = cleaned.chars().take(MAX_WEB_BYTES).collect();
    let doc = format!("Kaynak: {url}\n\n{body}");
    if let Some(ref p) = cache_file
        && let Some(parent) = p.parent()
    {
        let _ = system::private(parent);
        let _ = system::atomic(p, doc.as_bytes());
    }
    Ok(doc)
}

fn web_cache_path(url: &str) -> Option<PathBuf> {
    Some(
        system::own()
            .ok()?
            .join("web-cache")
            .join(format!("{:016x}.md", hash(url))),
    )
}

/// Strips `<script>`, `<style>`, HTML tags, and collapses whitespace into lean text.
pub fn html_to_clean_text(html: &str) -> String {
    let mut s = html.to_owned();
    for tag in ["script", "style", "noscript", "svg"] {
        loop {
            let low = s.to_ascii_lowercase();
            let open = format!("<{tag}");
            let close = format!("</{tag}>");
            let Some(a) = low.find(&open) else { break };
            let Some(b) = low[a..].find(&close) else {
                s.truncate(a);
                break;
            };
            s.replace_range(a..a + b + close.len(), " ");
        }
    }
    let mut text = String::with_capacity(s.len().min(MAX_WEB_BYTES * 2));
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    let decoded = text
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    let mut out_lines = Vec::new();
    for line in decoded.lines() {
        let collapsed: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            out_lines.push(collapsed);
        }
    }
    out_lines.join("\n")
}

/// #20 Expands dynamic variables (`{{branch}}`, `{{diff}}`, `{{decisions}}`, `{{date}}`, `{{cwd}}`, `{{file}}`)
/// ONLY when present in an explicitly chosen prompt template.
pub fn expand_template(template: &str, dir: &Path, active_file: Option<&str>) -> String {
    if !template.contains("{{") {
        return template.to_owned();
    }
    let mut out = template.to_owned();
    if out.contains("{{date}}") {
        out = out.replace("{{date}}", &time::calendar(time::now()));
    }
    if out.contains("{{cwd}}") {
        out = out.replace("{{cwd}}", &dir.display().to_string());
    }
    if out.contains("{{file}}") {
        out = out.replace("{{file}}", active_file.unwrap_or(""));
    }
    if out.contains("{{branch}}") {
        let br = git_quick(dir, &["rev-parse", "--abbrev-ref", "HEAD"]);
        out = out.replace("{{branch}}", br.trim());
    }
    if out.contains("{{diff}}") {
        let diff = git_quick(dir, &["diff", "--stat"]);
        let clipped: String = diff.chars().take(4000).collect();
        out = out.replace("{{diff}}", clipped.trim());
    }
    if out.contains("{{decisions}}") {
        let log = DecisionLog::load(dir);
        let joined = log
            .items
            .iter()
            .rev()
            .take(8)
            .map(|d| format!("- {}", d.text))
            .collect::<Vec<_>>()
            .join("\n");
        out = out.replace("{{decisions}}", &joined);
    }
    out
}

fn git_quick(dir: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    system::background(&mut cmd)
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd.output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_extracts_rust_symbol_without_whole_file() {
        let root = std::env::temp_dir().join(format!("huddlemux-sym-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("lib.rs"),
            "pub fn helper(a: i32) -> i32 {\n    a + 1\n}\n\npub fn other() {\n    println!(\"hi\");\n}\n",
        )
        .unwrap();
        let hits = search_symbols(&root, "helper", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "helper");
        let extracted = extract_symbol(&root, &hits[0].path, hits[0].line).unwrap();
        assert!(extracted.contains("a + 1"));
        assert!(!extracted.contains("other"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn strips_html_and_expands_template_vars() {
        let clean_txt = html_to_clean_text(
            "<html><script>bad()</script><body><h1>Title</h1><p>Hello &amp; world</p></body></html>",
        );
        assert!(clean_txt.contains("Title") && clean_txt.contains("Hello & world"));
        assert!(!clean_txt.contains("bad()"));
        let expanded =
            expand_template("Dir={{cwd}} File={{file}}", Path::new("/tmp"), Some("a.rs"));
        assert_eq!(expanded, "Dir=/tmp File=a.rs");
    }
}
