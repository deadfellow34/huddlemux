//! A short name for a chat that has none of its own: what the user wrote first, without the
//! greeting, the path or the log that came with it. It is made here, no assistant is asked.
use crate::model;

/// A name has no more words and letters.
const WORDS: usize = 6;
const LETTERS: usize = 48;
/// So much of a message is looked at. What matters stands in front.
const LINES: usize = 60;
const TEXT: usize = 6000;

/// Said to anybody before the matter itself. Compared without the marks of Turkish letters.
const GREETINGS: &[&str] = &[
    "merhaba",
    "merhabalar",
    "selam",
    "selamlar",
    "slm",
    "mrb",
    "hey",
    "hi",
    "hello",
    "gunaydin",
    "iyi aksamlar",
    "iyi gunler",
    "iyi geceler",
    "iyi calismalar",
    "kolay gelsin",
    "nasilsin",
    "naber",
    "good morning",
    "good evening",
    "good afternoon",
    "claude",
    "codex",
    "hocam",
    "dostum",
    "arkadasim",
    "abi",
    "kanka",
    "there",
];
/// Said around a request. The name is what is asked for.
const AROUND: &[&str] = &[
    "lutfen",
    "rica etsem",
    "bir sey soracagim",
    "bir sorum var",
    "sana bir sorum var",
    "bana yardim et",
    "yardim eder misin",
    "yardimci olur musun",
    "simdi",
    "peki",
    "tamam",
    "tamamdir",
    "evet",
    "hayir",
    "sey",
    "ok",
    "okay",
    "please",
    "can you please",
    "can you",
    "could you please",
    "could you",
    "would you",
    "i want you to",
    "i would like you to",
    "i need you to",
    "i need",
    "i want to",
    "i have a question",
    "help me",
    "help me to",
    "so",
    "well",
    "now",
    "yes",
    "no",
    "thanks",
    "tesekkurler",
    "tesekkur ederim",
    "sagol",
];
/// A name does not end with one of these.
const OPEN: &[&str] = &[
    "ve", "ile", "icin", "bir", "bu", "su", "o", "de", "da", "ki", "ya", "veya", "ama", "gibi",
    "her", "en", "cok", "daha", "olan", "the", "a", "an", "to", "of", "and", "or", "in", "on",
    "with", "for", "from", "that", "this", "is", "are", "my", "your", "at", "by", "as", "but",
];

/// The name of a chat that begins with this message.
pub fn of(text: &str) -> String {
    short(text).unwrap_or_else(|| model::title(text))
}
/// The name, and the words it was made of where they say more.
pub(crate) fn both(text: &str) -> (String, String) {
    let (name, whole) = (of(text), model::title(text));
    let first = if name == whole { String::new() } else { whole };
    (name, first)
}

