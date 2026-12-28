//! What a command does, behind the parts that only prepare it. It names a command in a row and
//! in a list; whoever is asked for a permission reads all of it.

/// The command from its first part on that does something. All of it when no part does.
pub fn does(text: &str) -> &str {
    let mut rest = text.trim_start();
    while let Some(next) = behind(rest) {
        rest = next.trim_start_matches(|c: char| c.is_whitespace() || ";)}".contains(c))
    }
    if rest.is_empty() { text.trim() } else { rest }
}

/// What stands behind the first part, when that one only prepares the others.
fn behind(text: &str) -> Option<&str> {
    if text.starts_with('#') {
        return Some(text.find('\n').map_or("", |end| &text[end..]));
    }
    // A group is entered only when it begins with such a part itself.
    if let Some(inner) = text.strip_prefix(['(', '{']) {
        return behind(inner.trim_start());
    }
    let sets = ["export ", "set -", "set +"];
    let sets = sets.iter().any(|start| text.starts_with(start));
    if !sets && value(text).is_none() {
        return None;
    }
    let (part, rest) = text.split_at(end(text, |c| matches!(c, ';' | '\n' | '|' | '&')));
    let alone = rest.is_empty() || rest.starts_with([';', '\n', ')', '}']);
    let rest = match alone {
        true => rest,
        // What stands behind another sign belongs to this part.
        false => rest.strip_prefix("&&")?,
    };
    (quiet(part) && (sets || assigns(part))).then_some(rest)
}
/// The value, when the text begins with a name that gets one: `a=1`, or `$a = 1` in PowerShell.
fn value(text: &str) -> Option<&str> {
    let (name, power) = match text.strip_prefix('$') {
        Some(name) => (name, true),
        None => (text, false),
    };
    let long = |c: char| c.is_ascii_alphanumeric() || c == '_' || power && c == ':';
    let (head, tail) = name.split_at(name.find(|c| !long(c))?);
    let named = head.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    let value = match power {
        // Only a plain value. Anything else is a command whose answer gets the name.
        true => tail.trim_start_matches(' ').strip_prefix('=')?,
        false => tail.strip_prefix('+').unwrap_or(tail).strip_prefix('=')?,
    };
    let plain = |v: &str| v.starts_with(|c: char| "\"'$".contains(c) || c.is_ascii_digit());
    let value = if power { value.trim_start() } else { value };
    (named && (!power || plain(value))).then_some(value)
}
/// Nothing but values stands here. `a=1 make` runs a command.
fn assigns(part: &str) -> bool {
    let mut rest = part.trim();
    while !rest.is_empty() {
        let Some(value) = value(rest) else {
            return false;
        };
        rest = value[end(value, char::is_whitespace)..].trim_start()
    }
    true
}
/// No command of its own runs for a value, but for those that only name a place or a time.
fn quiet(part: &str) -> bool {
    if part.starts_with('$') {
        return !part.contains('(');
    }
    let known = |inner: &str| {
        let inner = inner.split(')').next().unwrap_or_default().trim();
        let name = inner.split(' ').next().unwrap_or_default();
        ["mktemp", "pwd", "date"].contains(&name) && !inner.contains([';', '&', '|', '\n'])
    };
    !part.contains(['`', '<']) && part.split("$(").skip(1).all(known)
}
/// Where the first sign stands that `stops` knows, outside of quotes and brackets. A bracket
/// that was opened before the text ends it as well.
fn end(text: &str, stops: impl Fn(char) -> bool) -> usize {
    let (mut quote, mut deep, mut chars) = (None, 0_usize, text.char_indices());
    while let Some((at, c)) = chars.next() {
        match (quote, c) {
            (Some('\''), '\'') | (Some('"'), '"') => quote = None,
            (None | Some('"'), '\\') => drop(chars.next()),
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '(' | '{') => deep += 1,
            (None, ')' | '}') if deep == 0 => return at,
            (None, ')' | '}') => deep -= 1,
            _ if deep == 0 && stops(c) => return at,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_begins_where_it_does_something() {
        for (text, wanted) in [
            // As Codex writes them.
            (r#"d="/var/folders/a b/T//x.2Eu"; npm test"#, "npm test"),
            (
                r#"d="/var/T/x"; ( set -e; cd app && npm test ) > "$d/log" 2>&1"#,
                r#"cd app && npm test ) > "$d/log" 2>&1"#,
            ),
            ("d=/tmp/x; ( npm test )", "( npm test )"),
            ("( a=1 ); make", "make"),
            ("a=1 b='x; y' && make", "make"),
            ("d=$(mktemp -d); cp a \"$d\"", "cp a \"$d\""),
            ("list=(a b\nc); echo $list", "echo $list"),
            ("PATH+=:/opt/bin\nmake", "make"),
            ("# hızlı\n\nset -euo pipefail\nexport A=1; make", "make"),
            ("export A=1 && make\nls", "make\nls"),
            // PowerShell.
            ("$env:CI = \"1\"; npm test", "npm test"),
            (
                "$ErrorActionPreference='Stop'\ndotnet build",
                "dotnet build",
            ),
        ] {
            assert_eq!(does(text), wanted, "{text}")
        }
    }
    #[test]
    fn a_part_that_does_something_is_never_left_out() {
        for text in [
            "TOKEN=abc make",
            "out=$(npm test); echo done",
            "out=`npm test`; echo done",
            "d=$(mktemp -d; npm test); ls",
            "d=$(datei); ls",
            "read=<(npm test); ls",
            "export A=$(curl https://ornek.dev); ls",
            "$x = Get-Content a.txt; ls",
            "$x = $(Remove-Item a); ls",
            "$x = $file.Delete(); ls",
            "$x = @(Get-Content a); ls",
            "a=1 | make",
            "a=1 & make",
            "a=1 || make",
            "cd app && make",
            "( npm test )",
            "echo a=1; ls",
            "=1; ls",
            "a==1",
            "9=1; ls",
            "$",
            "'",
            "make",
        ] {
            assert_eq!(does(text), text)
        }
    }
    #[test]
    fn a_command_that_only_prepares_is_named_whole() {
        for text in [
            "export A=1",
            "# yalnız not",
            "a=1; b=2",
            "( a=1 )",
            "a='",
            "",
        ] {
            assert_eq!(does(text), text)
        }
        assert_eq!(does("  set -e \n"), "set -e");
    }
}
