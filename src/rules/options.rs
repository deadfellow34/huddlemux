//! Options with which a harmless command writes a file or starts a program: `git diff` only
//! shows something, `git diff --output=x` does more. An allow rule does not cover them, unless
//! they stand in the rule itself. Programs that run the code of the project, as `cargo test`
//! does, may do that, and take no other folder, settings or program without a question.
mod curl;
mod programs;

use self::programs::{API, FILES, GIT, HARMLESS, KNOWN, PLAIN, PROGRAMS, READS, Risk, TASKS};
use super::{
    shell::{self, Word, program},
    words::{STARTERS, leads, takes},
};

/// Whether the words after a rule do more than the rule says, or cannot be read for certain.
pub(super) fn reach(rule: &str, rest: &str) -> bool {
    let quotes: &[char] = &['\'', '"'];
    let named = rule.split_whitespace().map(|w| w.trim_matches(quotes));
    let named: Vec<_> = named.map(|w| Word::new(w.to_owned())).collect();
    let told = words(rest);
    let risky = |(at, word): (usize, &Word)| {
        let (name, after) = (program(&word.low), &named[at + 1..]);
        let known = PROGRAMS.iter().find(|risk| risk.names.contains(&name));
        let most = FILES.iter().find(|(of, _)| *of == name);
        let does = match name {
            "git" if plain(after, &told) => return false,
            "git" => git(after, &told),
            "sed" | "gsed" => sed(after, rest),
            "curl" => curl::reach(rule, rest),
            // This is typed into it, and starts a program.
            "less" | "more" => told.iter().any(|w| w.starts_with("+!")),
            "gh" if after.first().is_some_and(|w| w.low == "api") => asks(&API, &told),
            "make" | "gmake" => sets(rest),
            // `@include` takes in another script.
            "awk" | "gawk" | "mawk" | "nawk" => told.iter().any(|w| w.contains('@')),
            // It knows its options with a `/` as well.
            "dotnet" => told
                .iter()
                .any(|w| w.starts_with("/p:") && w[3..].contains('/')),
            _ if known.is_none() && most.is_none() => return false,
            _ => false,
        };
        does || known.is_some_and(|risk| asks(risk, &told))
            || most.is_some_and(|(_, most)| files(after, &told) > *most)
            || grows(rest, known.is_some_and(only_options))
    };
    starts(&named) || named.iter().enumerate().any(risky)
}
/// Whether nothing but an option makes it do more. A `+!` or `SHELL=x` is none.
fn only_options(risk: &Risk) -> bool {
    let others = ["less", "make"]
        .iter()
        .any(|name| risk.names.contains(name));
    !others && risk.words.iter().all(|w| w.starts_with('-'))
}
fn asks(risk: &Risk, told: &[String]) -> bool {
    let next = |at: usize| told.get(at + 1).map_or("", |w| w);
    let mut all = told.iter().enumerate();
    all.any(|(at, word)| risk.has(word, next(at)))
}
/// Whether `make` is given another program or folder: `make test SHELL=/x`.
fn sets(rest: &str) -> bool {
    const OWN: [&str; 7] = [
        "SHELL",
        ".SHELLFLAGS",
        "MAKE",
        "MAKEFLAGS",
        "GNUMAKEFLAGS",
        "MAKEFILES",
        "PATH",
    ];
    let all = shell::commands(rest, 0);
    let words = all.iter().flat_map(|command| &command.words);
    let sets = words.filter_map(|w| {
        w.raw
            .split_once('=')
            .filter(|(name, _)| !name.starts_with('-'))
    });
    sets.into_iter().any(|(name, value)| {
        let name = name.trim_end_matches([':', '+', '?', '!']);
        // The options of a program may be several words.
        let options = ["ARGS", "FLAGS", "OPTS", "OPTIONS"]
            .iter()
            .any(|end| name.ends_with(end));
        OWN.contains(&name)
            || value.starts_with(['/', '~', '\\'])
            || value.contains("..")
            || value.contains(char::is_whitespace) && !options
    })
}
/// `env` alone shows something, and with more words it starts any program.
fn starts(rule: &[Word]) -> bool {
    let first = rule.first().map(|w| &*w.low);
    let starter = |w: &str| STARTERS.contains(&program(w)) || w.contains('=');
    let shows = |w: &Word| matches!(&*w.low, "-v" | "sudo" | "doas");
    first.is_some_and(starter) && leads(rule) && !rule.iter().any(shows)
}

