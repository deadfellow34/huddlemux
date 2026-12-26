//! User-defined command allowlist and denylist rules stored in `~/.huddlemux/command-rules.json`.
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

    fn grant(dir: &Path) -> Result<(PathBuf, String), String> {
        let root = dir.canonicalize().map_err(|e| e.to_string())?;
        let project = root.to_str().ok_or("Invalid project path")?.to_owned();
        let grant = system::own()?
            .join("profile-rules")
            .join(format!("{:016x}.json", crate::cache::hash(&project)));
        Ok((grant, project))
    }

    pub fn approve_project(dir: &Path, expected: &str, approve: bool) -> Result<(), String> {
        let (grant, project) = Self::grant(dir)?;
        let profile = crate::profile::ProjectProfile::load(dir);
        if approve && (!profile.present || profile.encode() != expected) {
            return Err("Profil değişti. Yenileyip tekrar onayla.".into());
        }
        system::private(grant.parent().unwrap()).map_err(|e| e.to_string())?;
        let value = if approve {
            format!("[{},{}]", quote(&project), expected)
        } else {
            "[]".into()
        };
        system::atomic(&grant, value.as_bytes()).map_err(|e| e.to_string())
    }

    /// Never infer command privileges just from a repository-controlled file.
    pub fn for_project(dir: &Path) -> Self {
        let mut rules = Self::read();
        if let Ok((grant, project)) = Self::grant(dir)
            && let Ok(raw) = fs::read_to_string(grant)
            && raw != "[]"
        {
            let profile = crate::profile::ProjectProfile::load(dir);
            if profile.present && raw == format!("[{},{}]", quote(&project), profile.encode()) {
                rules.allow.extend(profile.allow);
                rules.deny.extend(profile.deny);
            }
        }
        rules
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

    /// Only ordinary, single-command permissions are eligible. Never treat
    /// arbitrary tool arguments, a network request or a plan as a command.
    pub fn check_ask(
        &self,
        connection: crate::connection::Connection,
        ask: &crate::stream::Ask,
    ) -> Verdict {
        use crate::connection::Connection;
        let keys: &[&str] = match (connection, ask.action.as_str()) {
            (Connection::Claude, "Bash") => &["command", "description", "timeout"],
            (Connection::Codex, "Komut") => &[
                "command",
                "threadId",
                "turnId",
                "itemId",
                "approvalId",
                "cwd",
                "reason",
                "commandActions",
                "kind",
            ],
            _ => return Verdict::Ask,
        };
        if !ask.fits() || !ask.permission() {
            return Verdict::Ask;
        }
        let Some(params @ Value::Object(_)) = json::parse(ask.detail.as_bytes()) else {
            return Verdict::Ask;
        };
        let Value::Object(fields) = &params else {
            return Verdict::Ask;
        };
        let cmd = params["command"].text();
        let decision = self.check(cmd);
        if decision != Verdict::Allow {
            return decision;
        }
        if fields.iter().filter(|(k, _)| k == "command").count() != 1
            || fields.iter().any(|(k, _)| !keys.contains(&k.as_ref()))
            || params["kind"].exists() && params["kind"].text() != "command"
            || has_shell_metachars(cmd)
        {
            return Verdict::Ask;
        }
        decision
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
    cmd.contains('&')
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
    fn only_plain_provider_commands_take_rules() {
        use crate::{
            connection::Connection::{Claude, Codex},
            stream::Ask,
        };
        let rules = Rules {
            allow: vec!["cargo check".into()],
            deny: vec!["--release".into()],
        };
        let test = |conn, action: &str, json: &str| rules.check_ask(conn, &Ask::new(action, json));
        assert_eq!(
            test(
                Claude,
                "Bash",
                r#"{"command":"cargo check","description":"check"}"#
            ),
            Verdict::Allow
        );
        assert_eq!(
            test(
                Codex,
                "Komut",
                r#"{"command":"cargo check --lib","itemId":"x"}"#
            ),
            Verdict::Allow
        );
        assert_eq!(
            test(Codex, "Komut", r#"{"command":"cargo check --release"}"#),
            Verdict::Deny
        );
        for raw in [
            r#"{"command":"cargo check & echo 1"}"#,
            r#"{"command":"cargo check","networkApprovalContext":{}}"#,
            r#"{"command":"cargo check","additionalPermissions":{}}"#,
            r#"{"command":"cargo check","kind":"input"}"#,
        ] {
            assert_eq!(test(Codex, "Komut", raw), Verdict::Ask);
        }
        assert_eq!(
            test(Claude, "Write", r#"{"command":"cargo check"}"#),
            Verdict::Ask
        );
    }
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
