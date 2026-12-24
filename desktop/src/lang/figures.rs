//! Numbers, lengths of time, dates and the words that count, the way English writes them.

const UNITS: [(&str, &str); 6] = [
    ("dk", "m"),
    ("sn", "s"),
    ("sa", "h"),
    ("g", "d"),
    (" Mr", "B"),
    (" bin", "K"),
];
const MONTHS: [(&str, &str); 24] = [
    ("Ocak", "January"),
    ("Şubat", "February"),
    ("Mart", "March"),
    ("Nisan", "April"),
    ("Mayıs", "May"),
    ("Haziran", "June"),
    ("Temmuz", "July"),
    ("Ağustos", "August"),
    ("Eylül", "September"),
    ("Ekim", "October"),
    ("Kasım", "November"),
    ("Aralık", "December"),
    ("Oca", "Jan"),
    ("Şub", "Feb"),
    ("Mar", "Mar"),
    ("Nis", "Apr"),
    ("May", "May"),
    ("Haz", "Jun"),
    ("Tem", "Jul"),
    ("Ağu", "Aug"),
    ("Eyl", "Sep"),
    ("Eki", "Oct"),
    ("Kas", "Nov"),
    ("Ara", "Dec"),
];
/// Words that the table has for many, with the one for a single thing.
const MANY: [(&str, &str); 52] = [
    ("files", "file"),
    ("lines", "line"),
    ("chats", "chat"),
    ("messages", "message"),
    ("commits", "commit"),
    ("copies", "copy"),
    ("quotes", "quote"),
    ("images", "image"),
    ("tasks", "task"),
    ("commands", "command"),
    ("tokens", "token"),
    ("minutes", "minute"),
    ("hours", "hour"),
    ("days", "day"),
    ("agents", "agent"),
    ("subagents", "subagent"),
    ("devices", "device"),
    ("steps", "step"),
    ("notes", "note"),
    ("problems", "problem"),
    ("places", "place"),
    ("branches", "branch"),
    ("folders", "folder"),
    ("blocks", "block"),
    ("drafts", "draft"),
    ("projects", "project"),
    ("characters", "character"),
    ("bytes", "byte"),
    ("tools", "tool"),
    ("models", "model"),
    ("sessions", "session"),
    ("findings", "finding"),
    ("warnings", "warning"),
    ("checks", "check"),
    ("requests", "request"),
    ("questions", "question"),
    ("reviews", "review"),
    ("rounds", "round"),
    ("errors", "error"),
    ("items", "item"),
    ("times", "time"),
    ("jobs", "job"),
    ("prompts", "prompt"),
    ("conflicts", "conflict"),
    ("changes", "change"),
    ("programs", "program"),
    ("computers", "computer"),
    ("searches", "search"),
    ("pages", "page"),
    ("permissions", "permission"),
    ("records", "record"),
    ("answers", "answer"),
];
/// Words of that list that somebody does as well.
const VERBS: [&str; 2] = ["answers", "reviews"];
/// What may stand between the number and the word.
const BETWEEN: [&str; 14] = [
    "new",
    "more",
    "older",
    "earlier",
    "running",
    "remote",
    "binary",
    "uncommitted",
    "extra",
    "interim",
    "other",
    "long",
    "added",
    "selected",
];
/// What is done by one, behind the word.
const DOES: [(&str, &str); 6] = [
    ("were", "was"),
    ("are", "is"),
    ("have", "has"),
    ("wait", "waits"),
    ("stay", "stays"),
    ("need", "needs"),
];

/// Whether there is nothing but figures: "1dk 35sn", "↓ 2,4K".
pub fn only(words: &str) -> bool {
    let mut runs = words.split(|c: char| !c.is_alphabetic());
    let unit = |run: &str| {
        let known = UNITS.iter().any(|(unit, _)| unit.trim_start() == run);
        run.is_empty() || known || ["K", "M", "Mn", "KB", "MB", "GB", "ms"].contains(&run)
    };
    words.contains(|c: char| c.is_ascii_digit()) && runs.all(unit)
}
/// Whether the words begin with what is counted: " files", " more chats".
pub fn counts(words: &str) -> bool {
    let mut words = words
        .strip_prefix(' ')
        .unwrap_or_default()
        .split(|c: char| !c.is_alphabetic());
    let first = words.next().unwrap_or_default();
    let many = |word: &str| MANY.iter().any(|(many, _)| *many == word);
    // "Codex answers" counts nothing.
    !VERBS.contains(&first) && many(first)
        || BETWEEN.contains(&first) && words.next().is_some_and(many)
}

