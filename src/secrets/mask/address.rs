//! Addresses go along. What signs somebody in does not: the password before the host, a key
//! behind the question mark and the secret path of a hook.
use super::{
    Spots,
    look::{fold, hidden, made, random, stand_in},
    named::{Sort, sort},
    run, run_back,
};
use std::ops::Range;

/// Gives the places of the addresses.
pub(super) fn addresses(spots: &mut Spots, line: Range<usize>) -> Vec<Range<usize>> {
    /// They lead to a file of this computer.
    const LOCAL: [&str; 7] = [
        "file",
        "vscode",
        "cursor",
        "zed",
        "idea",
        "antigravity",
        "windsurf",
    ];
    let text = spots.text;
    let mut links = Vec::new();
    let mut from = line.start;
    while let Some(sign) = text[from..line.end].find("://").map(|i| from + i) {
        let scheme = run_back(text, sign, |c| {
            c.is_ascii_alphanumeric() || "+.-".contains(c)
        });
        let scheme = text[scheme.max(from)..sign].to_ascii_lowercase();
        let start = sign + 3;
        let end = start + ending(&text[start..line.end]);
        from = end;
        links.push(start..end);
        if !LOCAL.contains(&scheme.as_str()) {
            let host = account(spots, start..end, line.end);
            let page = run_to(text, host..end, &['/', '?', '#']);
            let query = run_to(text, page..end, &['?', '#']);
            let host = &text[host..page];
            path(spots, host, page..query);
            queries(spots, known(host), query..end)
        }
    }
    accounts(spots, line);
    links
}
fn run_to(text: &str, range: Range<usize>, signs: &[char]) -> usize {
    let found = text[range.clone()].find(signs);
    found.map_or(range.end, |n| range.start + n)
}
/// Where an address ends in a sentence, in quotes or in a link of Markdown.
fn ending(rest: &str) -> usize {
    let mut open = 0_i32;
    let end = rest.find(|c: char| {
        open += i32::from("([{".contains(c)) - i32::from(")]}".contains(c));
        open < 0 || c.is_whitespace() || "\"'`<>|\\”’".contains(c)
    });
    let whole = &rest[..end.unwrap_or(rest.len())];
    whole
        .trim_end_matches(['.', ',', ';', ':', '!', '?', '*'])
        .len()
}

/// Hides the password in front of the host and gives the place of the host.
fn account(spots: &mut Spots, url: Range<usize>, line: usize) -> usize {
    // A quote in a password looks like the end of the address.
    let all = run(&spots.text[..line], url.start, |c| !c.is_whitespace());
    let text = &spots.text[url.start..all];
    let place = text.find(['/', '?', '#']).unwrap_or(text.len());
    let place = place.min(url.len());
    let at = text[..place].rfind('@').or_else(|| {
        // So does a sign in it like the end of the host.
        let (_, port) = text[..place].split_once(':')?;
        let odd = !port.bytes().all(|b| b.is_ascii_digit());
        text.rfind('@').filter(|_| odd)
    });
    let Some(at) = at else {
        return url.start;
    };
    let (name, password) = match text[..at].split_once(':') {
        Some((name, password)) => (name, password),
        None => (&text[..at], ""),
    };
    if !stand_in(password) && !hidden(password) {
        spots.hide(url.start + at - password.len()..url.start + at)
    }
    if made(name, 12) && !hidden(name) {
        spots.hide(url.start..url.start + name.len())
    }
    (url.start + at + 1).min(url.end)
}
/// `name:password@host` without a scheme.
fn accounts(spots: &mut Spots, line: Range<usize>) {
    /// Nobody has a longer password, and a line of nothing but these signs takes no time.
    const LONGEST: usize = 200;
    /// What stands in front of an address for mail or of a package.
    const LABELS: [&str; 15] = [
        "mailto",
        "acct",
        "mail",
        "email",
        "e-mail",
        "e-posta",
        "eposta",
        "from",
        "to",
        "cc",
        "bcc",
        "user",
        "kullanici",
        "npm",
        "jsr",
    ];
    let text = spots.text;
    for (i, _) in text[line.clone()].match_indices('@') {
        let at = line.start + i;
        let near = text[line.start..at].char_indices().rev().take(LONGEST);
        let own = near.take_while(|(_, c)| !c.is_whitespace() && !"\"'`<>()[],;=".contains(*c));
        let start = own.last().map_or(at, |(i, _)| line.start + i);
        let Some((name, password)) = text[start..at].split_once(':') else {
            continue;
        };
        let user = |c: char| c.is_alphanumeric() || "._-".contains(c);
        let named = !name.is_empty() && name.chars().all(user) && !LABELS.contains(&&*fold(name));
        let shown = password.contains(['/', '\\']) || stand_in(password) || hidden(password);
        if named && !shown && computer(&text[at + 1..line.end], made(password, 4)) {
            spots.hide(at - password.len()..at)
        }
    }
}
/// Whether a computer has such a name. One without a dot can be the version of a package.
fn computer(rest: &str, sure: bool) -> bool {
    let name = &rest[..run(rest, 0, |c| c.is_ascii_alphanumeric() || ".-".contains(c))];
    let numbers = name
        .split('.')
        .filter(|part| part.parse::<u8>().is_ok())
        .count();
    let named = name.starts_with(|c: char| c.is_ascii_alphabetic());
    let digest = rest.starts_with("sha256:");
    !digest && (numbers == 4 || named && (sure || name.contains('.') || name == "localhost"))
}

