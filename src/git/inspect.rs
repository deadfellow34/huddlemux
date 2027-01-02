//! What stands out in the added lines of a patch. It is found by simple rules, so it can be wrong,
//! and nothing leaves this computer.
use super::tear;
use crate::model::clean;
use std::collections::HashMap;

/// The number of the first new line of a block.
pub(super) fn header(line: &str) -> Option<usize> {
    line.strip_prefix("@@ -")?
        .split_once(" +")?
        .1
        .split([',', ' '])
        .next()?
        .parse()
        .ok()
}

pub(super) fn likely_secret(line: &str) -> bool {
    if line
        .split_once("-----BEGIN ")
        .and_then(|(_, s)| s.split_once("PRIVATE KEY-----"))
        .is_some_and(|(kind, _)| kind.bytes().all(|b| b.is_ascii_uppercase() || b == b' '))
    {
        return true;
    }
    if ["sk-proj-", "ghp_", "github_pat_"].iter().any(|prefix| {
        line.match_indices(prefix).any(|(i, _)| {
            line[i + prefix.len()..]
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                .count()
                >= 16
        })
    }) {
        return true;
    }
    let Some((field, value)) = line.split_once(['=', ':']) else {
        return false;
    };
    let name = field
        .trim_end_matches([' ', '\'', '"'])
        .to_ascii_lowercase();
    if !["api_key", "apikey", "password", "secret", "access_token"]
        .iter()
        .any(|k| name.ends_with(k))
    {
        return false;
    }
    let rhs = value.trim_start();
    let Some(q @ ('\'' | '"')) = rhs.chars().next() else {
        return false;
    };
    rhs[1..]
        .split_once(q)
        .is_some_and(|(v, _)| v.len() >= 6 && !v.starts_with('$'))
}

const CONFLICT: &str = "Çözülmemiş olabilecek birleştirme işareti";
pub(super) const SECRET: &str = "Olası gizli anahtar veya sabit parola";
const DEBUGGING: &str = "Hata ayıklama kodu";
const BLANK: &str = "Satır sonunda boşluk";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub file: String,
    pub line: usize,
    pub hunk: usize,
    pub reason: &'static str,
    /// The line itself, made fit for one row. Empty when it may hold a secret.
    pub code: String,
}
impl Finding {
    /// 0 must not go into a commit, 1 rarely belongs there, 2 is a matter of taste.
    pub fn rank(&self) -> u8 {
        match self.reason {
            CONFLICT | SECRET => 0,
            DEBUGGING => 1,
            _ => 2,
        }
    }
}
/// A line as a finding shows it.
fn excerpt(line: &str, reason: &str) -> String {
    const LONG: usize = 160;
    // Blanks at the end that are drawn, so that somebody sees what is meant.
    const BLANKS: usize = 8;
    if reason == SECRET {
        return String::new();
    }
    let words = clean(line);
    let long = words.chars().count().saturating_sub(LONG);
    if reason != BLANK {
        return match long {
            0 => words,
            _ => words.chars().take(LONG).chain(['…']).collect(),
        };
    }
    // Here its end matters.
    let start = if long > 0 { "…" } else { "" };
    let end = line[line.trim_end().len()..].chars().take(BLANKS);
    let end = end.map(|c| if c == '\t' { '→' } else { '·' });
    let words = start.chars().chain(words.chars().skip(long));
    words.chain(end).collect()
}
pub fn review(patch: &str) -> String {
    inspect_patch(patch).0
}
pub fn inspect_patch(patch: &str) -> (String, Vec<Finding>) {
    inspect_marked(patch, &HashMap::new())
}
/// `rows` has the files whose marks of a conflict have another length than usual.
pub(super) fn inspect_marked(patch: &str, rows: &HashMap<String, usize>) -> (String, Vec<Finding>) {
    let size = |file: &str| rows.get(file).copied().unwrap_or(tear::ROW);
    let mut targets = Vec::new();
    let mut hunk = 0;
    if patch.is_empty() {
        return ("İncelenecek değişiklik yok.".into(), targets);
    }
    let (mut files, mut added, mut removed, mut binary, mut found) = (0, 0, 0, 0, 0);
    let mut file = "";
    let mut line = None;
    // The marks after the first one belong to the same conflict.
    let mut torn = false;
    let mut warnings = Vec::new();
    for row in patch.lines() {
        if row.starts_with("diff --git ") {
            files += 1;
            line = None;
            hunk = 0;
            torn = false;
        } else if row.starts_with("@@ ") {
            hunk += 1;
            line = header(row);
        } else if let Some(n) = line.as_mut() {
            if row.starts_with('-') {
                removed += 1;
                continue;
            }
            if row.starts_with(' ') {
                *n += 1;
                continue;
            }
            let Some(text) = row.strip_prefix('+') else {
                continue;
            };
            added += 1;
            let value = text.trim();
            let mark = tear::mark_of(text.as_bytes(), size(file));
            let known = torn && mark.is_some_and(|sign| sign != b'<');
            torn = mark.map_or(torn, |sign| sign == b'<' || torn && sign != b'>');
            let reason = if known {
                ""
            } else if mark.is_some() {
                CONFLICT
            } else if likely_secret(value) {
                SECRET
            } else if value.starts_with("dbg!(")
                || value
                    .split_once('=')
                    .is_some_and(|(_, s)| s.trim_start().starts_with("dbg!("))
                || value.starts_with("debugger;")
                || value.starts_with("breakpoint()")
            {
                DEBUGGING
            } else if text.ends_with([' ', '\t']) {
                BLANK
            } else {
                ""
            };
            if !reason.is_empty() {
                found += 1;
                if warnings.len() < 80 {
                    targets.push(Finding {
                        file: file.into(),
                        line: *n,
                        hunk,
                        reason,
                        code: excerpt(text, reason),
                    });
                    warnings.push(format!("  {}:{}  ·  {reason}", clean(file), n));
                }
            }
            *n += 1;
        } else if let Some(path) = row.strip_prefix("+++ ") {
            file = path
                .strip_prefix("b/")
                .unwrap_or(path)
                .trim_end_matches('\t');
        } else if row.starts_with("Binary files ") {
            binary += 1;
        }
    }
    let mut rows = vec![format!(
        "Yerel inceleme  ·  {files} dosya  ·  +{added} −{removed}  ·  {found} uyarı"
    )];
    rows.extend(warnings);
    if found > 80 {
        rows.push(format!("  {} uyarı daha", found - 80));
    }
    if binary > 0 {
        rows.push(format!("  {binary} ikili dosyanın içeriği incelenmedi."));
    }
    (rows.join("\n"), targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_review_tracks_line_numbers_and_does_not_echo_secrets() {
        let result = review(
            "diff --git a/p b/p\n--- a/p\n+++ b/p\n@@ -2,2 +4,4 @@\n a\n-b\n+password = \"MY_PRIVATE_VALUE\"\n+<<<<<<< HEAD\n+dbg!(x);\n",
        );
        assert!(result.contains("3 uyarı") && result.contains("p:5") && result.contains("p:7"));
        assert!(!result.contains("MY_PRIVATE_VALUE"));
        assert!(!likely_secret(r#"let key = "ghp_";"#));
        assert!(!likely_secret(r#"description="api_key""#));
        assert!(likely_secret(r#"{"access_token": "fixture-only"}"#));
    }
}
