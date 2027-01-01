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
/// Commands that a project may ask to run without a question.
const ALLOWED: usize = 32;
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
    /// The word for `mode` that was not taken from the file, such as `full`. The window tells
    /// it. It is no part of `encode`, by which a profile is approved.
    pub held_mode: String,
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
        // Some editors of Windows put a mark in front of the text.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut p = Self {
            present: true,
            verify_retries: 1,
            ..Self::default()
        };
        for line in statements(text) {
            let line = line.trim();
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
                    } else {
                        p.held_mode = clean(&s).chars().take(20).collect();
                    }
                }
                "verify" => p.verify = clean(&unquote(val)).chars().take(240).collect(),
                "verify_retries" => {
                    if let Ok(n) = val.parse::<u8>() {
                        p.verify_retries = n.min(5);
                    }
                }
                "allow" => p.allow = parse_array(val),
                "deny" => p.deny = denied(val),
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

    /// For the window over SSH: what `encode` says, and which mode was not taken.
    pub fn reply(&self) -> String {
        let all = self.encode();
        if self.held_mode.is_empty() {
            return all;
        }
        let open = all.trim_end_matches('}');
        format!(r#"{open},"held_mode":{}}}"#, quote(&self.held_mode))
    }

    pub fn decode(v: &Value<'_>) -> Self {
        let list = |key: &str, most: usize| {
            v[key]
                .items()
                .iter()
                .take(most)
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
            held_mode: clean(v["held_mode"].text()),
            verify: clean(v["verify"].text()),
            verify_retries: v["verify_retries"].number::<u64>().unwrap_or(1).min(5) as u8,
            allow: list("allow", ALLOWED),
            deny: list("deny", usize::MAX),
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

/// The parts between `mark`, wherever that does not stand in quotes.
fn pieces(text: &str, mark: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut quote = None;
    let mut escaped = false;
    for c in text.chars() {
        if quote.is_none() && c == mark {
            parts.push(String::new());
            continue;
        }
        if escaped {
            escaped = false
        } else if c == '\\' && quote == Some('"') {
            escaped = true
        } else if quote == Some(c) {
            quote = None
        } else if quote.is_none() && matches!(c, '"' | '\'') {
            quote = Some(c)
        }
        parts.last_mut().expect("one is always there").push(c)
    }
    parts
}
/// The lines without their comments. A list can go on over several of them.
fn statements(text: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut open = false;
    for raw in text.lines() {
        let line = pieces(raw, '#').swap_remove(0);
        let line = line.trim();
        match all.last_mut().filter(|_| open) {
            Some(list) => list.push_str(line),
            None => all.push(line.to_owned()),
        }
        let whole = all.last().map_or("", |line| line);
        let list = whole.split_once('=').map(|(_, v)| v.trim());
        let ends = |v: &str| v.trim_end_matches(',').ends_with(']');
        open = list.is_some_and(|v| v.starts_with('[') && !ends(v));
    }
    all
}

/// The commands that a project asks for. The rest of a longer list is only asked about.
fn parse_array(raw: &str) -> Vec<String> {
    let s = raw.trim();
    let Some(inner) = s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return Vec::new();
    };
    entries(inner).take(ALLOWED).collect()
}
/// All that a project blocks. Nothing of it may get lost without a word, so only the size of
/// the file ends the list, and a single command need not stand in brackets.
fn denied(raw: &str) -> Vec<String> {
    let s = raw.trim().trim_end_matches(',').trim_end();
    let inner = s.strip_prefix('[').and_then(|s| s.strip_suffix(']'));
    entries(inner.unwrap_or(s)).collect()
}
fn entries(list: &str) -> impl Iterator<Item = String> {
    let parts = pieces(list, ',').into_iter();
    let parts = parts.map(|part| clean(&unquote(&part)));
    parts.filter(|item| !item.is_empty())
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
        if let Ok(old) = fs::read(&path) {
            system::keep_damaged(&path, &old)?;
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
    fn a_damaged_log_is_kept_beside_the_new_one() {
        let base = std::env::temp_dir().join(format!("hmx-damaged-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let path = DecisionLog::path_in(&base, &base);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let kept = || {
            let all = fs::read_dir(path.parent().unwrap()).unwrap().flatten();
            let all = all.map(|e| e.path()).filter(|p| *p != path);
            all.map(|p| fs::read(p).unwrap()).collect::<Vec<_>>()
        };
        fs::write(&path, r#"{"items":[{"id":1,"text":"Yarım"#).unwrap();
        let mut log = DecisionLog::load_in(&base, &base);
        assert!(log.add("SQLite kullanılacak", false));
        log.save_in(&base, &base).unwrap();
        assert_eq!(kept().len(), 1);
        assert!(String::from_utf8_lossy(&kept()[0]).contains("Yarım"));
        // One that is whole needs no copy.
        log.save_in(&base, &base).unwrap();
        assert_eq!(kept().len(), 1);
        assert_eq!(DecisionLog::load_in(&base, &base), log);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_project_loses_none_of_the_commands_that_it_blocks() {
        let many: Vec<_> = (0..40).map(|n| format!("komut {n}")).collect();
        let list = many
            .iter()
            .map(|c| quote(c))
            .collect::<Vec<_>>()
            .join(",\n  ");
        let read = ProjectProfile::parse(&format!("allow = [{list}]\ndeny = [{list}]"));
        assert_eq!((read.allow.len(), &read.deny), (ALLOWED, &many));
        // The same for a window on another computer, which shows them before they count.
        let told = read.encode();
        let there = ProjectProfile::decode(&json::parse(told.as_bytes()).unwrap());
        assert_eq!(there.deny, many);
        // One command need not stand in brackets, but nothing is allowed by such a slip.
        let one = ProjectProfile::parse("deny = \"rm -rf\"\nallow = \"ls\"");
        assert_eq!((one.deny, one.allow), (vec!["rm -rf".into()], vec![]));
        // Nor does a mark in front, or a comma behind, take anything away.
        let slip = "\u{feff}deny = [\"rm -rf\"],\nverify = \"make\"\n[hooks]";
        let slip = ProjectProfile::parse(slip);
        assert_eq!((slip.deny, &*slip.verify), (vec!["rm -rf".into()], "make"));
        assert!(ProjectProfile::parse("deny = []").deny.is_empty());
        assert!(ProjectProfile::parse("deny =").deny.is_empty());
    }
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
        assert_eq!(p.held_mode, "full");
        let decoded = ProjectProfile::decode(&json::parse(p.reply().as_bytes()).unwrap());
        assert_eq!(decoded, p);
        // An approval was given to these words, and an older window or host has no others.
        assert!(!p.encode().contains("full"));
        assert_eq!(ProjectProfile::parse("mode = \"ask\"").held_mode, "");
    }

    #[test]
    fn a_list_over_several_lines_is_read_whole() {
        let toml = "deny = [ # hiç biri\n  \"rm -rf\",\n  \"echo a, b # c\", # neden\n  'sudo',\n]\nmodel = \"m\"\nallow = []\n";
        let p = ProjectProfile::parse(toml);
        assert_eq!(p.deny, ["rm -rf", "echo a, b # c", "sudo"]);
        assert_eq!(p.model, "m");
        assert!(p.allow.is_empty());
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
