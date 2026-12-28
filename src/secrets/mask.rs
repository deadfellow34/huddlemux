//! The text that another assistant gets to read. The values of passwords, keys and tokens
//! are hidden and the words around them stay, because a message that is missing as a whole
//! tells nobody how the work goes on. `scan` warns a user who then decides. Nobody has to
//! look at this text before it goes along, so more is hidden here than `scan` finds.
use super::{classify_token, redact, scan};
use std::{borrow::Cow, ops::Range};

mod address;
mod look;
mod named;
mod spoken;
#[cfg(test)]
mod tests;
mod value;
pub(super) use look::hidden;

/// Stands where something was hidden. Markdown would swallow a word in angle brackets.
pub const MARK: &str = "[REDACTED]";

/// The places of a text that are to be hidden, in any order.
struct Spots<'a> {
    text: &'a str,
    all: Vec<Range<usize>>,
}
impl<'a> Spots<'a> {
    fn hide(&mut self, spot: Range<usize>) {
        let words = self.text[spot.clone()].trim();
        if !words.is_empty() && words != MARK {
            self.all.push(spot)
        }
    }
    /// The text with a mark in each of these places.
    fn told(mut self) -> Cow<'a, str> {
        if self.all.is_empty() {
            return Cow::Borrowed(self.text);
        }
        // No mark is glued to the rest of a word, or the next look would take both for a value.
        for spot in &mut self.all {
            spot.end = run(self.text, spot.end, char::is_alphanumeric)
        }
        self.all.sort_by_key(|spot| (spot.start, spot.end));
        let mut out = String::with_capacity(self.text.len());
        let mut done = 0;
        for spot in self.all {
            // One that begins inside of the last one only makes it longer.
            if spot.start > done || out.is_empty() {
                out.push_str(&self.text[done..spot.start]);
                out.push_str(MARK);
            }
            done = done.max(spot.end);
        }
        out.push_str(&self.text[done..]);
        Cow::Owned(out)
    }
}

/// Hides what signs somebody in. The same text comes back if there is nothing of the kind.
pub fn mask(text: &str) -> Cow<'_, str> {
    let mut spots = Spots {
        text,
        all: Vec::new(),
    };
    blocks(&mut spots);
    let told = look::names_a_secret(text);
    let known = KEYS.iter().filter(|(begin, _)| text.contains(begin));
    let known: Vec<_> = known.collect();
    let mut start = 0;
    for whole in text.split_inclusive('\n') {
        let line = start..start + whole.trim_end_matches(['\n', '\r']).len();
        start += whole.len();
        keys(&mut spots, line.clone(), &known);
        let links = address::addresses(&mut spots, line.clone());
        spoken::options(&mut spots, line.clone());
        if told {
            named::values(&mut spots, line.clone());
            spoken::sentences(&mut spots, line.clone());
        }
        unnamed(&mut spots, line, &links);
    }
    agreed(spots.told())
}
/// Hides what `scan` still finds. The two looks must never disagree: the window would ask
/// about a hidden key again.
pub(crate) fn agreed(safe: Cow<'_, str>) -> Cow<'_, str> {
    if scan(&safe).is_empty() {
        return safe;
    }
    let safe = redact(&safe).replace("<REDACTED_PRIVATE_KEY>", MARK);
    Cow::Owned(safe.replace("<REDACTED>", MARK))
}

/// The last place up to `limit` that splits no letter.
pub(crate) fn boundary(text: &str, limit: usize) -> usize {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1
    }
    end
}
/// The end of the run of such letters that begins at `from`.
fn run(text: &str, from: usize, keep: impl Fn(char) -> bool) -> usize {
    let end = text[from..].find(|c| !keep(c));
    end.map_or(text.len(), |n| from + n)
}
/// Where the run begins that ends at `to`.
fn run_back(text: &str, to: usize, keep: impl Fn(char) -> bool) -> usize {
    let kept = text[..to].trim_end_matches(keep);
    kept.len()
}

/// Whole blocks such as private keys, to their end or to that of a text that was cut.
fn blocks(spots: &mut Spots) {
    const BEGIN: &str = "-----BEGIN ";
    const END: &str = "-----END ";
    const LINE: &str = "-----";
    let text = spots.text;
    let mut from = 0;
    while let Some(start) = text[from..].find(BEGIN).map(|i| from + i) {
        let title = start + BEGIN.len();
        let named = run(text, title, |c| c.is_ascii_uppercase() || c == ' ');
        let head = named
            + if text[named..].starts_with(LINE) {
                LINE.len()
            } else {
                0
            };
        let end = match text[head..].find(END).map(|i| head + i + END.len()) {
            Some(tail) => {
                let tail = run(text, tail, |c| c.is_ascii_uppercase() || c == ' ');
                tail + if text[tail..].starts_with(LINE) {
                    LINE.len()
                } else {
                    0
                }
            }
            None if look::armored(&text[head..]) => text.len(),
            // Somebody only speaks of such a line.
            None => head,
        };
        spots.hide(start..end);
        from = end;
    }
}

