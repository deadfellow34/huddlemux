//! How a password or a key looks, and what only stands in the place of one.
use super::MARK;

/// Lower case without Turkish signs: "ŞİFRE" and "sifre" are the same word.
pub(super) fn fold(text: &str) -> String {
    let plain = |c: char| match c {
        'İ' | 'I' | 'ı' => 'i',
        'Ş' | 'ş' => 's',
        'Ğ' | 'ğ' => 'g',
        'Ü' | 'ü' => 'u',
        'Ö' | 'ö' => 'o',
        'Ç' | 'ç' => 'c',
        c => c.to_lowercase().next().unwrap_or(c),
    };
    text.chars().map(plain).collect()
}
/// Whether a text speaks of such things at all. Most do not, and need no closer look.
pub(super) fn names_a_secret(text: &str) -> bool {
    const STEMS: [&str; 19] = [
        "pass",
        "pwd",
        "secret",
        "token",
        "key",
        "credential",
        "bearer",
        "authorization",
        "cookie",
        "session",
        "jwt",
        "otp",
        "pin",
        "sig",
        "sifre",
        "parola",
        "anahtar",
        "gizli",
        "auth",
    ];
    let text = fold(text);
    STEMS.iter().any(|stem| text.contains(stem))
}

/// Words that say something about a value instead of being one.
const PLAIN: [&str; 78] = [
    "true",
    "false",
    "null",
    "nil",
    "none",
    "undefined",
    "unset",
    "empty",
    "blank",
    "required",
    "optional",
    "string",
    "str",
    "text",
    "number",
    "int",
    "integer",
    "bool",
    "boolean",
    "any",
    "unknown",
    "void",
    "bytes",
    "varchar",
    "char",
    "uuid",
    "object",
    "array",
    "list",
    "option",
    "vec",
    "yes",
    "no",
    "on",
    "off",
    "hidden",
    "redacted",
    "masked",
    "password",
    "invalid",
    "wrong",
    "missing",
    "evet",
    "hayir",
    "yok",
    "var",
    "bos",
    "zorunlu",
    "gerekli",
    "istege",
    "gizli",
    "metin",
    "sayi",
    "yanlis",
    "dogru",
    "hatali",
    "eksik",
    "not",
    "a",
    "an",
    "the",
    "too",
    "correct",
    "incorrect",
    "stored",
    "hashed",
    "encrypted",
    "being",
    "still",
    "now",
    "also",
    "in",
    "never",
    "always",
    "default",
    "value",
    "input",
    "data",
];
/// Ways to hide, sign or write something have digits too: "argon2id", "SHA-256".
fn method(word: &str) -> bool {
    const NAMES: [&str; 18] = [
        "sha", "md", "argon", "argonid", "pbkdf", "base", "utf", "aes", "aesgcm", "hs", "rs", "es",
        "ed", "rsa", "oauth", "http", "ipv", "arm",
    ];
    const SIZES: [&str; 22] = [
        "1", "2", "3", "4", "5", "6", "8", "16", "32", "58", "62", "64", "85", "8664", "128",
        "192", "256", "384", "512", "2048", "4096", "25519",
    ];
    let own = word.replace(['-', '_'], "");
    let name = own.replace(|c: char| c.is_ascii_digit(), "");
    let size = own.replace(|c: char| !c.is_ascii_digit(), "");
    NAMES.contains(&name.as_str()) && SIZES.contains(&size.as_str())
}
/// Parts of sentences about what a password has to be.
const RULES: [&str; 20] = [
    "karakter",
    "character",
    "alan",
    "field",
    "input",
    "zorun",
    "requir",
    "option",
    "istege",
    "hash",
    "reset",
    "sifirla",
    "en az",
    "at least",
    "minimum",
    "belirle",
    "gecer",
    "valid",
    "unut",
    "forgot",
];
/// Whether these words describe a password.
pub(super) fn rules(words: &str) -> bool {
    let words = fold(words);
    RULES.iter().any(|rule| words.contains(rule))
}