fn short(text: &str) -> Option<String> {
    let text = crate::handoff::own(crate::handoff::new_message(text)).trim();
    // A command is its own name.
    if text.starts_with('/') && !text.split_whitespace().next()?[1..].contains(['/', '\\']) {
        return cut(text.lines().next()?);
    }
    let end = text
        .char_indices()
        .nth(TEXT)
        .map_or(text.len(), |(at, _)| at);
    let mut spare = None;
    for line in prose(&text[..end]) {
        for clause in clauses(&line) {
            let clause = bare(&clause);
            let words = clause.split_whitespace().count();
            let Some(name) = cut(clause) else {
                continue;
            };
            if words >= 2 && name.contains(' ') {
                return Some(name);
            }
            // One word says little, but it is better than nothing.
            spare.get_or_insert(name);
        }
    }
    spare
}
/// The lines that somebody has written, without what was pasted between them.
fn prose(text: &str) -> impl Iterator<Item = String> + '_ {
    let mut fenced = false;
    let lines = text.lines().take(LINES).filter_map(move |line| {
        let line = line.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            fenced = !fenced;
            return None;
        }
        let line = line.trim_start_matches(['#', '>', '*', '-', '•', ' ']);
        let numbered = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let line = match numbered.strip_prefix(['.', ')']) {
            Some(rest) if rest.starts_with(' ') => rest,
            _ => line,
        };
        (!fenced && !pasted(line)).then(|| plain(line))
    });
    lines.filter(|line| !line.is_empty())
}
/// A line of a log, of code or of a table, and no sentence.
fn pasted(line: &str) -> bool {
    let starts = |c: &[char]| line.starts_with(c);
    let letters = line
        .chars()
        .filter(|c| c.is_alphabetic() || *c == ' ')
        .count();
    let all = line.chars().count();
    let first = line.split_whitespace().next().unwrap_or("");
    let stamp = first.len() >= 5
        && first.starts_with(|c: char| c.is_ascii_digit())
        && first.contains([':', '-'])
        && !first.contains(char::is_alphabetic);
    let trace = [
        "at ",
        "File \"",
        "Traceback",
        "warning:",
        "error:",
        "error[",
        "npm ERR",
    ];
    all == 0
        || starts(&['<', '{', '}', '[', '|', '$', '%', '='])
        || line.ends_with(['{', ';', '\\'])
        || stamp
        || trace.iter().any(|word| line.starts_with(word))
        || all >= 12 && letters * 10 < all * 7
}
/// The line without addresses, and with files instead of the ways to them.
fn plain(line: &str) -> String {
    let word = |word: &str| -> Option<String> {
        let marks = |c: char| matches!(c, '`' | '*' | '"' | '“' | '”' | '(' | ')' | '\'');
        let bare = word.trim_matches(marks);
        if bare.contains("://") || bare.starts_with("www.") {
            return None;
        }
        let bare = bare.strip_prefix('@').unwrap_or(bare);
        // “ve/veya” is no way to a file.
        let ways = bare.matches(['/', '\\']).count();
        let path = ways > 1 || ways == 1 && (bare.contains('.') || bare.starts_with(['/', '~']));
        if !path {
            return Some(bare.to_owned());
        }
        let file = bare.trim_end_matches(['/', '\\', ',', '.', ':']);
        let file = file.rsplit(['/', '\\']).next().unwrap_or("");
        let own = file.contains('.') && file.chars().count() <= 28;
        own.then(|| file.to_owned())
    };
    let words = line.split_whitespace().filter_map(word);
    words
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
/// The parts between the marks of a sentence. A dot within a word is none.
fn clauses(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let ends = chars.peek().is_none_or(|next| next.is_whitespace());
        match c {
            '.' | ',' | ':' | '!' | '?' | ';' | '…' if ends => all.push(String::new()),
            '!' | '?' => all.push(String::new()),
            '–' | '—' => all.push(String::new()),
            c => all.last_mut().expect("never empty").push(c),
        }
    }
    all.retain(|part| !part.trim().is_empty());
    all
}
fn fold(text: &str) -> String {
    text.chars().flat_map(crate::seek::letters).collect()
}
/// A clause without what is said around it, from its first own word on.
fn bare(clause: &str) -> &str {
    let mut rest = clause.trim();
    'again: loop {
        let words: Vec<_> = rest.split_whitespace().collect();
        // The longest one first: “can you please” before “can you”.
        for n in (1..=words.len().min(5)).rev() {
            let front = fold(&words[..n].join(" "));
            if GREETINGS.contains(&front.as_str()) || AROUND.contains(&front.as_str()) {
                let last = words[n - 1];
                let at = last.as_ptr() as usize - rest.as_ptr() as usize + last.len();
                rest = rest[at..].trim_start();
                continue 'again;
            }
        }
        return rest;
    }
}
/// The first words, so many as fit into a name.
fn cut(clause: &str) -> Option<String> {
    let clause = model::clean(clause);
    let all: Vec<_> = clause.split(' ').filter(|word| !word.is_empty()).collect();
    let mut words: Vec<&str> = all.iter().copied().take(WORDS).collect();
    let long = |words: &[&str]| words.join(" ").chars().count() > LETTERS;
    while words.len() > 1 && long(&words) {
        words.pop();
    }
    if words.len() < all.len() {
        while words.len() > 2
            && words
                .last()
                .is_some_and(|w| OPEN.contains(&fold(w).as_str()))
        {
            words.pop();
        }
    }
    if !words.iter().any(|w| w.contains(char::is_alphanumeric)) {
        return None;
    }
    let mut name = words.join(" ");
    if name.chars().count() > LETTERS {
        name = name.chars().take(LETTERS - 1).chain(['…']).collect()
    }
    Some(capital(&name, &clause))
}
/// With a capital in front, unless the first word is a name of its own kind: a file, a
/// command, a word from code.
fn capital(name: &str, text: &str) -> String {
    let first = name.split(' ').next().unwrap_or("");
    let mut letters = first.chars();
    let own = !first
        .chars()
        .all(|c| c.is_alphabetic() || c == '’' || c == '\'')
        || first.chars().skip(1).any(char::is_uppercase);
    let Some(front) = letters.next().filter(|_| !own) else {
        return name.to_owned();
    };
    let rest = &name[front.len_utf8()..];
    // The capital of this one letter depends on the language. Where nobody knows, it stays.
    let words = fold(text);
    let says = |known: &[&str]| words.split(' ').any(|word| known.contains(&word));
    let front = match front {
        'i' if text.contains(MARKED) || says(&TURKISH) => 'İ',
        'i' if says(&ENGLISH) => 'I',
        'i' => return name.to_owned(),
        front => return front.to_uppercase().chain(rest.chars()).collect(),
    };
    format!("{front}{rest}")
}
const MARKED: [char; 12] = ['ç', 'ğ', 'ı', 'ö', 'ş', 'ü', 'Ç', 'Ğ', 'İ', 'Ö', 'Ş', 'Ü'];
const TURKISH: [&str; 14] = [
    "bir",
    "bu",
    "ve",
    "ile",
    "icin",
    "var",
    "yok",
    "ne",
    "nasil",
    "mi",
    "istiyorum",
    "olsun",
    "ekle",
    "yap",
];
const ENGLISH: [&str; 16] = [
    "the", "a", "an", "to", "of", "and", "in", "for", "with", "is", "it", "on", "my", "this", "i",
    "from",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_what_the_message_is_about() {
        for (text, name) in [
            (
                "Merhaba, kargo ekranında toplam yanlış çıkıyor. Bakar mısın?",
                "Kargo ekranında toplam yanlış çıkıyor",
            ),
            ("selam claude nasılsın", "selam claude nasılsın"),
            (
                "Selam! Lütfen fatura ekranına bir filtre ekle",
                "Fatura ekranına bir filtre ekle",
            ),
            (
                "Hi, can you please fix the login page on small screens and add tests",
                "Fix the login page on small",
            ),
            (
                "hello there! I need you to write a parser",
                "Write a parser",
            ),
            (
                "istek listesi için bir sayfa yap",
                "İstek listesi için bir sayfa yap",
            ),
            (
                "improve the speed of the index",
                "Improve the speed of the index",
            ),
            (
                "bu ekranda çok fazla düğme var ve bunların çoğu kullanılmıyor",
                "Bu ekranda çok fazla düğme var",
            ),
            ("Yardım", "Yardım"),
            ("tamam, devam et", "Devam et"),
        ] {
            assert_eq!(of(text), name, "{text}");
        }
    }
    #[test]
    fn paths_and_addresses_are_no_names() {
        for (text, name) in [
            (
                "/Users/ada/is/kargo/src/app.rs dosyasındaki hatayı düzelt",
                "app.rs dosyasındaki hatayı düzelt",
            ),
            (
                "C:\\is\\kargo\\Form.cs içinde ne var",
                "Form.cs içinde ne var",
            ),
            (
                "https://ornek.com/a/b?c=1 adresindeki sayfayı incele",
                "Adresindeki sayfayı incele",
            ),
            (
                "@src/main.rs neden derlenmiyor?",
                "main.rs neden derlenmiyor",
            ),
            (
                "~/is/kargo klasöründe testleri çalıştır",
                "Klasöründe testleri çalıştır",
            ),
            ("Evet/hayır sorusu ekle", "Evet/hayır sorusu ekle"),
        ] {
            assert_eq!(of(text), name, "{text}");
        }
    }
    #[test]
    fn what_was_pasted_is_passed_over() {
        let text = "```\nfn main() {}\n```\n2026-12-29 10:14:02 ERROR bağlantı koptu\n  at Kargo.Form.Load() in Form.cs:12\n{\"a\": 1}\nBu hata neden çıkıyor?";
        assert_eq!(of(text), "Bu hata neden çıkıyor");
        let text =
            "error[E0308]: mismatched types\n --> src/a.rs:3:4\n\nDerleme neden kırıldı, bul";
        assert_eq!(of(text), "Derleme neden kırıldı");
        assert_eq!(of("# Plan\n\n1. Önce şemayı yaz"), "Önce şemayı yaz");
        // Nothing but a log: then it is that, as before.
        let log = "2026-12-29 10:14:02 ERROR 0x80004005";
        assert_eq!(of(log), log);
    }
    #[test]
    fn a_command_keeps_its_name() {
        assert_eq!(of("/review src/app.rs"), "/review src/app.rs");
        assert_eq!(of("/clear"), "/clear");
    }
    #[test]
    fn a_name_is_never_long_and_never_empty() {
        for text in [
            "a".repeat(500),
            "çok ".repeat(400),
            "Merhaba".into(),
            "...".into(),
            "?".into(),
            "🙂".into(),
            "日本語のテキストを直してください".into(),
            "a\u{202e}b c\u{7} d".into(),
        ] {
            let name = of(&text);
            assert!(
                !name.is_empty() && name.chars().count() <= 60,
                "{text}: {name}"
            );
            assert!(!name.chars().any(char::is_control));
        }
        assert_eq!(of(""), "");
    }
    #[test]
    fn the_first_words_are_kept_where_the_name_is_shorter() {
        let text = "Merhaba, kargo ekranında toplam yanlış çıkıyor. Bakar mısın?";
        assert_eq!(both(text).1, text);
        assert_eq!(both("Kargo takibi"), ("Kargo takibi".into(), String::new()));
    }
}