/// The signs with which a shell hides an option: quotes, what takes the next sign as it is, and
/// the braces of PowerShell.
fn hides(c: char) -> bool {
    "'\"\\^{}‘’‚‛“”„".contains(c)
}
/// The words of a command without them. For PowerShell a comma parts words. What stands within
/// quotes falls apart too, because not every shell knows every quote.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',')
        .map(|word| word.chars().filter(|c| !hides(*c)).collect::<String>())
        .filter(|word| !word.is_empty())
        .collect()
}
/// Whether a shell can make an option of a word that does not look like one: from braces, or
/// from the name of a file that stands for a `*`. Those that do so all quote in the same way.
fn grows(text: &str, option: bool) -> bool {
    let (mut quote, mut escaped, mut brace) = (None, false, false);
    let (mut word, mut last) = (String::new(), ' ');
    // Whether the word stands for others, and whether one of them can be an option.
    let (mut many, mut dash) = (false, !option);
    for c in text.chars() {
        many |= brace && (c == ',' || c == '.' && last == '.');
        dash |= matches!(c, '-' | '\'' | '"' | '\\');
        if many && dash {
            return true;
        }
        last = c;
        match quote {
            _ if escaped => {
                escaped = false;
                word.push(c)
            }
            Some(open) if c == open => quote = None,
            Some('"') | None if c == '\\' => escaped = true,
            Some(_) => word.push(c),
            None if matches!(c, '\'' | '"') => quote = Some(c),
            None if c.is_whitespace() => {
                word.clear();
                (brace, many, dash) = (false, false, !option)
            }
            None if c == '{' => brace = true,
            None if "*?[".contains(c) => {
                let option = word.starts_with('-') && !word.contains('=');
                if word.is_empty() || option {
                    return true;
                }
            }
            None => word.push(c),
        }
    }
    false
}

/// What Git is told to do, and whether its own options before that are harmless or stand in
/// the rule.
fn task<'a>(rule: &'a [Word], told: &'a [String]) -> Result<Option<&'a str>, ()> {
    let known = rule.iter().map(|w| (&*w.raw, true));
    let mut all = known.chain(told.iter().map(|w| (&**w, false)));
    while let Some((word, known)) = all.next() {
        if !word.starts_with('-') {
            return Ok(Some(word));
        }
        if !known && !HARMLESS.contains(&word) {
            return Err(());
        }
        // `git -C` alone would be any folder.
        if takes("git", &word.to_lowercase()) && !all.next().is_some_and(|(_, known)| known) {
            return Err(());
        }
    }
    Ok(None)
}
fn plain(rule: &[Word], told: &[String]) -> bool {
    matches!(task(rule, told), Ok(None))
        || matches!(task(rule, told), Ok(Some(t)) if PLAIN.contains(&t))
}
/// Whether a rule that names no task of Git is asked for one that is not known, or a rule that
/// only shows something for another one.
fn unknown(rule: &[Word], told: &[String], task: &str) -> bool {
    if !matches!(self::task(rule, &[]), Ok(None)) {
        let shows = |w: &Word| matches!(&*w.raw, "-v" | "--verbose");
        return task == "remote"
            && rule.iter().any(shows)
            && told.iter().any(|w| !w.starts_with('-'));
    }
    let after = told.iter().skip_while(|w| *w != task).nth(1);
    let reads = task == "config" && after.is_some_and(|w| READS.contains(&&**w));
    !reads && !KNOWN.contains(&task)
}
fn git(rule: &[Word], told: &[String]) -> bool {
    let task = match task(rule, told) {
        Err(()) => return true,
        Ok(Some(task)) if !PLAIN.contains(&task) => task,
        Ok(_) => return false,
    };
    let own = TASKS.iter().filter(|risk| risk.names.contains(&task));
    let mut risks = own.chain([&GIT]);
    unknown(rule, told, task) || risks.any(|risk| asks(risk, told))
}
/// How many words are no options. A number is the value of one.
fn files(rule: &[Word], told: &[String]) -> usize {
    let number = |w: &str| w.bytes().all(|b| b.is_ascii_digit());
    let file = |w: &&str| *w == "-" || !w.starts_with('-') && !number(w);
    let words = rule.iter().map(|w| &*w.raw);
    words.chain(told.iter().map(|w| &**w)).filter(file).count()
}

/// `sed` can write files and start programs in its script. Only one that prints, deletes or
/// replaces is known to be harmless.
fn sed(rule: &[Word], rest: &str) -> bool {
    const PLAIN: [&str; 9] = [
        "-n", "-E", "-r", "-u", "-nE", "-nr", "-En", "--quiet", "--silent",
    ];
    if words(rest)
        .iter()
        .any(|w| w.starts_with('-') && !PLAIN.contains(&&**w))
    {
        return true;
    }
    let given = rule.iter().any(|w| !w.raw.starts_with('-'));
    let mut words = rest.split_whitespace();
    !given && !words.find(|w| !w.starts_with('-')).is_some_and(shows)
}
fn shows(script: &str) -> bool {
    let within = |q: char| script.strip_prefix(q)?.strip_suffix(q);
    let script = within('\'').or_else(|| within('"')).unwrap_or(script);
    let all = |text: &str, known: &str| text.chars().all(|c| known.contains(c));
    let mut signs = script.chars();
    let parted = |by: char| script.split(by).collect::<Vec<_>>();
    if script.is_empty() || script.contains(['\'', '"', '\\']) {
        return false;
    }
    match (signs.next(), signs.next()) {
        (Some('s'), Some(by)) if !by.is_alphanumeric() => {
            matches!(parted(by)[..], ["s", _, _, flags] if all(flags, "gpiI0123456789"))
        }
        (Some('/'), _) => {
            matches!(parted('/')[..], ["", _, does] if !does.is_empty() && all(does, "pdqI="))
        }
        _ => all(script, "0123456789,+~!pdq="),
    }
}

#[cfg(test)]
mod tests;
