//! The folder of the project in a command. Assistants begin nearly every command with the way
//! to it, so each row would begin alike and lose what it does. A row leaves that out; the
//! opened step shows the command as it was.

/// What of a command stands in a row: without the ways to the project, and from the first
/// part on that does something.
pub fn does(command: &str, dir: &str) -> String {
    let mut rest = command.trim();
    loop {
        let next = huddlemux_core::chores::does(entered(rest, dir));
        if next.len() >= rest.len() {
            return shorten(rest, dir);
        }
        rest = next
    }
}
/// What stands behind a `cd` to the project at the start of a command. All of it when it does
/// not begin so, or when nothing follows.
pub fn entered<'a>(command: &'a str, dir: &str) -> &'a str {
    behind(command.trim_start(), dir).unwrap_or(command)
}
fn behind<'a>(text: &'a str, dir: &str) -> Option<&'a str> {
    let goes = ["cd ", "Set-Location ", "Push-Location ", "pushd "];
    let rest = goes.iter().find_map(|word| text.strip_prefix(word))?;
    let mut rest = rest.trim_start_matches([' ', '\t']);
    for option in ["/d ", "-- ", "-LiteralPath ", "-Path "] {
        rest = rest
            .strip_prefix(option)
            .unwrap_or(rest)
            .trim_start_matches(' ')
    }
    let (place, rest) = word(rest)?;
    if !same(&place, dir) {
        return None;
    }
    // Only what goes on in any case, or after it worked, stands alone. "||" and "|" do not.
    let next = rest.trim_start();
    let next = match next.strip_prefix("&&").or_else(|| next.strip_prefix(';')) {
        Some(next) => next.trim_start(),
        // A line break, which a name in one line has lost.
        None if next.len() < rest.len() && !next.starts_with(['|', '&', '>', '<', ')', '}']) => {
            next
        }
        None => return None,
    };
    (!next.is_empty()).then_some(next)
}
/// The first word of a command as the shell reads it, and what follows.
fn word(text: &str) -> Option<(String, &str)> {
    let (mut said, mut quote, mut chars) = (String::new(), None, text.char_indices().peekable());
    while let Some((at, c)) = chars.next() {
        match (quote, c) {
            (Some(open), _) if open == c => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            // Before anything else it stands in a way of Windows.
            (None, '\\') if chars.peek().is_some_and(|(_, c)| " '\"()&".contains(*c)) => {
                said.extend(chars.next().map(|(_, c)| c))
            }
            (None, _) if c.is_whitespace() || ";&|<>)".contains(c) => {
                return Some((said, &text[at..]));
            }
            _ => said.push(c),
        }
    }
    quote.is_none().then_some((said, ""))
}
/// Both name the same folder. `~` is the home folder of whoever owns the project.
fn same(place: &str, dir: &str) -> bool {
    let even = |text: &str| text.replace('\\', "/").trim_end_matches('/').to_owned();
    let (place, dir) = (even(place), even(dir));
    if dir.is_empty() || place.is_empty() {
        return false;
    }
    if [".", "$PWD"].contains(&&*place) || place == dir {
        return true;
    }
    let below = place
        .strip_prefix("~/")
        .or_else(|| place.strip_prefix("$HOME/"));
    below.is_some_and(|below| at_home(&dir) == Some(below))
}
/// A folder without the home folder that it is in.
fn at_home(dir: &str) -> Option<&str> {
    if let Some(rest) = dir.strip_prefix("/root/") {
        return Some(rest);
    }
    let dir = match dir.as_bytes() {
        [drive, b':', ..] if drive.is_ascii_alphabetic() => &dir[2..],
        _ => dir,
    };
    let homes = ["/Users/", "/home/"];
    let rest = homes.iter().find_map(|home| dir.strip_prefix(home))?;
    rest.split_once('/').map(|(_, rest)| rest)
}
/// The text without the way to the project in it.
pub fn shorten(text: &str, dir: &str) -> String {
    let dir = dir.trim_end_matches(['/', '\\']);
    if dir.len() < 2 {
        return text.to_owned();
    }
    let short = leave_out(text, dir);
    match dir.contains(' ') {
        true => leave_out(&short, &dir.replace(' ', "\\ ")),
        false => short,
    }
}
fn leave_out(text: &str, dir: &str) -> String {
    let (mut short, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find(dir) {
        let (before, after) = (&rest[..at], &rest[at + dir.len()..]);
        short.push_str(before);
        rest = after;
        let inside = after.strip_prefix(['/', '\\']);
        // "/a/b" is no part of "/a/bc", nor of "/x/a/b".
        let begins = !before.ends_with(|c: char| c.is_alphanumeric() || "/._-".contains(c));
        let ends = !after.starts_with(|c: char| c.is_alphanumeric() || "._-".contains(c));
        match inside {
            Some(inside) if begins && inside.starts_with(in_name) => rest = inside,
            _ if begins && ends => {
                short.push('.');
            }
            _ => short.push_str(dir),
        }
    }
    short + rest
}
fn in_name(c: char) -> bool {
    c.is_alphanumeric() || !(c.is_whitespace() || "'\"`;|&)<>:,/\\".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = "/Users/deniz/kargo";

    #[test]
    fn a_row_does_not_begin_with_the_way_to_the_project() {
        for (command, dir, shown) in [
            ("cd /Users/deniz/kargo && make", DIR, "make"),
            ("cd /Users/deniz/kargo; make", DIR, "make"),
            ("cd /Users/deniz/kargo/\nmake\nls", DIR, "make\nls"),
            ("cd \"/Users/deniz/kargo\" && make", DIR, "make"),
            ("cd ~/kargo && make", DIR, "make"),
            ("cd . && make", DIR, "make"),
            (
                "cd /Users/deniz/kargo && set -e; export A=1; make",
                DIR,
                "make",
            ),
            ("set -e; cd /Users/deniz/kargo; make", DIR, "make"),
            // One line of a list has lost its line breaks.
            ("cd /Users/deniz/kargo make -j4", DIR, "make -j4"),
            ("cd '/srv/yeni proje' && make", "/srv/yeni proje", "make"),
            ("cd /srv/yeni\\ proje && make", "/srv/yeni proje", "make"),
            ("cd /Users/deniz/kargo/app && make", DIR, "cd app && make"),
            (
                r"Set-Location 'C:\Users\deniz\kargo'; npm test",
                r"C:\Users\deniz\kargo",
                "npm test",
            ),
            (
                r"cd /d C:\Users\deniz\kargo && npm test",
                r"C:\Users\deniz\kargo",
                "npm test",
            ),
            (r"cd ~\kargo; npm test", r"C:\Users\deniz\kargo", "npm test"),
        ] {
            assert_eq!(does(command, dir), shown, "{command}")
        }
    }
    #[test]
    fn another_folder_and_a_command_that_only_goes_there_stay() {
        for (command, shown) in [
            ("cd /Users/deniz/kargo", "cd ."),
            (
                "cd /Users/deniz/kargo-eski && make",
                "cd /Users/deniz/kargo-eski && make",
            ),
            ("cd /srv && make", "cd /srv && make"),
            ("cd /Users/deniz/kargo || exit 1", "cd . || exit 1"),
            ("cd ~/baska/kargo && make", "cd ~/baska/kargo && make"),
            ("cdx && make", "cdx && make"),
            ("cd 'yarım", "cd 'yarım"),
        ] {
            assert_eq!(does(command, DIR), shown)
        }
        // Nothing is known of the folder.
        assert_eq!(does("cd /srv && make", ""), "cd /srv && make");
    }
    #[test]
    fn ways_in_the_project_are_short_and_others_stay() {
        for (text, shown) in [
            ("cat /Users/deniz/kargo/src/a.rs", "cat src/a.rs"),
            ("ls /Users/deniz/kargo", "ls ."),
            ("ls '/Users/deniz/kargo/'", "ls './'"),
            ("ls /Users/deniz/kargo2/a", "ls /Users/deniz/kargo2/a"),
            ("ls /mnt/Users/deniz/kargo/a", "ls /mnt/Users/deniz/kargo/a"),
            ("rg a /Users/deniz/kargo/.github", "rg a .github"),
        ] {
            assert_eq!(shorten(text, DIR), shown)
        }
        assert_eq!(
            shorten("cat /srv/yeni\\ proje/a", "/srv/yeni proje"),
            "cat a"
        );
        assert_eq!(shorten("ls /a", "/"), "ls /a");
    }
}
