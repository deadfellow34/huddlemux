//! A command line taken apart as a shell does it. It has to be right for more than one shell, so
//! where they differ more is looked at rather than less.

/// Programs that run another line, which they are given as one word or as their input.
pub(super) const SHELLS: [&str; 18] = [
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "eval",
    "ssh",
    "su",
    "cmd",
    "powershell",
    "pwsh",
    "xargs",
    "trap",
    "watch",
    "tmux",
    "screen",
    "parallel",
];
/// What these read is a text.
const TEXTS: [&str; 5] = ["cat", "tee", "git", "gh", "glab"];
/// So many texts within one line are left out. Each is looked for up to the end.
const DOCS: usize = 32;
/// So far the end of a `$(` within quotes is looked for, and so far for all of them together.
const FAR: usize = 16_000;
const ALL: usize = 400_000;
/// So many quotes and `$(` within each other are looked at.
const NESTED: usize = 8;

/// A word as it stands there and in small letters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Word {
    pub raw: String,
    pub low: String,
}
impl Word {
    pub fn new(raw: String) -> Self {
        let low = raw.to_lowercase();
        Self { raw, low }
    }
}
/// How a command stands in another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    /// `$(x)`: what it writes is a word of the other one.
    Output,
    /// `<(x)`: the other one can read what it writes.
    File,
    /// `(x)` and `{ x; }`, where another program could stand.
    Group,
    /// Only a part of a word, as in `a=$(x)`, or anything else.
    Part,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// The outer command, and how many of its words come before.
    pub of: usize,
    pub after: usize,
    pub how: How,
}
#[derive(Debug, Default)]
pub(super) struct Command {
    pub words: Vec<Word>,
    /// The one before it, and whether it reads what that one writes.
    pub from: Option<usize>,
    pub piped: bool,
    pub inside: Option<Place>,
}

/// The program that a word names, without its folder.
pub(super) fn program(word: &str) -> &str {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let ends = [".exe", ".cmd", ".bat"];
    let name = ends
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(name);
    // `npx npm@latest`.
    let version = name.split_once('@').map(|(name, _)| name);
    version.filter(|name| !name.is_empty()).unwrap_or(name)
}

/// `C:\x`, `\\x` and `.\x` are folders of Windows, where a `\` hides nothing.
fn folder(word: &str) -> bool {
    let mut signs = word.chars();
    let drive = signs.next().is_some_and(|c| c.is_ascii_alphabetic());
    let begins = |with: &str| word.starts_with(with);
    drive && signs.as_str().starts_with(":\\") || [r"\\", r".\", r"..\"].into_iter().any(begins)
}
/// The name after `<<`, and where it ends.
fn doc_name(text: &[char], mut at: usize) -> (String, usize) {
    while matches!(text.get(at), Some('-' | ' ' | '\t')) {
        at += 1
    }
    let mut name = String::new();
    while let Some(&c) = text.get(at)
        && !c.is_whitespace()
        && !";&|<>()".contains(c)
    {
        at += 1;
        if !matches!(c, '\'' | '"' | '\\') {
            name.push(c)
        }
    }
    (name, at)
}
/// Where the text up to a line with this name ends, and what comes after that line.
fn doc(text: &[char], mut from: usize, name: &str) -> Option<(usize, usize)> {
    while from < text.len() {
        let rest = &text[from..];
        let len = rest.iter().position(|c| *c == '\n').unwrap_or(rest.len());
        let line: String = rest[..len].iter().take(256).collect();
        let next = (from + len + 1).min(text.len());
        if line.trim() == name {
            return Some((from, next));
        }
        from = next.max(from + 1)
    }
    None
}
/// Where the `$(` ends whose inner part begins here. None as soon as anything in it has no end:
/// to go on would mean to look at the same signs again and again.
fn inner_ends(text: &[char], mut at: usize, nested: usize) -> Option<usize> {
    let mut open = 1;
    let mut docs = Vec::new();
    let single = |at: usize| Some(at + 1 + text[at + 1..].iter().position(|c| *c == '\'')?);
    while let Some(&c) = text.get(at) {
        match c {
            '\\' => at += 1,
            '\'' => at = single(at).unwrap_or(at),
            '"' => at = quote_ends(text, at + 1, nested.checked_sub(1)?)?,
            '(' => open += 1,
            ')' if open == 1 => return Some(at),
            ')' => open -= 1,
            '<' if text[at..].starts_with(&['<', '<', '<']) => at += 2,
            '<' if text.get(at + 1) == Some(&'<') && docs.len() < DOCS => {
                let (name, end) = doc_name(text, at + 2);
                docs.push(name);
                at = end - 1
            }
            '\n' => {
                for name in docs.drain(..).filter(|name| !name.is_empty()) {
                    at = doc(text, at + 1, &name).map_or(at, |(_, next)| next - 1)
                }
            }
            _ => {}
        }
        at += 1
    }
    None
}
/// Where the `"` ends whose text begins here. Quotes within `$(` are others.
fn quote_ends(text: &[char], mut at: usize, nested: usize) -> Option<usize> {
    while let Some(&c) = text.get(at) {
        match c {
            '"' => return Some(at),
            '\\' => at += 1,
            '$' if text.get(at + 1) == Some(&'(') => at = inner_ends(text, at + 2, nested)?,
            _ => {}
        }
        at += 1
    }
    None
}

struct Reader<'a> {
    text: &'a [char],
    at: usize,
    all: Vec<Command>,
    /// The command that the next word belongs to.
    now: usize,
    word: Option<String>,
    /// The commands around it, each with the sign that began the inner one.
    around: Vec<(char, usize)>,
    /// Where the commands of this line begin.
    line: usize,
    docs: Vec<String>,
    seen: usize,
    /// How far may still be looked ahead.
    ahead: usize,
    deep: usize,
}

