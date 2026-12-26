//! Project-scoped configuration (`huddlemux.toml`) and project decision log
//! (`~/.huddlemux/decisions/<hash>.json`), usable both locally and over SSH.
use crate::{
    cache::hash,
    json::{self, Value, quote},
    mode::Mode,
    model::{Provider, clean},
    system, time,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const MAX_PROFILE_BYTES: u64 = 64 * 1024;
const MAX_DECISIONS: usize = 60;
const MAX_DECISION_LEN: usize = 400;

/// Per-project defaults parsed from `<project>/huddlemux.toml`.
/// For safety, `mode` never elevates to `Mode::Full` from an untrusted repository file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectProfile {
    pub present: bool,
    pub assistant: String,
    pub model: String,
    pub effort: String,
    pub mode: String,
    pub verify: String,
    pub verify_retries: u8,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    /// #24 Event hooks (`on_turn_done`, `on_error`, `on_checkpoint`) — only run when user trusts project.
    pub on_turn_done: String,
    pub on_error: String,
    pub on_checkpoint: String,
}

impl ProjectProfile {
    /// Loads `<dir>/huddlemux.toml` if it exists and is a regular file.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("huddlemux.toml");
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return Self::default();
        };
        if !meta.is_file() || meta.len() > MAX_PROFILE_BYTES {
            return Self::default();
        }
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Self {
        let mut p = Self {
            present: true,
            verify_retries: 1,
            ..Self::default()
        };
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with('[') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match key {
                "assistant" => {
                    let s = unquote(val);
                    if Provider::parse(&s).is_ok() {
                        p.assistant = s;
                    }
                }
                "model" => p.model = clean(&unquote(val)).chars().take(100).collect(),
                "effort" => p.effort = clean(&unquote(val)).chars().take(40).collect(),
                "mode" => {
                    let s = unquote(val);
                    // Untrusted repo files may only set provider/ask/edits (never auto/full).
                    if Mode::parse(&s).is_some() {
                        p.mode = s;
                    }
                }
                "verify" => p.verify = clean(&unquote(val)).chars().take(240).collect(),
                "verify_retries" => {
                    if let Ok(n) = val.parse::<u8>() {
                        p.verify_retries = n.min(5);
                    }
                }
                "allow" => p.allow = parse_array(val),
                "deny" => p.deny = parse_array(val),
                "on_turn_done" => p.on_turn_done = clean(&unquote(val)).chars().take(240).collect(),
                "on_error" => p.on_error = clean(&unquote(val)).chars().take(240).collect(),
                "on_checkpoint" => {
                    p.on_checkpoint = clean(&unquote(val)).chars().take(240).collect()
                }
                _ => {}
            }
        }
        p
    }

    /// Writes a starter `<dir>/huddlemux.toml` if none exists yet.
    pub fn write_starter(dir: &Path, assistant: &str, verify: &str) -> Result<PathBuf, String> {
        let path = dir.join("huddlemux.toml");
        if path.exists() {
            return Ok(path);
        }
        let assistant = if assistant.is_empty() {
            "claude"
        } else {
            assistant
        };
        let verify_line = if verify.is_empty() {
            "# verify = \"cargo check\"".to_owned()
        } else {
            format!("verify = {}", quote(verify))
        };
        let body = format!(
            "# Huddlemux project profile\nassistant = {}\n# model = \"\"\n# effort = \"high\"\n# mode = \"edits\"\n{verify_line}\nverify_retries = 2\n# allow = [\"cargo test\", \"cargo fmt\"]\n# deny = [\"rm -rf\"]\n\n[hooks]\n# on_turn_done = \"cargo fmt --all\"\n# on_error = \"\"\n# on_checkpoint = \"\"\n",
            quote(assistant)
        );
        system::atomic(&path, body.as_bytes()).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn encode(&self) -> String {
        let arr = |items: &[String]| items.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
        format!(
            r#"{{"present":{},"assistant":{},"model":{},"effort":{},"mode":{},"verify":{},"verify_retries":{},"allow":[{}],"deny":[{}],"on_turn_done":{},"on_error":{},"on_checkpoint":{}}}"#,
            self.present,
            quote(&self.assistant),
            quote(&self.model),
            quote(&self.effort),
            quote(&self.mode),
            quote(&self.verify),
            self.verify_retries,
            arr(&self.allow),
            arr(&self.deny),
            quote(&self.on_turn_done),
            quote(&self.on_error),
            quote(&self.on_checkpoint)
        )
    }

    pub fn decode(v: &Value<'_>) -> Self {
        let list = |key: &str| {
            v[key]
                .items()
                .iter()
                .take(32)
                .map(|x| clean(x.text()))
                .filter(|s| !s.is_empty())
                .collect()
        };
        Self {
            present: v["present"].yes(),
            assistant: clean(v["assistant"].text()),
            model: clean(v["model"].text()),
            effort: clean(v["effort"].text()),
            mode: clean(v["mode"].text()),
            verify: clean(v["verify"].text()),
            verify_retries: v["verify_retries"].number::<u64>().unwrap_or(1).min(5) as u8,
            allow: list("allow"),
            deny: list("deny"),
            on_turn_done: clean(v["on_turn_done"].text()),
            on_error: clean(v["on_error"].text()),
            on_checkpoint: clean(v["on_checkpoint"].text()),
        }
    }
}