/// Places where the long names of pages are no secrets.
const KNOWN: [&str; 14] = [
    "figma.com",
    "google.com",
    "youtube.com",
    "youtu.be",
    "github.com",
    "gitlab.com",
    "notion.so",
    "notion.site",
    "miro.com",
    "canva.com",
    "spotify.com",
    "claude.ai",
    "chatgpt.com",
    "docs.rs",
];
/// Whoever knows the address behind such a word can use it.
const DOORS: [&str; 10] = [
    "reset", "invite", "verify", "confirm", "magic", "activate", "password", "token", "secret",
    "sifre",
];
fn known(host: &str) -> bool {
    let host = host.split(':').next().unwrap_or_default();
    let place = |name: &&str| {
        let rest = host.strip_suffix(*name);
        // A script there does what the one says who has its address.
        rest.is_some_and(|rest| rest.is_empty() || rest.ends_with('.') && rest != "script.")
    };
    KNOWN.iter().any(place)
}
fn path(spots: &mut Spots, host: &str, page: Range<usize>) {
    let text = spots.text;
    let known = known(host);
    // What opens a door has letters among digits, or a long number. A title has words and years.
    let odd = |part: &str| {
        let year = |word: &str| word.len() < 12 && word.bytes().all(|b| b.is_ascii_digit());
        part.len() >= 12 && part.split('-').any(|word| made(word, 4) && !year(word))
    };
    let mut at = page.start;
    let (mut hook, mut door, mut first) = (false, false, true);
    for part in text[page.clone()].split_inclusive('/') {
        let start = at;
        at += part.len();
        let part = part.trim_end_matches('/');
        if part.is_empty() {
            continue;
        }
        if host.starts_with("hooks.") && !first || hook && odd(part) {
            // All of it together is the key.
            return spots.hide(start..page.end);
        }
        if door && odd(part) || !known && random(part, 20) {
            spots.hide(start..start + part.len())
        }
        let own = fold(part);
        hook = own.contains("webhook");
        door = DOORS.iter().any(|word| own.contains(word));
        first = false
    }
}
/// `?name=value&…`, also behind a "#".
fn queries(spots: &mut Spots, known: bool, all: Range<usize>) {
    const NAMES: [&str; 9] = [
        "key",
        "sig",
        "signature",
        "auth",
        "code",
        "otp",
        "ticket",
        "session",
        "invite",
    ];
    let text = spots.text;
    let mut at = all.start;
    for part in text[all].split_inclusive(['?', '#', '&', ';']) {
        let start = at;
        at += part.len();
        let pair = part.trim_end_matches(['?', '#', '&', ';']);
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        let own = fold(name);
        let own = own.rsplit(['-', '_']).next().unwrap_or_default();
        let hides = match sort(name, "") {
            Some(Sort::Word | Sort::Token | Sort::Header) => true,
            _ => NAMES.contains(&own) && made(value, 8) || !known && random(value, 16),
        };
        if hides && !stand_in(value) && !hidden(value) {
            spots.hide(start + name.len() + 1..start + pair.len())
        }
    }
}