/// The text with English figures, None if it has none that differ.
pub fn english(words: &str) -> Option<String> {
    if !words.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let told = one(&numbers(words));
    (told != words).then_some(told)
}

fn numbers(words: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(words.len()), words);
    // Whether a number may begin here: not inside of a word, a version or a path.
    let mut free = true;
    while let Some(c) = rest.chars().next() {
        let share = c == '%' && rest[1..].starts_with(|c: char| c.is_ascii_digit());
        if free && (share || c.is_ascii_digit()) {
            let from = usize::from(share);
            let len = rest[from..]
                .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
                .unwrap_or(rest.len() - from);
            let number = rest[from..from + len].trim_end_matches(['.', ',']);
            let behind = &rest[from + number.len()..];
            rest = put(&mut out, number, share, behind);
            free = false;
            continue;
        }
        free = !(c.is_alphanumeric() || "._-/\\@#%:$".contains(c));
        out.push(c);
        rest = &rest[c.len_utf8()..]
    }
    out
}
/// Writes a number and what belongs to it, and gives what is left behind it.
fn put<'a>(out: &mut String, number: &str, share: bool, behind: &'a str) -> &'a str {
    let ends = |rest: &str| !rest.starts_with(char::is_alphanumeric);
    let told = separated(number);
    if share {
        out.push_str(&told);
        out.push('%');
        return behind;
    }
    if let Some(rest) = behind.strip_prefix(" $") {
        out.push('$');
        out.push_str(&told);
        return rest;
    }
    out.push_str(&told);
    for (from, to) in UNITS {
        if let Some(rest) = behind.strip_prefix(from).filter(|rest| ends(rest)) {
            out.push_str(to);
            return rest;
        }
    }
    let month = behind.strip_prefix(' ').and_then(|rest| {
        let own = MONTHS.iter().find(|(from, _)| rest.starts_with(from))?;
        Some((own.1, &rest[own.0.len()..])).filter(|(_, rest)| ends(rest))
    });
    match month {
        Some((month, rest)) => {
            out.push(' ');
            out.push_str(month);
            rest
        }
        None => behind,
    }
}
/// "1.240" and "2,4" as "1,240" and "2.4".
fn separated(number: &str) -> String {
    let (whole, part) = match number.split_once(',') {
        // Three behind it: these are thousands already.
        Some((whole, part)) if part.len() != 3 && part.bytes().all(|b| b.is_ascii_digit()) => {
            (whole, Some(part))
        }
        Some(_) => return number.into(),
        None => (number, None),
    };
    let mut groups = whole.split('.');
    let first = groups.next().unwrap_or_default();
    let rest: Vec<_> = groups.collect();
    let thousands = (1..=3).contains(&first.len())
        && first != "0"
        && (1..=2).contains(&rest.len())
        && rest.iter().all(|group| group.len() == 3);
    let whole = match (thousands, rest.is_empty()) {
        (true, _) => whole.replace('.', ","),
        (_, true) => whole.into(),
        // An address or a version.
        _ => return number.into(),
    };
    match part {
        Some(part) => format!("{whole}.{part}"),
        None => whole,
    }
}

/// "1 files were" is "1 file was".
fn one(words: &str) -> String {
    let (mut out, mut from) = (String::with_capacity(words.len()), 0);
    for (at, _) in words.match_indices("1 ") {
        let alone = !words[..at].ends_with(|c: char| c.is_alphanumeric() || ".,-/:".contains(c));
        if at < from || !alone {
            continue;
        }
        let mut own = at + 2;
        let word = |at: usize| {
            let rest = &words[at..];
            &rest[..rest
                .find(|c: char| !c.is_alphabetic())
                .unwrap_or(rest.len())]
        };
        if BETWEEN.contains(&word(own)) && words[own + word(own).len()..].starts_with(' ') {
            own += word(own).len() + 1
        }
        let Some((many, single)) = MANY.iter().find(|(many, _)| *many == word(own)) else {
            continue;
        };
        out.push_str(&words[from..own]);
        out.push_str(single);
        from = own + many.len();
        if words[from..].starts_with(' ')
            && let Some((all, does)) = DOES.iter().find(|(all, _)| *all == word(from + 1))
        {
            out.push(' ');
            out.push_str(does);
            from += 1 + all.len()
        }
    }
    out.push_str(&words[from..]);
    out
}
