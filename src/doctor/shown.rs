//! What may be shown of a setting. The files of the assistants can hold keys, so a text
//! that could have one is left out as a whole instead of guessing where the key ends.
use crate::model::clean;

/// Beginnings of keys that everybody knows.
const KEYS: &[&str] = &[
    "sk-",
    "ghp_",
    "gho_",
    "ghs_",
    "ghu_",
    "github_pat_",
    "glpat-",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxs-",
    "xapp-",
    "npm_",
    "hf_",
    "akia",
    "asia",
    "aiza",
    "eyj",
    "-----begin",
];
/// These stand before a key.
const BEFORE: &[&str] = &[
    "bearer",
    "authorization",
    "cookie",
    "x-api-key",
    "convertto-securestring",
];
/// The name of a value that nobody else should see.
const NAMES: &[&str] = &[
    "pass",
    "pwd",
    "token",
    "secret",
    "key",
    "auth",
    "credential",
];
/// Beginnings of the programs that take a password behind a short option, as in
/// `mysql -phunter2`, and a command that several programs have.
const TAKERS: &[&str] = &[
    "sshpass",
    "mysql",
    "mariadb",
    "redis-cli",
    "mongo",
    "sqlcmd",
    "bcp",
    "ldap",
    "smbclient",
    "ftp",
    "lftp",
    "plink",
    "pscp",
    "psftp",
    "psexec",
    "7z",
    "rar",
    "unrar",
    "zip",
    "unzip",
    "openssl",
    "ssh-keygen",
    "login",
];
/// Those options, in small letters. For other programs they mean something else.
const SHORT: &[&str] = &["-p", "-a", "-w", "-k", "-n"];
/// A word without a break that is this long and has digits in it is a key more often than not.
const LONG: usize = 20;

/// Whether one of the known beginnings is in a text of small letters.
fn known(lower: &str) -> bool {
    let inside = |c: char| c.is_ascii_alphanumeric() || c == '_';
    KEYS.iter().any(|key| {
        let mut places = lower.match_indices(*key);
        places.any(|(at, _)| !lower[..at].ends_with(inside))
    })
}
fn mixed(run: &str) -> bool {
    let digits = run.bytes().filter(u8::is_ascii_digit).count();
    let letters = run.len() - digits;
    run.len() >= LONG && digits >= 3 && (letters >= 3 || letters == 0)
}
/// Whether a text looks as if a key, a password or a sign-in were in it.
pub(super) fn secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if known(&lower) || BEFORE.iter().any(|word| lower.contains(word)) {
        return true;
    }
    if text.split(|c: char| !c.is_ascii_alphanumeric()).any(mixed) {
        return true;
    }
    let (mut before, mut takes) = ("", false);
    lower.split_whitespace().any(|word| {
        // "npm run test:*" allows everything that begins like this.
        let word = word.trim_end_matches([')', '"', '\'']);
        let word = word.strip_suffix(":*").unwrap_or(word);
        let before = std::mem::replace(&mut before, word);
        let short = SHORT.iter().any(|option| word.starts_with(option));
        let user = matches!(before, "-u" | "--user" | "--proxy-user") || word.starts_with("-u");
        // "net use" and "net user" of Windows have it at a place without a name.
        let windows = program_of(before) == "net" && matches!(word, "use" | "user");
        let secret = word_is_secret(word)
            || user && word.contains(':')
            || takes && short
            || windows
            || before == "password";
        takes |= TAKERS.iter().any(|name| program_of(word).starts_with(name));
        secret
    })
}
/// The program that a word of a command starts, without its folder.
fn program_of(word: &str) -> &str {
    let ends = |c: char| "/\\(\"'`;|&".contains(c);
    let name = word.rsplit(ends).next().unwrap_or_default();
    name.strip_suffix(".exe").unwrap_or(name)
}
fn word_is_secret(word: &str) -> bool {
    if let Some((_, address)) = word.split_once("://")
        && address.contains(['@', '?', '#'])
    {
        return true;
    }
    let named = |part: &str| NAMES.iter().any(|name| part.contains(name));
    let flag = word.trim_start_matches(['"', '\'', '(']).starts_with('-');
    let value = word.split_once(['=', ':']);
    let sets = word.split_once('=').is_some_and(|(name, _)| {
        let name = name.trim_start_matches(['"', '\'', '(']);
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    });
    sets || flag && named(word) || value.is_some_and(|(name, _)| named(name))
}

