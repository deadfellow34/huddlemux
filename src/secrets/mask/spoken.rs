//! Passwords and keys in a sentence, without a sign between them and the name.
use super::{
    MARK, Spots,
    look::{count, expression, fold, identifier, made, path, stand_in, strong},
    named::{Sort, is_secret, sort},
};
use std::ops::Range;

/// A word of a line, without the quotes and the signs of a sentence around it.
#[derive(Clone, Copy)]
pub(super) struct Word<'a> {
    pub(super) at: usize,
    pub(super) text: &'a str,
    /// With the signs around it.
    pub(super) whole: &'a str,
    quote: Option<char>,
}
impl Word<'_> {
    fn new(at: usize, whole: &str) -> Word<'_> {
        // `VARCHAR(255)` needs its own.
        let closes = |c| ",;.:!?".contains(c) || c == ')' && !whole.contains('(');
        let quotes = |c| "\"'`“”*".contains(c);
        let own = whole.trim_end_matches(closes);
        let start = own.trim_start_matches(|c| quotes(c) || c == '(');
        let from = own.len() - start.len();
        let text = start.trim_end_matches(quotes);
        let quote = own[..from]
            .chars()
            .next_back()
            .filter(|_| text.len() < start.len());
        // An exclamation mark can belong to a password.
        let loud = whole.ends_with('!') && quote.is_none();
        Word {
            at: at + from,
            text: if loud { &whole[from..] } else { text },
            whole,
            quote,
        }
    }
    pub(super) fn spot(&self) -> Range<usize> {
        self.at..self.at + self.text.len()
    }
    /// Whether a sentence or a part of it ends here.
    fn ends(&self) -> bool {
        self.whole.ends_with([',', '.', ';', '!'])
    }
}
pub(super) fn words(text: &str, line: Range<usize>) -> Vec<Word<'_>> {
    let mut at = line.start;
    let mut all = Vec::new();
    for whole in text[line].split_inclusive(char::is_whitespace) {
        let word = whole.trim_end();
        if !word.is_empty() {
            all.push(Word::new(at, word))
        }
        at += whole.len()
    }
    all
}

/// "The password is …", "şifreyi … yaptım", "API key …" and "Bearer …".
pub(super) fn sentences(spots: &mut Spots, line: Range<usize>) {
    let words = words(spots.text, line);
    let mut speaks = false;
    let mut before = String::new();
    for (i, word) in words.iter().enumerate() {
        let own = word.text.split(['\'', '’']).next().unwrap_or_default();
        let name = fold(own);
        let sort = match name.as_str() {
            "bearer" | "basic" => Some(Sort::Token),
            _ => sort(own, &before),
        };
        before = name;
        speaks |= sort == Some(Sort::Word);
        // What comes after a sign was looked at before.
        if !word.whole.ends_with([':', '=', '.', ',', ';'])
            && let Some(sort @ (Sort::Word | Sort::Token)) = sort
            && let Some(spot) = told(&words[..i], &words[i + 1..], sort)
        {
            spots.hide(spot)
        }
    }
    for word in words.iter().filter(|_| speaks) {
        // "ada:hunter2"
        let account = word.text.split_once(':').filter(|(name, value)| {
            let plain = value
                .chars()
                .all(|c| c.is_alphanumeric() || "!@#$*".contains(c));
            let named = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric());
            named && plain && value.starts_with(char::is_alphabetic) && made(value, 6)
        });
        if let Some((_, value)) = account {
            spots.hide(word.spot().end - value.len()..word.spot().end)
        } else if strong(word.text) && !is_secret(word.text) {
            spots.hide(word.spot())
        }
    }
}
/// The value that a sentence tells between a name and `rest`.
fn told(before: &[Word], rest: &[Word], sort: Sort) -> Option<Range<usize>> {
    const LINKS: [&str; 8] = ["is", "was", "to", "as", "su", "sudur", "olarak", "this"];
    const SETS: [&str; 7] = [
        "set", "sets", "change", "changed", "reset", "update", "updated",
    ];
    /// How a password is, not which one.
    const STATES: [&str; 12] = [
        "visible",
        "weak",
        "strong",
        "secure",
        "safe",
        "long",
        "short",
        "same",
        "different",
        "ok",
        "okay",
        "plaintext",
    ];
    let link = |word: &&Word| LINKS.contains(&fold(word.whole).as_str());
    let links = rest.iter().take_while(link).count();
    let word = rest.get(links)?;
    let value = word.text;
    let pair = value
        .split_once('=')
        .is_some_and(|(name, value)| identifier(name) && !value.trim_start_matches('=').is_empty());
    if pair
        || stand_in(value)
        || value.contains(MARK)
        || is_secret(value)
        || expression(value, is_secret)
    {
        return None;
    }
    let looks = made(value, 4) && !path(value);
    if sort == Sort::Token {
        let digits = value.bytes().filter(u8::is_ascii_digit).count();
        let hides = looks && digits >= 3 && value.len() >= 8 && !count(value);
        return hides.then(|| word.spot());
    }
    // Names of a program stand between "`" everywhere.
    let quoted = word.quote.is_some_and(|quote| links > 0 || quote != '`') && !path(value);
    let is = links > 0
        // "is butterfly." but not "is not the one that …".
        && (links + 1 == rest.len() || word.ends())
        && match fold(rest[0].whole).as_str() {
            "is" | "was" => true,
            "to" => {
                let near = before.iter().rev().take(4);
                near.map(|word| fold(word.text)).any(|word| SETS.contains(&word.as_str()))
            }
            _ => false,
        };
    let plain = fold(value);
    let state = STATES.contains(&plain.as_str()) || plain.ends_with("ed") || plain.ends_with("ing");
    (looks || quoted || is && !state).then(|| word.spot())
}