/// A name in a program, as in `user.password` or `readToken`.
pub(super) fn identifier(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}
/// The same without a digit, so that it is hardly a password.
fn variable(word: &str) -> bool {
    let word = word.strip_prefix("env:").unwrap_or(word);
    identifier(word) && !word.contains(|c: char| c.is_ascii_digit())
}
/// What stands where a value will be: a variable, a placeholder, a type, a word about it.
pub(super) fn stand_in(value: &str) -> bool {
    let value = value.trim_matches(|c: char| c.is_whitespace() || ",;.)}]".contains(c));
    let own = fold(value);
    let begins = ["your", "${", "$(", "{{", "%("];
    let rest = |sign: char| value.strip_prefix(sign);
    value.is_empty()
        || PLAIN.contains(&own.as_str())
        || method(&own)
        || begins.iter().any(|begin| own.starts_with(begin))
        || value.chars().all(|c| "*.…xX•_-{[(?".contains(c))
        || rest('<').is_some_and(|name| name.ends_with('>'))
        || rest('&').is_some_and(|kind| kind.starts_with('\'') || identifier(kind))
        || rest('$').is_some_and(variable)
        || rest('{').is_some_and(|name| name.split('.').all(variable))
        || rest('%').is_some_and(|name| name.len() <= 2 || name.ends_with('%'))
}
/// A part of a program that gets the value from somewhere else.
pub(super) fn expression(value: &str, secret: impl Fn(&str) -> bool) -> bool {
    const ROOTS: [&str; 12] = [
        "process", "os", "env", "self", "this", "config", "cfg", "settings", "req", "secrets",
        "props", "state",
    ];
    let value = value.trim_end_matches([',', ';', '.', '?', '}', ']']);
    let call = value.find('(').is_some_and(|i| {
        let name = value[..i].trim_end_matches('!');
        let closes = value[i..].contains(')') || value.ends_with('(');
        closes
            && name
                .split(['.', ':'])
                .all(|part| part.is_empty() || identifier(part))
    });
    let parts: Vec<_> = value.trim_end_matches(')').split('.').collect();
    let path = parts.len() > 1
        && parts.iter().all(|part| identifier(part))
        && (ROOTS.contains(&parts[0]) || secret(parts[parts.len() - 1]));
    call || path || value.contains("::")
}
/// `DATABASE_URL=`, `server.port=80` or a comment: the next line of a file with settings. A
/// key that ends in "=" has letters of both sizes.
pub(super) fn setting(line: &str) -> bool {
    let named = line.split_once('=').is_some_and(|(name, _)| {
        let letters = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
        let size = |size: fn(&char) -> bool| name.chars().any(|c| size(&c));
        let both = size(char::is_ascii_uppercase) && size(char::is_ascii_lowercase);
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(letters)
            && (!both || name.contains('.'))
    });
    named || line.starts_with(['#', ';']) || line.starts_with("//")
}
/// `event.target.value`
pub(super) fn chain(value: &str) -> bool {
    let value = value.trim_end_matches([',', ';', ')', '}', ']']);
    value.split('.').count() > 2 && value.split('.').all(variable)
}
/// `src/token2.rs` and `auth2.rs` tell where something is.
pub(super) fn path(value: &str) -> bool {
    let file = value.rsplit_once('.').is_some_and(|(name, kind)| {
        let named = name
            .chars()
            .all(|c| c.is_alphanumeric() || "_-./".contains(c));
        named && (2..=5).contains(&kind.len()) && kind.bytes().all(|b| b.is_ascii_lowercase())
    });
    let folders = value.contains('/')
        && !key(value)
        && !value.ends_with('=')
        && !value.split('/').any(|part| random(part, 12));
    file || folders
}
/// A count, such as that of the tokens of a message.
pub(super) fn count(value: &str) -> bool {
    let value = value.trim_matches(|c: char| "~≈<>$€₺+-,;.)}]".contains(c));
    let digits = value.trim_end_matches(['k', 'K', 'm', 'M', 'b', 'B', '%']);
    let signs = |c: char| c.is_ascii_digit() || ".,_/ ".contains(c);
    let day = value.split('-').map(str::len).eq([4, 2, 2]);
    digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.len() + 2 >= value.len()
        && (digits.chars().all(signs) || day && value.chars().all(|c| signs(c) || c == '-'))
}
/// "v2.0", "0.23.1", "28.12.2026" and "10.0.0.4".
fn version(word: &str) -> bool {
    let own = word.trim_start_matches(['v', 'V']);
    let dots = own.matches('.').count();
    own.chars().all(|c| c.is_ascii_digit() || c == '.') && (own.len() < word.len() || dots > 1)
}

