//! In which folder below the project a command has run Git. A folder that is only named
//! somewhere in the command, such as in the message of a commit, does not count.

/// One part of a command as a shell reads it.
#[derive(Debug, PartialEq)]
enum Part {
    Word(String),
    End,
    Open,
    Close,
}

/// Takes a command apart. What stands behind `<<` is a text and no command.
fn parts(line: &str) -> Vec<Part> {
    let mut all = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut letters = line.chars().peekable();
    while let Some(c) = letters.next() {
        let next = letters.peek().copied();
        match (quote, c) {
            (Some(mark), _) if c == mark => quote = None,
            (Some('"'), '\\') if next == Some('"') => {
                word.get_or_insert_default().push('"');
                letters.next();
            }
            (Some(_), _) => word.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                word.get_or_insert_default();
                quote = Some(c)
            }
            // Windows writes folders with this sign, so it stays before any other letter.
            (None, '\\') if next == Some(' ') => {
                word.get_or_insert_default().push(' ');
                letters.next();
            }
            (None, '#') if word.is_none() => while letters.next_if(|c| *c != '\n').is_some() {},
            (None, '<') if next == Some('<') => break,
            (None, ';' | '&' | '|' | '\n' | '(' | ')') => {
                all.extend(word.take().map(Part::Word));
                all.push(match c {
                    '(' => Part::Open,
                    ')' => Part::Close,
                    _ => Part::End,
                })
            }
            (None, _) if c.is_whitespace() => all.extend(word.take().map(Part::Word)),
            (None, _) => word.get_or_insert_default().push(c),
        }
    }
    all.extend(word.take().map(Part::Word));
    all.push(Part::End);
    all
}