/// One line of at most this many characters.
pub(super) fn short(text: &str, most: usize) -> String {
    // Cleaning a text looks at all of it, and what is in a file can be long.
    let some: String = text.chars().take(most * 4).collect();
    let whole = clean(&some);
    if whole.chars().count() <= most && some.len() == text.len() {
        return whole;
    }
    let cut: String = whole.chars().take(most).collect();
    format!("{}…", cut.trim_end())
}
/// Whether a name or a sentence has a key in it. These speak of keys more often than they
/// hold one, so only what looks like one counts.
fn keyed(text: &str) -> bool {
    let holds = |word: &str| {
        let lower = word.to_ascii_lowercase();
        let long = word.len() >= 16 && word.contains(|c: char| c.is_ascii_digit());
        let sets = lower.split_once('=');
        let sets = sets.is_some_and(|(name, _)| NAMES.iter().any(|one| name.contains(one)));
        sets || long
            && (known(&lower) || word.split(|c: char| !c.is_ascii_alphanumeric()).any(mixed))
    };
    text.split_whitespace().any(holds)
}
/// A name or a sentence from a file. Empty when it could hold a key.
pub(super) fn words(text: &str, most: usize) -> String {
    let some: String = text.chars().take(most * 4).collect();
    if keyed(&some) {
        return String::new();
    }
    short(text, most)
}

