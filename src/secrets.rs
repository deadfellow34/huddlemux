//! #6 Secret & PII Guard: local zero-token scanner for API keys, private keys,
//! tokens, and sensitive endpoints before messages or Git commits leave the machine.
use crate::{model::clean, system};
use std::{
    path::Path,
    process::{Command, Stdio},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub kind: &'static str,
    pub snippet: String,
    pub line: usize,
}

/// Scans text for common secrets, private keys, and sensitive tokens. Zero tokens used.
pub fn scan(text: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let line_no = idx + 1;
        if line.contains("BEGIN ") && line.contains("PRIVATE KEY") {
            push(&mut out, "Özel anahtar (PEM)", "PRIVATE KEY", line_no);
        }
        for tok in line.split(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>'
                )
        }) {
            let t = tok.trim_matches(|c| matches!(c, '=' | ':'));
            if t.len() < 16 {
                continue;
            }
            if let Some(kind) = classify_token(t) {
                push(&mut out, kind, &mask_preview(t), line_no);
            }
        }
        // Detect KEY=VALUE style secrets (e.g. .env paste)
        if let Some((k, v)) = line.split_once('=') {
            let ku = k.trim().to_ascii_uppercase();
            let val = v.trim().trim_matches(|c| matches!(c, '"' | '\''));
            if val.len() >= 14
                && val != "<REDACTED>"
                && !val.starts_with('$')
                && (ku.ends_with("_API_KEY")
                    || ku.ends_with("_SECRET")
                    || ku.ends_with("_TOKEN")
                    || ku.ends_with("_PASSWORD")
                    || ku == "DATABASE_URL")
            {
                push(&mut out, "Ortam sırrı (.env)", k.trim(), line_no);
            }
        }
        if out.len() >= 12 {
            break;
        }
    }
    out
}

/// Redacts detected secrets with `<REDACTED>` while preserving surrounding text.
pub fn redact(text: &str) -> String {
    let mut lines = Vec::new();
    let mut in_pem = false;
    for line in text.lines() {
        if line.contains("BEGIN ") && line.contains("PRIVATE KEY") {
            in_pem = true;
            lines.push("<REDACTED_PRIVATE_KEY>".to_owned());
            continue;
        }
        if in_pem {
            if line.contains("END ") && line.contains("PRIVATE KEY") {
                in_pem = false;
            }
            continue;
        }
        let mut out_line = line.to_owned();
        for tok in line.split(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>'
                )
        }) {
            let t = tok.trim_matches(|c| matches!(c, '=' | ':'));
            if t.len() >= 16 && classify_token(t).is_some() {
                out_line = out_line.replace(t, "<REDACTED>");
            }
        }
        if let Some((k, v)) = out_line.split_once('=') {
            let ku = k.trim().to_ascii_uppercase();
            let val = v.trim().trim_matches(|c| matches!(c, '"' | '\''));
            if val.len() >= 14
                && val != "<REDACTED>"
                && !val.starts_with('$')
                && (ku.ends_with("_API_KEY")
                    || ku.ends_with("_SECRET")
                    || ku.ends_with("_TOKEN")
                    || ku.ends_with("_PASSWORD")
                    || ku == "DATABASE_URL")
            {
                out_line = format!("{}={}", k.trim_end(), "<REDACTED>");
            }
        }
        lines.push(out_line);
    }
    lines.join("\n")
}

/// Scans staged Git diff in `dir` for accidental secret leaks before commit/push.
pub fn scan_staged(dir: &Path) -> Vec<Finding> {
    let mut cmd = Command::new("git");
    system::background(&mut cmd)
        .current_dir(dir)
        .args(["diff", "--cached", "--unified=0"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let added: String = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .map(|l| &l[1..])
        .collect::<Vec<_>>()
        .join("\n");
    scan(&added)
}

fn classify_token(t: &str) -> Option<&'static str> {
    if t.starts_with("sk-ant-") && t.len() >= 24 {
        return Some("Anthropic API anahtarı");
    }
    if (t.starts_with("sk-proj-") || t.starts_with("sk-live-") || t.starts_with("sk-"))
        && t.len() >= 24
        && t[3..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Some("OpenAI/Stripe API anahtarı");
    }
    if (t.starts_with("ghp_") || t.starts_with("gho_") || t.starts_with("github_pat_"))
        && t.len() >= 24
    {
        return Some("GitHub token");
    }
    if t.starts_with("AKIA") && t.len() == 20 && t.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Some("AWS Access Key");
    }
    if t.starts_with("AIza") && t.len() >= 30 {
        return Some("Google API anahtarı");
    }
    if (t.starts_with("xoxb-") || t.starts_with("xoxp-")) && t.len() >= 24 {
        return Some("Slack token");
    }
    if t.starts_with("eyJ") && t.matches('.').count() == 2 && t.len() >= 48 {
        return Some("JWT belirteci");
    }
    if t.contains(".ts.net") && t.len() >= 16 {
        return Some("Tailscale adresi");
    }
    // Telegram bot token shape: <8..12 digits>:<30+ chars>
    if let Some((id, secret)) = t.split_once(':')
        && (8..=12).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_digit())
        && secret.len() >= 28
        && secret
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Some("Telegram bot token");
    }
    None
}

fn mask_preview(t: &str) -> String {
    let head: String = t.chars().take(6).collect();
    let tail: String = t
        .chars()
        .rev()
        .take(3)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    clean(&format!("{head}…{tail}"))
}

fn push(out: &mut Vec<Finding>, kind: &'static str, snippet: &str, line: usize) {
    if !out.iter().any(|f| f.kind == kind && f.line == line) {
        out.push(Finding {
            kind,
            snippet: snippet.to_owned(),
            line,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_and_redacts_common_secrets() {
        let sample = "OPENAI_API_KEY=sk-proj-1234567890abcdefghijklmnop\n\
                      token: ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ123456\n\
                      host: my-box.tail99999.ts.net\n\
                      normal text line";
        let findings = scan(sample);
        assert!(findings.len() >= 3, "{findings:?}");
        let safe = redact(sample);
        assert!(!safe.contains("1234567890"));
        assert!(!safe.contains("ABCDEFGHIJKLMNOPQRSTUVWXYZ"));
        assert!(safe.contains("<REDACTED>"));
        assert!(safe.contains("normal text line"));
    }

    #[test]
    fn partial_mask_never_hides_an_unmasked_environment_secret() {
        let mixed = "DB_PASSWORD=long-password-value ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ123456";
        let safe = redact(mixed);
        assert_eq!(safe, "DB_PASSWORD=<REDACTED>");
        assert!(scan(&safe).is_empty());
        assert!(!scan("DB_PASSWORD=long-password-value <REDACTED>").is_empty());
    }
    #[test]
    fn clean_text_produces_zero_findings() {
        assert!(scan("cargo test --locked --offline\nfn main() { println!(\"ok\"); }").is_empty());
    }
}