fn unquote(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        if s.starts_with('"')
            && let Some(v) = json::parse(s.as_bytes())
        {
            return v.text().to_owned();
        }
        return s[1..s.len() - 1].to_owned();
    }
    s.to_owned()
}

fn parse_array(raw: &str) -> Vec<String> {
    let s = raw.trim();
    let Some(inner) = s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return Vec::new();
    };
    inner
        .split(',')
        .map(|part| clean(&unquote(part)))
        .filter(|item| !item.is_empty())
        .take(32)
        .collect()
}

/// One architectural / technical decision recorded for a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub id: u64,
    pub at: i64,
    pub text: String,
    pub auto: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecisionLog {
    pub items: Vec<Decision>,
}

impl DecisionLog {
    /// Hold through the full read/edit/save cycle. The data file itself is
    /// replaced atomically so writers coordinate through a separate lock.
    pub fn lock(dir: &Path) -> Result<system::Lock, String> {
        Self::lock_in(&system::own()?, dir)
    }

    fn lock_in(base: &Path, dir: &Path) -> Result<system::Lock, String> {
        let path = Self::path_in(base, dir).with_extension("lock");
        system::private(&base.join("decisions")).map_err(|e| e.to_string())?;
        system::lock(&path, true)
    }

    fn path_in(base: &Path, dir: &Path) -> PathBuf {
        let canon = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        base.join("decisions").join(format!(
            "{:016x}.json",
            hash(canon.to_string_lossy().as_ref())
        ))
    }

    pub fn load(dir: &Path) -> Self {
        let Ok(base) = system::own() else {
            return Self::default();
        };
        Self::load_in(&base, dir)
    }

    pub fn load_in(base: &Path, dir: &Path) -> Self {
        let path = Self::path_in(base, dir);
        let Ok(data) = fs::read(&path) else {
            return Self::default();
        };
        let Some(v) = json::parse(&data) else {
            return Self::default();
        };
        Self::decode(&v)
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let base = system::own()?;
        self.save_in(&base, dir)
    }

    pub fn save_in(&self, base: &Path, dir: &Path) -> Result<(), String> {
        let path = Self::path_in(base, dir);
        if let Some(parent) = path.parent() {
            system::private(parent).map_err(|e| e.to_string())?;
        }
        system::atomic(&path, self.encode().as_bytes()).map_err(|e| e.to_string())
    }