/// How keys begin that say what they are, and their least length.
const KEYS: [(&str, usize); 44] = [
    ("sk-", 20),
    ("sk_live_", 16),
    ("sk_test_", 16),
    ("rk_live_", 16),
    ("ghp_", 16),
    ("gho_", 16),
    ("ghu_", 16),
    ("ghs_", 16),
    ("ghr_", 16),
    ("github_pat_", 20),
    ("glpat-", 16),
    ("glrt-", 16),
    ("xoxa-", 16),
    ("xoxb-", 16),
    ("xoxp-", 16),
    ("xoxr-", 16),
    ("xoxs-", 16),
    ("xapp-", 16),
    ("AKIA", 20),
    ("ASIA", 20),
    ("AIza", 30),
    ("ya29.", 20),
    ("eyJ", 32),
    ("npm_", 20),
    ("hf_", 20),
    ("whsec_", 16),
    ("AGE-SECRET-KEY-", 20),
    ("tskey-", 16),
    ("gsk_", 20),
    ("xai-", 24),
    ("pplx-", 24),
    ("r8_", 24),
    ("pypi-", 24),
    ("GOCSPX-", 20),
    ("SG.", 30),
    ("dop_v1_", 20),
    ("dckr_pat_", 16),
    ("shpat_", 20),
    ("lin_api_", 20),
    ("ntn_", 24),
    ("sbp_", 24),
    ("figd_", 20),
    ("sntrys_", 24),
    ("ATATT3", 24),
];
/// Whether a word goes on here: "disk-" begins no key. The "n" of a "\n" is no word.
fn inside(before: &str) -> bool {
    let escaped = ["\\n", "\\r", "\\t"]
        .iter()
        .any(|sign| before.ends_with(sign));
    !escaped && before.ends_with(|c: char| c.is_ascii_alphanumeric())
}
/// Keys that are known by their look, also inside of an address or behind a sign.
fn keys(spots: &mut Spots, line: Range<usize>, known: &[&(&str, usize)]) {
    let text = spots.text;
    // As `scan` takes a line apart.
    let apart = |c: char| c.is_whitespace() || "\"'`,;()[]<>".contains(c);
    let mut at = line.start;
    for word in text[line.clone()].split_inclusive(apart) {
        let start = at;
        at += word.len();
        let word = word.trim_end_matches(apart);
        let key = word.trim_matches(['=', ':']);
        // The host rule hides only the name of a Tailscale computer.
        if key.len() >= 16 && !key.contains(HOST) && classify_token(key).is_some() {
            let start = start + word.len() - word.trim_start_matches(['=', ':']).len();
            spots.hide(start..start + key.len())
        }
    }
    for &&(begin, least) in known {
        for (i, _) in text[line.clone()].match_indices(begin) {
            let start = line.start + i;
            let dots = matches!(begin, "ya29." | "eyJ" | "SG.");
            let end = run(&text[..line.end], start + begin.len(), |c| {
                c.is_ascii_alphanumeric() || c == '-' || c == '_' || dots && c == '.'
            });
            let key = text[start..end].trim_end_matches('.');
            let digit = key.contains(|c: char| c.is_ascii_digit());
            if digit && key.len() >= least && !inside(&text[line.start..start]) {
                spots.hide(start..start + key.len())
            }
        }
    }
    bots(spots, line.clone());
    hosts(spots, line.clone());
    identities(spots, line);
}
/// The token of a Telegram bot: its number, a colon and the key.
fn bots(spots: &mut Spots, line: Range<usize>) {
    let text = spots.text;
    for (i, _) in text[line.clone()].match_indices(':') {
        let colon = line.start + i;
        let start = run_back(text, colon, |c| c.is_ascii_digit()).max(line.start);
        let end = run(&text[..line.end], colon + 1, |c| {
            c.is_ascii_alphanumeric() || c == '-' || c == '_'
        });
        if (8..=12).contains(&(colon - start)) && end - colon > 28 {
            spots.hide(start..end)
        }
    }
}
/// A computer in the private network of its owner.
const HOST: &str = ".ts.net";
fn hosts(spots: &mut Spots, line: Range<usize>) {
    let text = spots.text;
    for (i, _) in text[line.clone()].match_indices(HOST) {
        let at = line.start + i;
        let start = run_back(text, at, |c| {
            c.is_ascii_alphanumeric() || c == '-' || c == '.'
        });
        spots.hide(start.max(line.start)..at + HOST.len())
    }
}
/// The key of a person for SSH, with the name behind it.
fn identities(spots: &mut Spots, line: Range<usize>) {
    let text = &spots.text[line.clone()];
    for kind in [
        "ssh-ed25519 ",
        "ssh-rsa ",
        "ssh-dss ",
        "ecdsa-sha2-nistp256 ",
    ] {
        for (i, _) in text.match_indices(kind) {
            let start = i + kind.len();
            if text[start..].starts_with("AAAA") {
                let end = text[start..].find(['"', '\'', '`']);
                let end = end.map_or(text.len(), |n| start + n);
                spots.hide(line.start + start..line.start + end)
            }
        }
    }
}
/// A key without a name. The addresses of pages have such words too.
fn unnamed(spots: &mut Spots, line: Range<usize>, links: &[Range<usize>]) {
    // Some have a "/" in them, and between others stands one.
    for signs in ["-_+", "-_+/"] {
        let apart = |c: char| !(c.is_ascii_alphanumeric() || signs.contains(c));
        let least = if signs.contains('/') { 40 } else { 20 };
        let mut at = line.start;
        for word in spots.text[line.clone()].split_inclusive(apart) {
            let start = at;
            at += word.len();
            let word = word.trim_end_matches(apart);
            let page = || links.iter().any(|link| link.contains(&start));
            if word.len() >= least && look::by_chance(word, signs.as_bytes()) && !page() {
                spots.hide(start..start + word.len())
            }
        }
    }
}