/// Nobody writes such a word in a sentence: digits or signs among letters, or a long number.
pub(super) fn made(word: &str, least: usize) -> bool {
    let all = word.chars().count();
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    let signs = word.contains(|c| "!@#$%^&*+=~".contains(c));
    let mixed = letters > 0 && (digits > 0 || signs) || letters == 0 && digits >= 4;
    all >= least && mixed && !version(word)
}
/// The same with so many kinds of letters that it cannot be a name or a version either.
pub(super) fn strong(word: &str) -> bool {
    // "#ff5733", "~3000ms" and "$name2" begin with their sign.
    let sign = |(i, c): (usize, char)| i > 0 && "!@#$^&*~".contains(c);
    let kinds = word.contains(char::is_alphabetic)
        && word.contains(|c: char| c.is_ascii_digit())
        && word.char_indices().any(sign);
    // "ada@ornek.com" and "node@20"
    let after = word.split_once('@').map(|(_, rest)| rest);
    let place = after.is_some_and(|rest| rest.contains('.') || rest.len() <= 2);
    let code = word.contains(|c| "=/\\:()<>{}[]|".contains(c));
    !code && !place && word.chars().count() >= 6 && (kinds || random(word, 8))
}
/// Letters and digits by chance. Names of a program change between them less often, and
/// those of a product or a release only at their hyphens.
pub(super) fn random(word: &str, least: usize) -> bool {
    word.len() >= least && by_chance(word, b"-_+")
}
/// A key as programs write it: in hex, with "/" and "+" in it, or by chance.
pub(super) fn key(word: &str) -> bool {
    let own = word.trim_end_matches('=');
    let hex = own.len() >= 32 && own.bytes().all(|b| b.is_ascii_hexdigit());
    // Those of Amazon have this length, and few turns in the one that everybody shows.
    let letters = |b: u8| b.is_ascii_alphanumeric() || b == b'/' || b == b'+';
    let amazon = own.len() == 40 && own.bytes().all(letters) && own.contains(char::is_uppercase);
    let digit = own.contains(|c: char| c.is_ascii_digit());
    hex || random(own, 16) || own.len() >= 40 && by_chance(own, b"-_+/") || amazon && digit
}
pub(super) fn by_chance(word: &str, signs: &[u8]) -> bool {
    const DIGIT: usize = 2;
    const SIGN: usize = 3;
    let kind = |b: u8| match b {
        b'a'..=b'z' => 0,
        b'A'..=b'Z' => 1,
        b'0'..=b'9' => DIGIT,
        _ => SIGN,
    };
    let word = word.trim_end_matches('=').as_bytes();
    if !word
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || signs.contains(b))
    {
        return false;
    }
    let mut counts = [0; 4];
    word.iter().for_each(|b| counts[kind(*b)] += 1);
    let pairs = word.windows(2).map(|w| (kind(w[0]), kind(w[1])));
    let turns: Vec<_> = pairs
        .filter(|(a, b)| a != b && *a != SIGN && *b != SIGN)
        .collect();
    let digits = turns
        .iter()
        .filter(|(a, b)| *a == DIGIT || *b == DIGIT)
        .count();
    let all = word.len() - counts[SIGN];
    let often = turns.len() * 2 >= all || digits >= 4 && turns.len() * 5 >= all * 2;
    counts[..SIGN].iter().all(|n| *n >= 2) && often
}
/// Whether a block goes on behind its first line, so that this is no mere mention.
pub(super) fn armored(rest: &str) -> bool {
    let mut words = rest.split(|c: char| !(c.is_ascii_alphanumeric() || "+/=".contains(c)));
    // "\n" in a string leaves an "n" in front of the first line.
    words.find(|word| word.len() > 1).is_some_and(|word| {
        word.len() >= 16
            && word.contains(|c: char| c.is_ascii_uppercase())
            && word.contains(|c: char| c.is_ascii_lowercase())
    })
}
/// Whether something is hidden here already.
pub(in crate::secrets) fn hidden(rest: &str) -> bool {
    rest.strip_prefix(MARK)
        .is_some_and(|more| !more.starts_with(char::is_alphanumeric))
}