    pub fn add(&mut self, text: &str, auto: bool) -> bool {
        let cleaned: String = clean(text).chars().take(MAX_DECISION_LEN).collect();
        if cleaned.len() < 6 {
            return false;
        }
        if self
            .items
            .iter()
            .any(|d| d.text.eq_ignore_ascii_case(&cleaned))
        {
            return false;
        }
        let next = self.items.iter().map(|d| d.id).max().unwrap_or(0) + 1;
        self.items.push(Decision {
            id: next,
            at: time::now(),
            text: cleaned,
            auto,
        });
        if self.items.len() > MAX_DECISIONS {
            let extra = self.items.len() - MAX_DECISIONS;
            self.items.drain(..extra);
        }
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|d| d.id != id);
        self.items.len() != before
    }

    /// Extracts explicit decision lines (`Karar: ...` / `Decision: ...`) from an assistant reply.
    pub fn extract_from_reply(&mut self, reply: &str) -> usize {
        let mut added = 0;
        for line in reply.lines() {
            let trimmed = line.trim().trim_start_matches(['-', '*', '•', ' ']);
            let rest = trimmed
                .strip_prefix("Karar:")
                .or_else(|| trimmed.strip_prefix("**Karar:**"))
                .or_else(|| trimmed.strip_prefix("Decision:"))
                .or_else(|| trimmed.strip_prefix("**Decision:**"));
            if let Some(body) = rest
                && self.add(body.trim(), true)
            {
                added += 1;
                if added >= 3 {
                    break;
                }
            }
        }
        added
    }

    /// Selects up to `limit` most relevant decisions for a new chat prompt (keyword match + recency).
    pub fn relevant(&self, prompt: &str, limit: usize) -> Vec<&Decision> {
        if self.items.is_empty() || limit == 0 {
            return Vec::new();
        }
        let words: Vec<String> = prompt
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 3)
            .map(|w| w.to_lowercase())
            .collect();
        let mut scored: Vec<(usize, i64, &Decision)> = self
            .items
            .iter()
            .map(|d| {
                let low = d.text.to_lowercase();
                let score = words.iter().filter(|w| low.contains(w.as_str())).count();
                (score, d.at, d)
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        scored.into_iter().take(limit).map(|(_, _, d)| d).collect()
    }

    pub fn encode(&self) -> String {
        let rows = self
            .items
            .iter()
            .map(|d| {
                format!(
                    r#"{{"id":{},"at":{},"text":{},"auto":{}}}"#,
                    d.id,
                    d.at,
                    quote(&d.text),
                    d.auto
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(r#"{{"items":[{rows}]}}"#)
    }

    pub fn decode(v: &Value<'_>) -> Self {
        let items = v["items"]
            .items()
            .iter()
            .take(MAX_DECISIONS)
            .filter_map(|x| {
                let text = clean(x["text"].text());
                (!text.is_empty()).then(|| Decision {
                    id: x["id"].number().unwrap_or(0),
                    at: x["at"].number().unwrap_or(0),
                    text,
                    auto: x["auto"].yes(),
                })
            })
            .collect();
        Self { items }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_project_profile_and_blocks_full_mode() {
        let toml = r#"
# comment
assistant = "claude"
model = "opus"
effort = "high"
mode = "full"
verify = "cargo test --lib"
verify_retries = 3
allow = ["cargo test", "cargo fmt"]
deny = ["rm -rf"]
"#;
        let p = ProjectProfile::parse(toml);
        assert!(p.present);
        assert_eq!(p.assistant, "claude");
        assert_eq!(p.model, "opus");
        assert_eq!(p.effort, "high");
        assert_eq!(p.mode, "", "full mode must never be loaded from repo toml");
        assert_eq!(
            ProjectProfile::parse("mode = \"auto\"").mode,
            "",
            "auto mode must never be loaded from repo toml"
        );
        assert_eq!(p.verify, "cargo test --lib");
        assert_eq!(p.verify_retries, 3);
        assert_eq!(p.allow, ["cargo test", "cargo fmt"]);
        assert_eq!(p.deny, ["rm -rf"]);
        let decoded = ProjectProfile::decode(&json::parse(p.encode().as_bytes()).unwrap());
        assert_eq!(decoded, p);
    }

    #[test]
    fn concurrent_decision_writers_keep_every_entry() {
        let home = std::env::temp_dir().join(format!(
            "hmux-decisions-{}-{:x}",
            std::process::id(),
            hash(std::time::SystemTime::now())
        ));
        system::private(&home).unwrap();
        std::thread::scope(|scope| {
            for n in 0..8 {
                let home = &home;
                scope.spawn(move || {
                    let _guard = DecisionLog::lock_in(home, home).unwrap();
                    let mut log = DecisionLog::load_in(home, home);
                    assert!(log.add(&format!("Decision {n}"), false));
                    log.save_in(home, home).unwrap();
                });
            }
        });
        let saved = DecisionLog::load_in(&home, &home);
        std::fs::remove_dir_all(home).unwrap();
        assert_eq!(saved.items.len(), 8);
    }

    #[test]
    fn extracts_and_ranks_project_decisions() {
        let mut log = DecisionLog::default();
        assert!(log.add("SQLite yerine JSONL kullanacağız.", false));
        let n = log.extract_from_reply(
            "Plan tamam.\n- Karar: SSH bağlantıları 15sn aralıkla sağlık ölçer.\n- Decision: Keep cache capped at 25 MB.",
        );
        assert_eq!(n, 2);
        let hits = log.relevant("SSH sağlık kontrolü ekle", 2);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].text.contains("SSH"));
    }
}