/// The commands of a line. `deep` says how many scripts within scripts are looked at.
pub(super) fn commands(line: &str, deep: usize) -> Vec<Command> {
    let text: Vec<_> = line.chars().collect();
    read(&text, deep)
}
fn read(text: &[char], deep: usize) -> Vec<Command> {
    let mut reader = Reader {
        text,
        at: 0,
        all: vec![Command::default()],
        now: 0,
        word: None,
        around: Vec::new(),
        line: 0,
        docs: Vec::new(),
        seen: 0,
        ahead: ALL,
        deep,
    };
    while let Some(c) = reader.next() {
        reader.sign(c)
    }
    reader.end();
    reader.all
}

impl Reader<'_> {
    fn next(&mut self) -> Option<char> {
        let c = self.text.get(self.at).copied();
        self.at += usize::from(c.is_some());
        c
    }
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }
    fn push(&mut self, c: char) {
        self.word.get_or_insert_default().push(c)
    }
    fn end(&mut self) {
        if let Some(word) = self.word.take().filter(|w| !w.is_empty()) {
            self.all[self.now].words.push(Word::new(word))
        }
    }
    /// The next word belongs to another command.
    fn part(&mut self, piped: bool) {
        self.end();
        let now = &mut self.all[self.now];
        if now.words.is_empty() {
            if piped && !now.piped {
                // A group stands there, and what comes before it is not in the pipe.
                (now.from, now.piped) = (None, true)
            }
            return;
        }
        let (from, inside) = (Some(self.now), now.inside);
        self.begin(Command {
            from,
            piped,
            inside,
            ..Default::default()
        })
    }
    fn begin(&mut self, command: Command) {
        self.now = self.all.len();
        self.all.push(command)
    }
    /// A command within another one, whose words go on after it.
    fn inner(&mut self, sign: char) {
        let input = self.at > 1 && self.text[self.at - 2] == '<';
        let first = self.all[self.now].words.is_empty();
        let how = match (sign, self.word.as_deref()) {
            ('`', None) | ('(', Some("$")) => How::Output,
            ('(', None) if input => How::File,
            ('(' | '{', None) if first => How::Group,
            _ => How::Part,
        };
        self.end();
        let outer = &self.all[self.now];
        // The `$` or the `<` is a word of its own.
        let own = how == How::File || how == How::Output && sign == '(';
        let inside = Some(Place {
            of: self.now,
            after: outer.words.len() - usize::from(own),
            how,
        });
        // What a group is given goes to its first command.
        let (from, piped) = match how {
            How::Group => (outer.from, outer.piped),
            _ => (None, false),
        };
        self.around.push((sign, self.now));
        self.begin(Command {
            from,
            piped,
            inside,
            ..Default::default()
        })
    }
    fn outer(&mut self, sign: char) -> bool {
        self.end();
        let known = self.around.pop_if(|(began, _)| *began == sign);
        if let Some((_, now)) = known {
            self.now = now
        }
        known.is_some()
    }

    fn sign(&mut self, c: char) {
        let before = self.at.checked_sub(2).map(|at| self.text[at]);
        match c {
            '\'' | '"' => self.quoted(c, before == Some('$')),
            '\\' => self.escaped(),
            '#' if self.word.is_none() => {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.at += 1
                }
            }
            '\n' => self.line_ends(),
            // PowerShell goes on in the next line after this sign.
            '`' if matches!(self.peek(), Some('\n' | '\r')) => {
                self.end();
                self.skip_line()
            }
            '`' => {
                if !self.outer('`') {
                    self.inner('`')
                }
            }
            '(' => self.inner('('),
            ')' => {
                if !self.outer('(') {
                    self.part(false)
                }
            }
            '{' if self.starts() && self.peek().is_some_and(char::is_whitespace) => self.inner('{'),
            '}' if self.starts() && self.outer('{') => {}
            // Where the output goes, as in `2>&1` and `&>x`.
            '&' if matches!(before, Some('>' | '<')) => {}
            '&' if self.peek() == Some('>') => self.end(),
            '|' => self.part(before != Some('|') && self.peek() != Some('|')),
            ';' | '&' | '\r' => self.part(false),
            '<' if self.peek() == Some('<') => self.input(),
            '<' | '>' => self.redirected(c),
            c if c.is_whitespace() => self.end(),
            c => self.push(c),
        }
    }
    /// Whether the next word is the first one of a command.
    fn starts(&self) -> bool {
        self.word.is_none() && self.all[self.now].words.is_empty()
    }
    /// Where the quote that has just begun ends. One that never does is a sign as any other, as
    /// in a text for a program.
    fn closes(&mut self, quote: char, escapes: bool) -> Option<usize> {
        let mut at = self.at;
        while let Some(&c) = self.text.get(at) {
            if c == quote {
                return Some(at);
            }
            if c == '$' && quote == '"' && self.text.get(at + 1) == Some(&'(') {
                let far = (at + 2 + FAR.min(self.ahead)).min(self.text.len());
                let end = inner_ends(&self.text[..far], at + 2, NESTED);
                self.ahead = self.ahead.saturating_sub(end.unwrap_or(far) - at);
                at = end.unwrap_or(at)
            }
            at += 1 + usize::from(escapes && c == '\\')
        }
        None
    }
    fn quoted(&mut self, quote: char, dollar: bool) {
        let escapes = quote == '"' || dollar;
        let Some(end) = self.closes(quote, escapes) else {
            return self.push(quote);
        };
        let mut word = self.word.take().unwrap_or_default();
        if dollar && quote == '\'' {
            word.pop();
        }
        while self.at < end {
            let c = self.text[self.at];
            self.at += 1;
            let hidden = match self.peek() {
                Some(next) if escapes && c == '\\' => match quote {
                    '"' => matches!(next, '"' | '\\' | '`' | '$'),
                    _ => matches!(next, '\'' | '\\'),
                },
                _ => false,
            };
            if hidden {
                word.push(self.text[self.at]);
                self.at += 1
            } else {
                word.push(c)
            }
        }
        self.at = end + 1;
        self.word = Some(word)
    }
    fn escaped(&mut self) {
        match self.peek() {
            // The line goes on in the next one.
            Some('\n' | '\r') => self.skip_line(),
            Some(c @ (' ' | '\'' | '"')) => {
                self.push('\\');
                if c == ' ' && self.word.as_deref().is_some_and(folder) {
                    return;
                }
                self.word.as_mut().map(String::pop);
                self.at += 1;
                self.push(c)
            }
            // Windows writes its folders with it.
            _ => self.push('\\'),
        }
    }
    fn skip_line(&mut self) {
        self.at += usize::from(self.peek() == Some('\r'));
        self.at += usize::from(self.peek() == Some('\n'))
    }
    fn redirected(&mut self, sign: char) {
        self.end();
        self.push(sign);
        while self.peek() == Some(sign) {
            self.at += 1;
            self.push(sign)
        }
        self.end()
    }
    /// `<<END` and `<<<text`.
    fn input(&mut self) {
        if self.text.get(self.at + 1) == Some(&'<') || self.seen == DOCS {
            return self.redirected('<');
        }
        self.end();
        let (name, end) = doc_name(self.text, self.at + 1);
        self.at = end;
        if !name.is_empty() {
            self.seen += 1;
            self.docs.push(name)
        }
    }
    fn line_ends(&mut self) {
        self.part(false);
        let docs = std::mem::take(&mut self.docs);
        if docs.is_empty() {
            self.line = self.now;
            return;
        }
        let names = |programs: &[&str]| {
            let of = self.all[self.line..].iter().flat_map(|c| &c.words);
            of.into_iter().any(|w| programs.contains(&program(&w.low)))
        };
        let text = names(&TEXTS) && !names(&SHELLS);
        let known = self.all.len();
        for name in docs {
            let Some((end, next)) = doc(self.text, self.at, &name) else {
                continue;
            };
            if !text {
                if self.deep == 0 {
                    break;
                }
                let inside = read(&self.text[self.at..end], self.deep - 1);
                let first = self.all.len();
                self.all.extend(inside.into_iter().map(|command| Command {
                    from: command.from.map(|at| at + first),
                    inside: command.inside.map(|place| Place {
                        of: place.of + first,
                        ..place
                    }),
                    ..command
                }));
            }
            self.at = next
        }
        if self.all.len() > known {
            let now = std::mem::take(&mut self.all[self.now]);
            self.begin(now)
        }
        self.line = self.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(line: &str) -> Vec<String> {
        let all = commands(line, 2).into_iter();
        let all = all.map(|c| {
            let words: Vec<_> = c.words.into_iter().map(|w| w.raw).collect();
            words.join(" ")
        });
        all.filter(|line| !line.is_empty()).collect()
    }

    #[test]
    fn a_line_falls_into_its_commands() {
        for (line, wanted) in [
            ("a b; c&&d||e|f", &["a b", "c", "d", "e", "f"][..]),
            ("a $(b c) d", &["a $ d", "b c"]),
            ("a `b c` d", &["a d", "b c"]),
            ("(a; b) && c", &["c", "a", "b"]),
            ("a 2>&1 b &>c d", &["a 2 > 1 b > c d"]),
            ("a \\\r\n  b", &["a b"]),
            ("a `\n  b", &["a b"]),
            ("a 'b c' \"d \\\" e\" $'f\\'g'", &["a b c d \" e f'g"]),
            ("a # b'\nc", &["a", "c"]),
            ("a#b $#", &["a#b $#"]),
            ("don't a; b", &["don't a", "b"]),
            ("a)b", &["a", "b"]),
            (r"a C:\b\ /s", &["a C:\\b\\ /s"]),
            (r"a ..\b\ /s \\c\ d", &["a ..\\b\\ /s \\\\c\\ d"]),
            (r"a b\ c\'d", &["a b c'd"]),
            ("a \"$(b \"c; d\")\"; e", &["a $(b \"c; d\")", "e"]),
            (
                "a \"$(b ')\"' \"$(c \"d\")\")\"; e",
                &["a $(b ')\"' \"$(c \"d\")\")", "e"],
            ),
            ("a \"$(b\"; c", &["a $(b", "c"]),
        ] {
            assert_eq!(lines(line), wanted, "{line}");
        }
        assert!(lines("").is_empty());
    }
    #[test]
    fn the_input_of_a_program_is_a_script_or_a_text() {
        let after = "\ndon't b\nEND\nc 'd'";
        assert_eq!(lines(&format!("cat <<END >x{after}")), ["cat > x", "c d"]);
        let shell = lines(&format!("cat <<'END' | sh{after}"));
        assert_eq!(shell, ["cat", "sh", "don't b", "c d"]);
        assert_eq!(lines(&format!("x <<-END{after}")), ["x", "don't b", "c d"]);
        assert_eq!(lines("a $((1<<2))\nb"), ["a $", "1", "b"]);
        assert_eq!(lines("sh <<< 'a b'"), ["sh <<< a b"]);
        assert_eq!(lines("cat <<A <<B\na\nA\nb\nB\nc"), ["cat", "c"]);
    }
    #[test]
    fn a_text_within_a_quoted_command_ends_no_quote() {
        let text = "a 5\" b (c\nit's; d\n";
        let line = format!("git commit -m \"$(cat <<'EOF'\n{text}EOF\n)\" && e");
        let whole = format!("git commit -m $(cat <<'EOF'\n{text}EOF\n)");
        assert_eq!(lines(&line), [&*whole, "e"]);
        assert_eq!(lines("a \"$(b $((1<<2)) <<<c)\" d").len(), 1);
    }
    #[test]
    fn a_command_knows_who_is_given_what_it_writes() {
        let all = commands("a <(b | c) `d` && e (f; g)", 0);
        let of = |name: &str| {
            let at = all
                .iter()
                .position(|c| c.words.iter().any(|w| w.raw == name));
            let place = all[at.unwrap()].inside?;
            Some((&*all[place.of].words[0].raw, place.after, place.how))
        };
        for (name, wanted) in [
            ("b", ("a", 1, How::File)),
            ("c", ("a", 1, How::File)),
            ("d", ("a", 2, How::Output)),
            ("f", ("e", 1, How::Part)),
            ("g", ("e", 1, How::Part)),
        ] {
            assert_eq!(of(name), Some(wanted), "{name}");
        }
        assert_eq!((of("a"), of("e")), (None, None));
        let how = |line: &str| commands(line, 0)[1].inside.map(|p| (p.after, p.how));
        for (line, wanted) in [
            ("$(b)", (0, How::Output)),
            ("a -c $(b)", (2, How::Output)),
            ("a=$(b)", (1, How::Part)),
            ("(b) | c", (0, How::Group)),
            ("{ b; } | c", (0, How::Group)),
        ] {
            assert_eq!(how(line), Some(wanted), "{line}");
        }
    }
    #[test]
    fn a_group_takes_part_in_a_pipe() {
        let all = commands("x; { a || b; } | c", 0);
        let at = |name: &str| {
            all.iter()
                .position(|c| c.words.iter().any(|w| w.raw == name))
        };
        let of = |name: &str| &all[at(name).unwrap()];
        assert_eq!((of("c").from, of("c").piped), (None, true));
        assert_eq!(of("b").inside.map(|p| p.of), at("c"));
        let all = commands("a | (b; c)", 0);
        assert_eq!((all[2].from, all[2].piped), (Some(0), true));
        assert_eq!(lines("a {b} { c; }"), ["a {b} { c", "}"]);
    }
    #[test]
    fn a_pipe_joins_two_commands() {
        let all = commands("a | b |& c && d || e", 0);
        let joined: Vec<_> = all.iter().map(|c| (c.from, c.piped)).collect();
        let wanted = [
            (None, false),
            (Some(0), true),
            (Some(1), true),
            (Some(2), false),
            (Some(3), false),
        ];
        assert_eq!(joined, wanted);
    }
    #[test]
    fn a_long_line_takes_no_long_time() {
        let start = std::time::Instant::now();
        for part in [
            "'\"",
            "<<a\n",
            "(",
            "`a",
            "\\\"",
            "sh <<a\nb\na\n",
            "$'\\'",
            "\"$(",
            "\"$(' ",
            "\"$(\"",
            "\"$(<<a\n",
        ] {
            commands(&part.repeat(40_000), 4);
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
}