/// Follows a command from folder to folder. A place is its path below the project, None one
/// that is outside or not known.
struct Walk<'a> {
    /// The project, in each way that its path is written.
    projects: &'a [String],
    /// Writes a path as the project is written.
    plain: &'a dyn Fn(&str) -> String,
    at: Option<String>,
    ran: Vec<String>,
}
/// The places below the project in which the command has run Git. It began in `dir`, or in the
/// project when that is empty.
pub(super) fn ran(
    line: &str,
    dir: &str,
    projects: &[String],
    plain: &dyn Fn(&str) -> String,
) -> Vec<String> {
    if !line.contains("git") {
        return Vec::new();
    }
    let mut walk = Walk {
        projects,
        plain,
        at: Some(String::new()),
        ran: Vec::new(),
    };
    walk.at = walk.go(Some(""), dir);
    walk.line(line, 0);
    walk.ran
}
impl Walk<'_> {
    /// `depth`: a shell in a shell in a shell is not followed.
    fn line(&mut self, line: &str, depth: usize) {
        let (mut words, mut before) = (Vec::new(), Vec::new());
        for part in parts(line) {
            if let Part::Word(word) = part {
                words.push(word);
                continue;
            }
            self.command(&std::mem::take(&mut words), depth);
            match part {
                Part::Open => before.push(self.at.clone()),
                Part::Close => self.at = before.pop().unwrap_or_default(),
                _ => {}
            }
        }
    }
    fn command(&mut self, words: &[String], depth: usize) {
        let sets = |word: &&String| {
            let name = word.split_once('=').map(|(name, _)| name);
            name.is_some_and(|n| n.chars().all(|c| c.is_alphanumeric() || c == '_'))
        };
        let words = &words[words.iter().take_while(sets).count()..];
        let Some((name, rest)) = words.split_first() else {
            return;
        };
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let name = name.to_lowercase();
        let option =
            |word: &&String| word.starts_with('-') || word.len() == 2 && word.starts_with('/');
        match name.trim_end_matches(".exe") {
            "cd" | "chdir" | "pushd" | "set-location" | "sl" => {
                let to = rest.iter().find(|word| !option(word));
                self.at = to.and_then(|to| self.go(self.at.as_deref(), to))
            }
            "popd" => self.at = None,
            "git" => self.git(rest),
            "bash" | "sh" | "zsh" | "pwsh" | "powershell" | "cmd" if depth < 2 => {
                let line = &rest[rest.iter().take_while(option).count()..];
                match line {
                    // It goes nowhere for the commands after it.
                    [line] => {
                        let before = self.at.clone();
                        self.line(line, depth + 1);
                        self.at = before
                    }
                    line => self.command(line, depth + 1),
                }
            }
            _ => {}
        }
    }
    fn git(&mut self, rest: &[String]) {
        // The folder that Git starts in, and the repository when the command names one.
        let (mut at, mut named) = (self.at.clone(), None);
        let mut words = rest.iter();
        while let Some(word) = words.next().filter(|word| word.starts_with('-')) {
            let (name, value) = match word.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (&**word, None),
            };
            if name == "-c" {
                words.next();
            }
            if !["-C", "--work-tree", "--git-dir"].contains(&name) {
                continue;
            }
            let Some(to) = value.or_else(|| words.next().map(|word| &**word)) else {
                return;
            };
            let to = self.go(at.as_deref(), to);
            if name == "-C" {
                at = to
            } else {
                named = Some(to.map(|to| to.trim_end_matches("/.git").to_owned()))
            }
        }
        self.ran.extend(named.unwrap_or(at))
    }
    /// Where this path leads from there.
    fn go(&self, at: Option<&str>, to: &str) -> Option<String> {
        let to = (self.plain)(to);
        if to.contains('$') || to.starts_with('~') || to.contains('%') {
            return None;
        }
        let whole = to.starts_with('/') || to.as_bytes().get(1) == Some(&b':');
        let (from, rest) = match whole {
            true => {
                let mut all = self.projects.iter().filter_map(|p| to.strip_prefix(&**p));
                (
                    "",
                    all.find(|rest| rest.is_empty() || rest.starts_with('/'))?,
                )
            }
            false => (at?, &*to),
        };
        let mut path: Vec<_> = from.split('/').filter(|part| !part.is_empty()).collect();
        for part in rest.split('/') {
            match part {
                "" | "." => {}
                ".." => drop(path.pop()?),
                part => path.push(part),
            }
        }
        Some(path.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(line: &str) -> Vec<String> {
        from("", line)
    }
    fn from(dir: &str, line: &str) -> Vec<String> {
        let projects = ["/ev/proje".to_owned(), "/disk/proje".to_owned()];
        ran(line, dir, &projects, &|text| text.replace('\\', "/"))
    }

    #[test]
    fn git_ran_where_the_command_has_gone() {
        for (line, place) in [
            ("cd ana && git status", "ana"),
            ("cd './bilgi/yan'; git log", "bilgi/yan"),
            ("cd \"/ev/proje/bilgi yan\" && git diff", "bilgi yan"),
            (r"cd bilgi\ yan && git diff", "bilgi yan"),
            (r"cd /d bilgi\yan & git.exe diff", "bilgi/yan"),
            ("cd yan\nls\ncd ../ana\nGIT_PAGER=cat git log", "ana"),
            ("git -C ana -c a.b=c log", "ana"),
            ("git --git-dir=ana/.git --work-tree ana log", "ana"),
            ("bash -lc cd ana && git status", "ana"),
            ("bash -lc 'cd ana && git status'", "ana"),
            (
                "pwsh -NoProfile -Command \"Set-Location -LiteralPath 'ana'; git status\"",
                "ana",
            ),
            ("(cd yan && ls); git status", ""),
            ("bash -c 'cd yan && make'; git status", ""),
            ("cd /disk/proje/ana && git status", "ana"),
            (
                "cd ana && git commit -F - <<'SON'\ncd yan\ngit x\nSON",
                "ana",
            ),
        ] {
            let last = places(line).pop();
            assert_eq!(last.as_deref(), Some(place), "{line}");
        }
    }

    #[test]
    fn a_name_alone_is_no_work() {
        for line in [
            "cd ../baska && git commit -m \"ana: cd ana\"",
            "cat ana/.gitignore",
            "cd ana && ls",
            "echo git; cd ana",
            "cd $DIR && git status",
            "cd ~/ana && git status",
            "cd - && git status",
            "cd /ev/proje-2/ana && git status",
            "# cd ana; git status",
        ] {
            assert_eq!(places(line), [""; 0], "{line}");
        }
        assert_eq!(places("git push origin ana; git log -C ana"), ["", ""]);
        // It began somewhere else.
        assert_eq!(from("/ev/baska", "git -C ana log"), [""; 0]);
        assert_eq!(from("/ev/proje/yan", "git log"), ["yan"]);
        assert_eq!(from("/ev/proje/yan", "cd ../ana; git log"), ["ana"]);
    }
}
