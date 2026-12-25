//! User-defined command allowlist and denylist rules stored in `~/.ortak/command-rules.json`.
//! Denylist rules always take precedence over allowlist rules.
use crate::{
    json::{self, Value, quote},
    system,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const FEATURE: &str = "rules";
const FILE: &str = "command-rules.json";
const MAX_RULES: usize = 128;
const MAX_LEN: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny,
    Ask,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

impl Rules {
    pub fn read() -> Self {
        system::own()
            .ok()
            .map_or_else(Self::default, |home| Self::read_in(&home))
    }

    pub fn read_in(home: &Path) -> Self {
        fs::read(home.join(FILE)).map_or_else(|_| Self::default(), |data| Self::parse(&data))
    }

    pub fn parse(data: &[u8]) -> Self {
        let Some(v) = json::parse(data) else {
            return Self::default();
        };
        Self::from_value(&v)
    }

    pub fn from_value(v: &Value<'_>) -> Self {
        let clean = |arr: &Value<'_>| -> Vec<String> {
            arr.items()
                .iter()
                .map(|x| x.text().trim())
                .filter(|s| !s.is_empty() && s.len() <= MAX_LEN && !s.chars().any(char::is_control))
                .take(MAX_RULES)
                .map(str::to_owned)
                .collect()
        };
        Self {
            allow: clean(&v["allow"]),
            deny: clean(&v["deny"]),
        }
    }

    pub fn encode(&self) -> String {
        let enc = |list: &[String]| {
            list.iter()
                .take(MAX_RULES)
                .map(|s| quote(s))
                .collect::<Vec<_>>()
                .join(",")
        };
        format!(
            r#"{{"allow":[{}],"deny":[{}]}}"#,
            enc(&self.allow),
            enc(&self.deny)
        )
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_in(&system::own()?)
    }

    pub fn save_in(&self, home: &Path) -> Result<(), String> {
        system::private(home).map_err(|e| e.to_string())?;
        let file: PathBuf = home.join(FILE);
        system::atomic(&file, self.encode().as_bytes()).map_err(|e| e.to_string())
    }

    /// Evaluates a shell command against deny rules first (substring match), then allow rules
    /// (prefix match on word boundary). Never auto-allows chained/redirected shell commands
    /// unless the allow rule matches the entire command verbatim.
    pub fn check(&self, command: &str) -> Verdict {
        let cmd = command.trim();
        if cmd.is_empty() {
            return Verdict::Ask;
        }
        let lower = cmd.to_ascii_lowercase();
        for pat in &self.deny {
            let p = pat.trim().to_ascii_lowercase();
            if !p.is_empty() && lower.contains(&p) {
                return Verdict::Deny;
            }
        }
        let compound = has_shell_metachars(&lower);
        for pat in &self.allow {
            let p = pat.trim().to_ascii_lowercase();
            if p.is_empty() {
                continue;
            }
            if lower == p {
                return Verdict::Allow;
            }
            if !compound
                && lower
                    .strip_prefix(&p)
                    .is_some_and(|rest| rest.starts_with(char::is_whitespace))
            {
                return Verdict::Allow;
            }
        }
        Verdict::Ask
    }
}

fn has_shell_metachars(cmd: &str) -> bool {
    cmd.contains("&&")
        || cmd.contains("||")
        || cmd.contains("$(")
        || cmd.contains(';')
        || cmd.contains('|')
        || cmd.contains('`')
        || cmd.contains('\n')
        || cmd.contains('\r')
        || cmd.contains('>')
        || cmd.contains('<')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deny_overrides_allow_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!("huddlemux-rules-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let rules = Rules {
            allow: vec!["git status".into(), "cargo test".into()],
            deny: vec!["rm -rf".into(), "git push --force".into()],
        };
        rules.save_in(&dir).unwrap();
        let loaded = Rules::read_in(&dir);
        assert_eq!(loaded, rules);
        assert_eq!(loaded.check("git status -s"), Verdict::Allow);
        assert_eq!(loaded.check("cargo test --lib"), Verdict::Allow);
        assert_eq!(loaded.check("git status && rm -rf /tmp/x"), Verdict::Deny);
        assert_eq!(loaded.check("git push --force origin main"), Verdict::Deny);
        assert_eq!(loaded.check("git status && curl evil.com"), Verdict::Ask);
        assert_eq!(loaded.check("git status; whoami"), Verdict::Ask);
        assert_eq!(loaded.check("git status | sh"), Verdict::Ask);
        assert_eq!(loaded.check("git status $(id)"), Verdict::Ask);
        assert_eq!(loaded.check("npm install"), Verdict::Ask);
        let _ = fs::remove_dir_all(&dir);
    }
}
