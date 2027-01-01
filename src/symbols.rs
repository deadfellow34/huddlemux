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

/// A project with more files than that, or one that takes longer, is only searched in part, and
/// the answer says so.
const MAX_FILES: usize = 20_000;
const MAX_SEARCH: std::time::Duration = std::time::Duration::from_secs(8);
/// So many are looked at before the best ones are taken.
const MAX_HITS: usize = 4000;
/// How long a page that was fetched is used again.
const WEB_FRESH: std::time::Duration = std::time::Duration::from_secs(3600);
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

/// What a search has found. It is `cut` when a part of the project was not looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<SymbolHit>,
    pub cut: bool,
}

/// Searches source files under `dir` for matching function/struct/class/trait symbols.
pub fn search_symbols(dir: &Path, query: &str, limit: usize) -> Found {
    let q = query.trim().to_ascii_lowercase();
    let mut hits = Vec::new();
    let mut walk = Walk {
        root: dir,
        left: MAX_FILES,
        until: std::time::Instant::now() + MAX_SEARCH,
        cut: false,
    };
    walk.source(dir, &mut |rel, content| {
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
        hits.len() < MAX_HITS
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
    Found {
        hits,
        cut: walk.cut,
    }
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
    // Open round and square brackets of a head that goes over several lines.
    let mut open: i32 = 0;
    for (i, &l) in lines
        .iter()
        .enumerate()
        .skip(start_idx)
        .take(MAX_EXTRACT_LINES)
    {
        end_idx = i;
        let inside = open > 0;
        for ch in l.chars() {
            match ch {
                '{' => {
                    depth += 1;
                    saw_brace = true;
                }
                '}' => depth -= 1,
                // In the body they can stand in a text, one without the other.
                '(' | '[' if depth <= 0 => open += 1,
                ')' | ']' if depth <= 0 => open -= 1,
                _ => {}
            }
        }
        if saw_brace && depth <= 0 && open <= 0 {
            break;
        }
        // Python / indentation-based block end
        if !saw_brace && i > start_idx {
            let trimmed = l.trim();
            // The head goes on: `where`, a result on its own line, or the end of its arguments.
            let goes_on = inside
                || ["where", "{", "->", ")", "]", ":", "=", "|"]
                    .iter()
                    .any(|begin| trimmed.starts_with(begin));
            if !trimmed.is_empty() && !trimmed.starts_with('#') && !goes_on {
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

struct Walk<'a> {
    root: &'a Path,
    left: usize,
    until: std::time::Instant,
    cut: bool,
}
impl Walk<'_> {
    /// `each` says whether it wants more. False: the walk is over.
    fn source(&mut self, dir: &Path, each: &mut impl FnMut(&str, &str) -> bool) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return true;
        };
        let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        paths.into_iter().all(|path| self.entry(&path, each))
    }
    fn entry(&mut self, path: &Path, each: &mut impl FnMut(&str, &str) -> bool) -> bool {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let built = [
            "target",
            "node_modules",
            "dist",
            "build",
            "vendor",
            "__pycache__",
        ];
        if name.starts_with('.') || built.contains(&&*name) {
            return true;
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            return true;
        };
        if meta.is_dir() {
            return self.source(path, each);
        }
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES || !is_source_ext(path) {
            return true;
        }
        if self.left == 0 || std::time::Instant::now() >= self.until {
            self.cut = true;
            return false;
        }
        self.left -= 1;
        let more = match (fs::read_to_string(path), path.strip_prefix(self.root)) {
            (Ok(text), Ok(rel)) => each(&rel.to_string_lossy().replace('\\', "/"), &text),
            _ => true,
        };
        self.cut |= !more;
        more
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

pub fn encode_symbols(found: &Found) -> String {
    let items = &found.hits;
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
    format!(r#"{{"cut":{},"items":[{rows}]}}"#, found.cut)
}

pub fn decode_symbols(v: &Value<'_>) -> Found {
    let hits = v["items"]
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
        .collect();
    Found {
        hits,
        cut: v["cut"].yes(),
    }
}

/// #18 Fetches an HTTPS URL, strips HTML/scripts/styles into clean compact text, and caches it.
pub fn fetch_web_doc(url: &str) -> Result<String, String> {
    let url = url.trim();
    if !url.starts_with("https://") || url.len() > 1024 || url.chars().any(char::is_whitespace) {
        return Err("Geçerli bir https:// adresi yaz.".into());
    }
    let cache_file = web_cache_path(url);
    if let Some(ref p) = cache_file
        && fresh(p)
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
    let doc = web_doc(url, &String::from_utf8_lossy(&out.stdout));
    if let Some(ref p) = cache_file
        && let Some(parent) = p.parent()
    {
        let _ = system::private(parent);
        let _ = system::atomic(p, doc.as_bytes());
    }
    Ok(doc)
}

/// What of a page goes into the chat. The assistant reads there as well that it was cut.
fn web_doc(url: &str, html: &str) -> String {
    let cleaned = html_to_clean_text(html);
    let body: String = cleaned.chars().take(MAX_WEB_BYTES).collect();
    let cut = if body.len() < cleaned.len() {
        crate::lang::pick(
            "\n\n[Sayfa burada kesildi. Devamı bu metinde yok.]",
            "\n\n[The page was cut here. The rest is not in this text.]",
        )
    } else {
        ""
    };
    format!("Kaynak: {url}\n\n{body}{cut}")
}

fn fresh(file: &Path) -> bool {
    let changed = fs::metadata(file).and_then(|m| m.modified()).ok();
    changed.is_some_and(|at| at.elapsed().is_ok_and(|age| age < WEB_FRESH))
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
    crate::git::command(dir)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inherited_git_environment_cannot_supply_another_projects_prompt() {
        const TARGET: &str = "HMUX_PROMPT_TARGET_TEST";
        if let Some(root) = std::env::var_os(TARGET) {
            let text = expand_template("{{branch}} {{diff}}", Path::new(&root), None);
            assert!(text.starts_with("main a.txt"), "{text}");
            assert!(!text.contains("alt/b.txt"), "{text}");
            return;
        }
        let chosen = crate::git::fixture::Repo::new();
        chosen.write("a.txt", "edit\n");
        let other = crate::git::fixture::Repo::new();
        other.git(&["branch", "-m", "unrelated"]);
        other.write("alt/b.txt", "another edit\n");
        let outcome = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(TARGET, &chosen.dir)
            .env("GIT_DIR", other.path(".git"))
            .env("GIT_WORK_TREE", &other.dir)
            .output()
            .unwrap();
        assert!(outcome.status.success(), "{outcome:?}");
    }

    #[test]
    fn a_page_that_was_cut_says_so_to_whoever_reads_it() {
        let short = web_doc("https://a.b", "<p>kısa</p>");
        assert_eq!(short, "Kaynak: https://a.b\n\nkısa");
        let page = format!("<p>{}</p>", "ş".repeat(MAX_WEB_BYTES));
        assert!(web_doc("https://a.b", &page).ends_with('ş'));
        let long = web_doc("https://a.b", &page.replace("</p>", "son</p>"));
        assert!(!long.contains("son"));
        assert!(
            long.contains("Sayfa burada kesildi"),
            "{}",
            &long[long.len() - 80..]
        );
    }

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
        let hits = search_symbols(&root, "helper", 10).hits;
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

    #[test]
    fn a_body_is_taken_whole_when_its_head_has_several_lines() {
        let dir = std::env::temp_dir().join(format!("hmx-heads-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let body = |name: &str, text: &str| {
            fs::write(dir.join(name), text).unwrap();
            let found = extract_symbol(&dir, name, 1).unwrap();
            found.lines().skip(2).collect::<Vec<_>>().join("\n")
        };
        let rust = "fn eşle<T>(\n    a: T,\n) -> T\nwhere\n    T: Copy,\n{\n    a\n}";
        assert_eq!(
            body("a.rs", &format!("{rust}\n\nfn b() {{}}\n")),
            format!("{rust}\n```")
        );
        let text = "fn yaz()\n{\n    say(\"(\");\n}";
        assert_eq!(
            body("c.rs", &format!("{text}\n\nfn sonra() {{}}\n")),
            format!("{text}\n```")
        );
        let python = "def hesapla(\n    a,\n    b=[],\n):\n    return a";
        assert_eq!(
            body("a.py", &format!("{python}\n\nx = 1\n")),
            format!("{python}\n\n```")
        );
        let one = "def tek(a):\n    return a";
        assert_eq!(
            body("b.py", &format!("{one}\nx = 1\n")),
            format!("{one}\n```")
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_big_project_is_searched_to_its_end() {
        let dir = std::env::temp_dir().join(format!("hmx-many-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for n in 0..700 {
            fs::write(
                dir.join(format!("m{n:03}.rs")),
                format!("fn is_{n}() {{}}\n"),
            )
            .unwrap();
        }
        fs::write(dir.join("z.rs"), "fn sonuncu() {}\n").unwrap();
        let found = search_symbols(&dir, "sonuncu", 10);
        assert_eq!((found.hits.len(), found.cut), (1, false));
        let v = encode_symbols(&Found {
            cut: true,
            ..found.clone()
        });
        let v = crate::json::parse(v.as_bytes()).unwrap();
        assert_eq!(decode_symbols(&v), Found { cut: true, ..found });
        fs::remove_dir_all(&dir).unwrap();
    }
}
