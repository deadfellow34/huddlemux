//! `curl` looks at an address, and with the right option it writes any file or sends one away.
//! Each version of it knows more of those, so the harmless ones are named here and every other
//! one is asked about. A rule without an address counts for all of the web, and one that names
//! an address only for that.
use super::{super::shell, hides};

/// Harmless options without a value: the letters, and those of a whole word.
const LETTERS: &str = "#01246fgGiIkLNqsSvV";
const WORDS: [&str; 26] = [
    "--compressed",
    "--disable",
    "--fail",
    "--fail-with-body",
    "--get",
    "--globoff",
    "--head",
    "--http1.0",
    "--http1.1",
    "--http2",
    "--include",
    "--insecure",
    "--ipv4",
    "--ipv6",
    "--location",
    "--no-buffer",
    "--no-progress-meter",
    "--path-as-is",
    "--progress-bar",
    "--retry-connrefused",
    "--show-error",
    "--silent",
    "--tlsv1.2",
    "--tlsv1.3",
    "--verbose",
    "--version",
];
/// Options with a value that `harmless` can judge, by their letter if they have one.
const VALUED: [(&str, char); 13] = [
    ("--connect-timeout", ' '),
    ("--header", 'H'),
    ("--max-redirs", ' '),
    ("--max-time", 'm'),
    ("--output", 'o'),
    ("--range", 'r'),
    ("--referer", 'e'),
    ("--request", 'X'),
    ("--retry", ' '),
    ("--retry-delay", ' '),
    ("--retry-max-time", ' '),
    ("--user-agent", 'A'),
    ("--write-out", 'w'),
];
/// Stands for an option of the rule that is not known here. It may have a value.
const UNKNOWN: char = '?';

/// Whether what follows the rule does more than to look at an address of the web.
pub(super) fn reach(rule: &str, rest: &str) -> bool {
    let (own, told) = (shell::commands(rule, 0), shell::commands(rest, 0));
    // For some shells a `#` begins no comment, and the reader leaves empty words out.
    let lost = |w: &str| w.starts_with('#') || w.chars().all(|c| "'\"".contains(c));
    let lost = rest.split_whitespace().any(lost);
    let ([own], [told], false) = (&own[..], &told[..], lost) else {
        return true;
    };
    let curl = own
        .words
        .iter()
        .position(|w| shell::program(&w.low) == "curl");
    let own = own.words.iter().skip(curl.map_or(0, |at| at + 1));
    let words = own.map(|w| (&*w.raw, true));
    let words = words.chain(told.words.iter().map(|w| (&*w.raw, false)));
    let (mut named, mut open) = (false, None);
    for (word, own) in words {
        let option = word.starts_with('-');
        match open.take() {
            Some(UNKNOWN) if option => {}
            Some(UNKNOWN) if !own => return true,
            Some(UNKNOWN) => {
                named |= word.contains("://") || word.starts_with("localhost");
                continue;
            }
            Some(letter) if own || harmless(letter, word) => continue,
            Some(_) => return true,
            None => {}
        }
        match read(word) {
            _ if !option && own => named = true,
            _ if !option && (named || !web(word)) => return true,
            _ if !option => {}
            Some((_, None)) => {}
            Some((letter, Some(""))) => open = Some(letter),
            Some((letter, Some(value))) if own || harmless(letter, value) => {}
            None if own => open = Some(UNKNOWN),
            _ => return true,
        }
    }
    false
}
/// The option with a value at the end of a word, and the value if it stands there too. None for
/// an option that is not known to be harmless.
fn read(word: &str) -> Option<(char, Option<&str>)> {
    if word.starts_with("--") {
        let valued = VALUED.iter().find(|(name, _)| *name == word);
        let valued = valued.map(|(_, letter)| (*letter, Some("")));
        return valued.or_else(|| WORDS.contains(&word).then_some((' ', None)));
    }
    let letters = word.strip_prefix('-').filter(|all| !all.is_empty())?;
    let (at, letter) = letters
        .char_indices()
        .find(|(_, c)| !LETTERS.contains(*c))
        .unzip();
    let Some((at, letter)) = at.zip(letter) else {
        return Some((' ', None));
    };
    let known = letter != ' ' && VALUED.iter().any(|(_, known)| *known == letter);
    known.then(|| (letter, Some(&letters[at + letter.len_utf8()..])))
}
fn harmless(letter: char, value: &str) -> bool {
    let bare: String = value.chars().filter(|c| !hides(*c)).collect();
    // No option may stand in it, nor where another shell parts it.
    let mut parts = bare.split(|c: char| c.is_whitespace() || c == ',');
    if parts.any(|part| part.starts_with('-') && part.contains(|c: char| c != '-')) {
        return false;
    }
    match letter {
        'o' => value == "/dev/null" || cfg!(windows) && value.eq_ignore_ascii_case("nul"),
        'X' => matches!(value, "GET" | "HEAD" | "OPTIONS"),
        // Behind the sign stands a file, and `%output{x}` writes one.
        'w' => !bare.starts_with('@') && !bare.to_lowercase().contains("%output"),
        'H' => !bare.starts_with('@'),
        _ => true,
    }
}
fn web(address: &str) -> bool {
    let plain = |address: &str| {
        // One `/` is enough for it.
        let scheme = address.split_once(":/").map(|(scheme, _)| scheme);
        let scheme = scheme.filter(|s| s.bytes().all(|b| b.is_ascii_alphanumeric()));
        !address.starts_with(['-', '@'])
            && scheme.is_none_or(|s| ["http", "https"].contains(&&*s.to_lowercase()))
    };
    // For PowerShell a comma parts words, and `cmd` does not know every quote.
    !address.contains(hides)
        && !address.contains(char::is_whitespace)
        && address.split(',').all(plain)
}