/// The program of a server without its folder and arguments.
pub(super) fn program(command: &str) -> String {
    const NONE: &str = "bir program";
    let command = command.split(" -").next().unwrap_or_default().trim();
    let lower = command.to_ascii_lowercase();
    // A folder of Windows can have a space in its name, and the ending says where it stops.
    let ends = [".exe", ".cmd", ".bat"].iter();
    let ends = ends
        .filter_map(|end| Some(lower.find(end)? + end.len()))
        .min();
    let path = match ends {
        Some(end) => command.get(..end).unwrap_or(command),
        None => command.split_whitespace().next().unwrap_or_default(),
    };
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | ' ');
    let fits = !name.is_empty() && name.len() <= 60 && name.chars().all(plain);
    if fits && !secret(name) {
        name.into()
    } else {
        NONE.into()
    }
}
/// The computer of an address, without a sign-in, a path or a query.
pub(super) fn host(url: &str) -> String {
    const NONE: &str = "bir adres";
    let rest = url
        .trim()
        .split_once("://")
        .map_or(url.trim(), |(_, rest)| rest);
    let all = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let host = all.rsplit('@').next().unwrap_or_default();
    // An address of numbers with colons is in brackets.
    let name = match host.split_once(']') {
        Some((name, _)) => name.trim_start_matches('['),
        None => host.split(':').next().unwrap_or_default(),
    };
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | ':');
    let fits = !name.is_empty() && name.len() <= 120 && name.chars().all(plain);
    if fits && !secret(name) {
        name.into()
    } else {
        NONE.into()
    }
}
/// Length of a rule that is shown whole.
const RULE: usize = 120;
/// What was allowed. Of one that could hold a key only its first word is shown, and the
/// answer says that there is more.
pub(super) fn rule(text: &str) -> (String, bool) {
    let some: String = text.chars().take(RULE * 40).collect();
    let (tool, inside) = match text.split_once('(') {
        Some((tool, inside)) => (tool, Some(inside)),
        None => (text, None),
    };
    let named = |name: &str| {
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '*' | '.');
        !name.is_empty() && name.len() <= RULE && name.chars().all(plain)
    };
    // The name of a tool is no secret, even when it speaks of one.
    if inside.is_none() && named(tool) {
        return (tool.into(), false);
    }
    if !secret(&some) && some.len() == text.len() {
        return (short(text, RULE), false);
    }
    let first = |text: &str| {
        let word = text.split_whitespace().next().unwrap_or_default();
        let fits = named(word) && word.len() <= 24 && !secret(word);
        if fits {
            format!("{word} ")
        } else {
            String::new()
        }
    };
    match inside {
        Some(inside) if named(tool) => (format!("{tool}({}…)", first(inside)), true),
        _ => (format!("{}…", first(text)), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_shown_without_what_could_be_a_key() {
        for text in [
            "Bash(npm run test:*)",
            "Bash(gh auth status)",
            "Bash(ssh-keygen:*)",
            "Bash(git commit -m \"bir iki\")",
            "Read(//Users/ali/iş/**)",
            "WebFetch(domain:key.example.com)",
            "mcp__depo__list_api_keys",
            "cargo test --features visual-test",
            // The same options mean something else here.
            "Bash(mkdir -p src)",
            "Bash(git commit -a -m \"bir\")",
            "Bash(grep -w söz a.txt)",
            "Bash(docker run -p 80:80 depo)",
            "Bash(mysql -h ev -u root shop)",
            "Bash(sshpass:*)",
            "Bash(dotnet use a)",
            "Bash(git push -u origin a:b)",
        ] {
            assert_eq!(rule(text), (text.into(), false));
        }
        for (text, shown) in [
            (
                "Bash(curl -H \"Authorization: Bearer abc\" https://a.b)",
                "Bash(curl …)",
            ),
            ("Bash(API_KEY=abc node a.js)", "Bash(…)"),
            ("Bash(mysql --password abc)", "Bash(mysql …)"),
            ("Bash(curl -u ali:veli https://a.b)", "Bash(curl …)"),
            ("Bash(curl https://a.b/c?d=e)", "Bash(curl …)"),
            ("Bash(git clone https://ali:abc@a.b/c)", "Bash(git …)"),
            ("Bash(giriş ghp_abc)", "Bash(…)"),
            (
                "Bash(echo 0123456789abcdef0123456789abcdef)",
                "Bash(echo …)",
            ),
            ("deploy sk-abc", "deploy …"),
            ("Bash(sshpass -p hunter2 ssh root@host)", "Bash(sshpass …)"),
            ("Bash(mysql -u root -phunter2 shop)", "Bash(mysql …)"),
            ("Bash(cd a && /opt/bin/mysqldump -phunter2)", "Bash(cd …)"),
            ("Bash(redis-cli -a hunter2 ping)", "Bash(redis-cli …)"),
            ("Bash(docker login -u ali -p hunter2)", "Bash(docker …)"),
            ("Bash(curl -uali:veli https://a.b)", "Bash(curl …)"),
            ("Bash(PLINK.EXE -pw hunter2 host)", "Bash(PLINK.EXE …)"),
            ("Bash(net use z: x hunter2)", "Bash(net …)"),
            (
                "Bash(nmcli wifi connect ev password hunter2)",
                "Bash(nmcli …)",
            ),
            ("mysql -phunter2 shop", "mysql …"),
            ("Bash(node -e '{\"token\": \"abc\"}')", "Bash(node …)"),
        ] {
            assert_eq!(rule(text), (shown.into(), true), "{text}");
        }
        let long = format!("Bash(echo {})", "söz ".repeat(3000));
        assert_eq!(rule(&long), ("Bash(echo …)".into(), true));
        let long = format!("Bash(echo {})", "söz ".repeat(60));
        let (shown, hidden) = rule(&long);
        assert!(!hidden && shown.ends_with('…') && shown.chars().count() <= RULE + 1);
    }

    #[test]
    fn a_program_and_an_address_are_only_named() {
        for (command, name) in [
            ("npx", "npx"),
            ("/opt/homebrew/bin/uvx", "uvx"),
            ("C:\\Program Files\\nodejs\\npx.cmd -y x", "npx.cmd"),
            ("npx -y a --token=b/c", "npx"),
            ("npx @a/b sk-abc", "npx"),
            ("${HOME}/bin/x", "x"),
            ("$(cat gizli)", "bir program"),
            ("", "bir program"),
            ("/bin/sk-abcdef", "bir program"),
        ] {
            assert_eq!(program(command), name, "{command}");
        }
        for (url, name) in [
            ("https://mcp.linear.app/sse?key=abc", "mcp.linear.app"),
            ("https://ali:abc@a.b:8080/c", "a.b"),
            ("http://localhost:3000", "localhost"),
            ("http://[::1]:3000/x", "::1"),
            ("https://${TOKEN}/x", "bir adres"),
            ("https://sk-abc.a.b/", "bir adres"),
            ("", "bir adres"),
        ] {
            assert_eq!(host(url), name, "{url}");
        }
    }

    #[test]
    fn words_of_a_file_are_one_short_line() {
        assert_eq!(words("a\n b\u{202e}c", 20), "a b c");
        assert_eq!(words(&"ş".repeat(50), 10), format!("{}…", "ş".repeat(10)));
        assert_eq!(words("token=abc", 20), "");
        assert_eq!(words("Anahtar sk-proj-abc123def456 burada", 99), "");
        for text in [
            "/auth:login",
            "Checks authorization and token: use",
            "asia-pacific-region",
        ] {
            assert_eq!(words(text, 99), text);
        }
    }
}
