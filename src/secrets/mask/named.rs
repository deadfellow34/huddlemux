//! Names that say that a password or a key comes next.
use super::{Spots, look::fold, run, run_back, value::Value};
use std::ops::Range;

/// What a name says about its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sort {
    /// A password. Every word can be one.
    Word,
    /// A key. No number and no word of a sentence.
    Token,
    /// The rest of the line.
    Header,
    /// Many things are called so. Only what cannot be anything else.
    Maybe,
}

/// The words of a name: "dbPassword" and "DB_PASSWORD" have the same two.
fn parts(name: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut before = ' ';
    for c in name.chars() {
        if !c.is_alphanumeric() || before.is_lowercase() && c.is_uppercase() {
            all.push(String::new())
        }
        if let Some(word) = all.last_mut().filter(|_| c.is_alphanumeric()) {
            word.push(c)
        }
        before = c
    }
    all.retain(|word| !word.is_empty());
    all.iter().map(|word| fold(word)).collect()
}
/// Whether a word is one of these with a Turkish ending: "şifremizi", "tokenım". One that
/// makes another word of it, as in "şifreleme" and "şifresiz", does not count.
fn ends(word: &str, stems: &[&str]) -> bool {
    const OWNERS: [&str; 15] = [
        "", "m", "n", "si", "miz", "niz", "im", "in", "i", "imiz", "iniz", "ler", "lar", "leri",
        "lari",
    ];
    const CASES: [&str; 20] = [
        "", "i", "e", "a", "yi", "ye", "ya", "ni", "ne", "na", "de", "da", "den", "dan", "nde",
        "nda", "nden", "ndan", "nin", "in",
    ];
    let case = |rest: &str| {
        let mut owners = OWNERS.iter().filter_map(|owner| rest.strip_prefix(owner));
        owners.any(|case| CASES.contains(&case))
    };
    stems.iter().any(|stem| {
        word.rfind(stem)
            .is_some_and(|at| case(&word[at + stem.len()..]))
    })
}
/// `before` is the word in front of the name, for "API key".
pub(super) fn sort(name: &str, before: &str) -> Option<Sort> {
    const PASSWORDS: [&str; 8] = [
        "password",
        "passwd",
        "passphrase",
        "passcode",
        "pwd",
        "secret",
        "sifre",
        "parola",
    ];
    const KEYED: [&str; 18] = [
        "api",
        "secret",
        "access",
        "private",
        "auth",
        "signing",
        "encryption",
        "master",
        "service",
        "license",
        "client",
        "deploy",
        "admin",
        "account",
        "gizli",
        "erisim",
        "ozel",
        "lisans",
    ];
    let parts = parts(name);
    let last = parts.last()?.trim_end_matches(|c: char| c.is_ascii_digit());
    let prev = match parts.len() {
        1 => before,
        n => &parts[n - 2],
    };
    let any = |words: &[&str]| parts.iter().any(|part| words.contains(&part.as_str()));
    let loud = name.contains('_') && !name.contains(char::is_lowercase);
    let key = ends(last, &["key", "anahtar"]);
    Some(match last {
        "authorization" | "cookie" => Sort::Header,
        // The plural only speaks of them.
        "passwords" | "secrets" | "tokens" | "keys" => return None,
        _ if ends(last, &PASSWORDS) => Sort::Word,
        _ if key && KEYED.contains(&prev) => Sort::Token,
        "id" if prev == "session" => Sort::Token,
        "credential" | "credentials" | "jwt" | "sessionid" | "sid" | "pass" | "pw" => Sort::Token,
        _ if ends(last, &["token", "apikey"]) => Sort::Token,
        _ if loud && any(&["secret", "password", "passwd", "pass", "pwd", "pw"]) => Sort::Word,
        _ if loud && any(&["token", "credential", "credentials"]) => Sort::Token,
        "auth" | "sig" | "signature" => Sort::Maybe,
        _ if key => Sort::Maybe,
        _ => return None,
    })
}
pub(super) fn is_secret(name: &str) -> bool {
    matches!(sort(name, ""), Some(Sort::Word | Sort::Token))
}

/// The name in front of a sign, and the word before it.
fn name(head: &str) -> Option<(&str, String)> {
    let closes = |c: char| c.is_whitespace() || "*`\"'”’\\]?".contains(c);
    let mut head = head.trim_end_matches(closes);
    // "Şifre (yönetici): …"
    if let Some(open) = head.strip_suffix(')').and_then(|inner| inner.rfind('(')) {
        head = head[..open].trim_end_matches(closes)
    }
    // "API key'im: …"
    let last = head.char_indices().rev().take(6).last();
    let last = last.map_or(0, |(at, _)| at);
    if let Some((name, ending)) = head[last..].rsplit_once(['\'', '’'])
        && ending.chars().all(char::is_lowercase)
    {
        head = &head[..last + name.len()]
    }
    let start = run_back(head, head.len(), |c| {
        c.is_alphanumeric() || "_-.$".contains(c)
    });
    let before = head[..start].trim_end_matches([' ', '-']);
    let before = before.rsplit(|c: char| !c.is_alphanumeric()).next();
    (start < head.len()).then(|| (&head[start..], fold(before.unwrap_or_default())))
}

/// The sign between a name and its value at this place, and where it ends. An error is the
/// place to go on from.
fn sign(text: &str, at: usize) -> Result<usize, usize> {
    let rest = &text[at..];
    let unequal = || text[..at].ends_with(['!', '<', '>']);
    // The path of a program or an address.
    if rest.starts_with("::") {
        Err(at + 2)
    } else if rest.starts_with("://") {
        Err(at + 3)
    } else if rest.starts_with("==") || rest.starts_with("=>") || rest.starts_with(":=") {
        Ok(run(text, at + 2, |c| c == '='))
    } else if rest.starts_with([':', '|']) || rest.starts_with('=') && !unequal() {
        Ok(at + 1)
    } else {
        Err(at + rest.chars().next().map_or(1, char::len_utf8))
    }
}
/// `PWD=/Users/ada` is the folder of a shell.
fn folder(name: &str, value: &str) -> bool {
    matches!(name, "PWD" | "OLDPWD")
        && value
            .trim_start_matches(['"', '\''])
            .starts_with(['/', '~'])
}
/// Every value behind a sign: `password=…`, "Şifre: …", `:token => "…"`, a row of a table.
pub(super) fn values(spots: &mut Spots, line: Range<usize>) {
    let text = spots.text;
    let head = &text[..line.end];
    let mut at = line.start;
    while let Some(next) = head[at..].find([':', '=', '|']) {
        let start = at + next;
        at = match sign(head, start) {
            Err(next) => next,
            Ok(after) => {
                if let Some((name, before)) = name(&head[line.start..start])
                    && !folder(name, &head[after..])
                    && let Some(sort) = sort(name, &before)
                    && let Some(spot) = Value::new(text, name, sort, start).after(after..line.end)
                {
                    spots.hide(spot)
                }
                after
            }
        }
    }
    // "Password" on a line of its own, as a form gives it when it is copied.
    let own = head[line.start..].trim_matches(|c: char| c.is_whitespace() || "#*_`".contains(c));
    if !own.ends_with([':', '=', '|'])
        && own.split(' ').count() <= 3
        && let Some(sort) = sort(own, "")
        && let Some(spot) = Value::new(text, own, sort, line.end).copied(line.end)
    {
        spots.hide(spot)
    }
}
