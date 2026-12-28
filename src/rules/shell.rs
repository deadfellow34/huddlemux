//! A command line taken apart as a shell does it. Where shells differ it is read in more than
//! one way, and a rule that stands in one of them counts.
use super::{
    braces::{self, Marks},
    room::Room,
};

mod ahead;
mod input;
pub(super) use ahead::escape;
use ahead::{Ahead, Doc};
pub(super) use input::{is_input, remote, sourced};

/// Programs that run another line, which they are given as one word or as their input.
pub(super) const SHELLS: [&str; 21] = [
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "ash",
    "csh",
    "tcsh",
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
/// So many texts whose end is missing are looked for in one line. For a shell the first one of
/// them goes on to the end of the line.
const DOCS: usize = 32;

/// Which shell a line is read for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// For Windows as well, where a `\\` parts folders and hides nothing.
    Loose,
    Bash,
    Zsh,
    Dash,
}
/// Where another shell may see something else, and where nobody can say what one sees.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Doubts {
    pub bash: bool,
    pub zsh: bool,
    pub dash: bool,
    pub flat: bool,
}
impl Doubts {
    pub fn add(&mut self, more: Self) {
        self.bash |= more.bash;
        self.zsh |= more.zsh;
        self.dash |= more.dash;
        self.flat |= more.flat
    }
}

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    /// The outer command, and how many of its words come before.
    pub of: usize,
    pub after: usize,
    pub how: How,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Command {
    pub words: Vec<Word>,
    /// Those with braces outside of quotes, and where these stand.
    pub braces: Vec<(usize, Marks)>,
    /// Those that only say where the input and the output go.
    pub aside: Vec<usize>,
    /// What the shell runs within the quotes of its words: `$(x)` and what stands between
    /// backticks.
    pub quoted: Vec<String>,
    /// The text behind `<<` that it reads.
    pub reads: Option<String>,
    /// It stands in a text for a program that is no shell as far as is known.
    pub text: bool,
    /// The one before it, and whether it reads what that one writes.
    pub from: Option<usize>,
    pub piped: bool,
    pub inside: Option<Place>,
}

/// No system starts a program with a longer path.
pub(super) const PATH: usize = 8192;

/// The program that a word names, without its folder.
pub(super) fn program(word: &str) -> &str {
    if word.len() > PATH {
        return word;
    }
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
struct Reader<'a> {
    text: &'a [char],
    ahead: Ahead<'a>,
    room: &'a mut Room,
    at: usize,
    all: Vec<Command>,
    /// The command that the next word belongs to.
    now: usize,
    word: Option<String>,
    marks: Marks,
    /// So many `$` stand right before this sign.
    dollars: usize,
    /// The word goes on behind a `$(x)`, so a `#` begins no comment.
    goes_on: bool,
    /// The next word says where the input or the output goes.
    target: bool,
    /// Up to here signs belong to `$((1 << 2))`.
    math: usize,
    /// The commands around it, each with the sign that began the inner one, and whether its
    /// word goes on after that.
    around: Vec<(char, usize, bool)>,
    /// Where the commands of this line begin.
    line: usize,
    /// The texts that begin in the next line, each with the command that reads it.
    docs: Vec<(usize, Doc)>,
    /// The texts without an end.
    missed: usize,
    deep: usize,
    /// Whether a shell reads it.
    sure: bool,
}

/// The commands of a line. `deep` says how many scripts within scripts are looked at.
pub(super) fn commands(line: &str, deep: usize) -> Vec<Command> {
    let mut room = Room::new(line.len());
    let text: Vec<_> = line.chars().collect();
    read(&text, Way::Loose, deep, true, &mut room).0
}
/// The same for one shell, with what another one may see in it.
pub(super) fn read(
    text: &[char],
    way: Way,
    deep: usize,
    sure: bool,
    room: &mut Room,
) -> (Vec<Command>, Doubts) {
    let mut reader = Reader {
        text,
        ahead: Ahead::new(text, way),
        room,
        at: 0,
        all: vec![Command::default()],
        now: 0,
        word: None,
        marks: Marks::new(),
        dollars: 0,
        goes_on: false,
        target: false,
        math: 0,
        around: Vec::new(),
        line: 0,
        docs: Vec::new(),
        missed: 0,
        deep,
        sure,
    };
    while let Some(c) = reader.next() {
        reader.sign(c)
    }
    reader.end();
    if reader.ahead.lost {
        reader.room.lost(sure)
    }
    (reader.all, reader.ahead.doubts)
}
/// A line in which no quote, no comment and no text hides anything.
pub(super) fn flat(text: &[char]) -> Vec<char> {
    let mut flat = Vec::with_capacity(text.len());
    for &c in text {
        match c {
            '\'' | '"' | '\\' => {}
            '#' => flat.push(' '),
            '<' if flat.last() == Some(&'<') => {}
            c => flat.push(c),
        }
    }
    flat
}

/// The commands with other words. `None` for one that keeps its own.
fn rebuilt(
    all: &[Command],
    mut new: impl FnMut(&Command) -> Option<Vec<Vec<Word>>>,
) -> Option<Vec<Command>> {
    let new: Vec<_> = all.iter().map(&mut new).collect();
    if new.iter().all(Option::is_none) {
        return None;
    }
    // What stood behind so many words stands behind more or fewer now.
    let sums = |words: &Vec<Vec<Word>>| {
        let mut sum = 0;
        let more = words.iter().map(|w| {
            sum += w.len();
            sum
        });
        [0].into_iter().chain(more).collect()
    };
    let sums: Vec<Option<Vec<usize>>> = new.iter().map(|w| w.as_ref().map(sums)).collect();
    let after = |place: Place| {
        let sums = sums[place.of].as_ref();
        let after = sums.and_then(|sums| sums.get(place.after).or(sums.last()));
        Place {
            after: *after.unwrap_or(&place.after),
            ..place
        }
    };
    let places: Vec<_> = all.iter().map(|c| c.inside.map(after)).collect();
    let all = all.iter().zip(new).zip(places);
    let all = all.map(|((command, words), inside)| match words {
        Some(words) => Command {
            words: words.into_iter().flatten().collect(),
            from: command.from,
            piped: command.piped,
            text: command.text,
            inside,
            ..Command::default()
        },
        None => Command {
            inside,
            ..command.clone()
        },
    });
    Some(all.collect())
}
/// The commands with the words that `{a,b}` stands for.
pub(super) fn written_out(all: &[Command], sure: bool, room: &mut Room) -> Option<Vec<Command>> {
    rebuilt(all, |command| {
        let sure = sure && !command.text;
        let own = |word: &Word| vec![word.clone()];
        let mut words: Vec<_> = command.words.iter().map(own).collect();
        let mut spread = false;
        for (at, marks) in &command.braces {
            if let Some(many) = braces::words(&command.words[*at].raw, marks, sure, room) {
                words[*at] = many.into_iter().map(Word::new).collect();
                spread = true
            }
        }
        // Where the output goes is no longer known in there.
        spread.then_some(words)
    })
}
/// The commands without what says where the input and the output go: `git >x push`.
pub(super) fn bare(all: &[Command]) -> Option<Vec<Command>> {
    rebuilt(all, |command| {
        let mut aside = command.aside.iter().peekable();
        let words = command.words.iter().enumerate().map(|(at, word)| {
            let keep = aside.next_if_eq(&&at).is_none();
            keep.then(|| word.clone()).into_iter().collect()
        });
        (!command.aside.is_empty()).then(|| words.collect())
    })
}

impl Reader<'_> {
    fn loose(&self) -> bool {
        self.ahead.way == Way::Loose
    }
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
        self.goes_on = false;
        let marks = std::mem::take(&mut self.marks);
        let Some(word) = self.word.take().filter(|w| !w.is_empty()) else {
            return;
        };
        let now = &mut self.all[self.now];
        if marks.len() > 1 {
            now.braces.push((now.words.len(), marks))
        }
        if std::mem::take(&mut self.target) {
            now.aside.push(now.words.len())
        }
        now.words.push(Word::new(word))
    }
    /// A brace or a comma outside of quotes.
    fn mark(&mut self, c: char, dollars: usize) {
        let word = self.word.as_deref().unwrap_or_default();
        let variable = c == '{' && dollars > 0;
        self.marks
            .push((word.len(), if variable { '$' } else { c }))
    }
    /// The next word belongs to another command.
    fn part(&mut self, piped: bool) {
        self.end();
        self.target = false;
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
    /// Where a command stands that begins here within the one of now.
    fn place(&mut self, sign: char) -> Place {
        let input = self.at > 1 && self.text[self.at - 2] == '<';
        let first = self.all[self.now].words.is_empty();
        let how = match (sign, self.word.as_deref()) {
            ('`', None) | ('(', Some("$")) => How::Output,
            ('(', None) if input => How::File,
            ('(' | '{', None) if first => How::Group,
            _ => How::Part,
        };
        self.end();
        // The `$` or the `<` is a word of its own.
        let own = how == How::File || how == How::Output && sign == '(';
        Place {
            of: self.now,
            after: self.all[self.now]
                .words
                .len()
                .saturating_sub(usize::from(own)),
            how,
        }
    }
    /// A command within another one, whose words go on after it.
    fn inner(&mut self, sign: char) {
        let place = self.place(sign);
        let outer = &self.all[self.now];
        // What a group is given goes to its first command.
        let (from, piped) = match place.how {
            How::Group => (outer.from, outer.piped),
            _ => (None, false),
        };
        self.around.push((sign, self.now, place.how != How::Group));
        self.target = false;
        self.begin(Command {
            from,
            piped,
            inside: Some(place),
            ..Default::default()
        })
    }
    fn outer(&mut self, sign: char) -> bool {
        self.end();
        self.target = false;
        let known = self.around.pop_if(|(began, ..)| *began == sign);
        if let Some((_, now, goes_on)) = known {
            self.now = now;
            self.goes_on = goes_on
        }
        known.is_some()
    }
    /// Commands that were read by themselves. Those that stand in no other one stand here.
    fn adopt(&mut self, inside: Vec<Command>, place: Option<Place>, text: bool) {
        let first = self.all.len();
        self.all.extend(inside.into_iter().map(|command| {
            let own = command.inside.map(|place| Place {
                of: place.of + first,
                ..place
            });
            Command {
                from: command.from.map(|at| at + first),
                inside: own.or(place),
                text: command.text || text,
                ..command
            }
        }))
    }
    fn inside(&mut self, text: &[char], deep: usize, sure: bool) -> Vec<Command> {
        let (all, doubts) = read(text, self.ahead.way, deep, sure, self.room);
        if sure {
            self.ahead.doubts.add(doubts)
        }
        all
    }

    fn sign(&mut self, c: char) {
        let before = self.at.checked_sub(2).map(|at| self.text[at]);
        let (loose, dollars) = (self.loose(), std::mem::take(&mut self.dollars));
        match c {
            '\'' | '"' => self.quoted(c, dollars),
            '\\' if loose => self.escaped(),
            '\\' => self.taken(),
            '#' if self.word.is_none() && self.at > self.math && (loose || !self.goes_on) => {
                self.ahead.doubts.bash |= self.goes_on;
                while self.peek().is_some_and(|c| c != '\n') {
                    self.at += 1
                }
            }
            '\n' => self.line_ends(),
            '$' => {
                self.dollars = dollars + 1;
                self.push('$');
                if self.peek() == Some('{') {
                    self.ahead.variable(self.at + 1)
                }
            }
            '`' if !loose => self.ticked(),
            // PowerShell goes on in the next line after this sign.
            '`' if matches!(self.peek(), Some('\n' | '\r')) => {
                self.ahead.doubts.bash = true;
                self.end();
                self.skip_line()
            }
            '`' => {
                // A `\\` in there means something else to a shell of Unix.
                self.ahead.doubts.bash = true;
                if !self.outer('`') {
                    self.inner('`')
                }
            }
            '(' => {
                self.math = self.ahead.math(self.at - 1).unwrap_or(self.math);
                self.inner('(')
            }
            ')' => {
                if !self.outer('(') {
                    self.part(false)
                }
            }
            '{' if self.starts() && self.peek().is_some_and(char::is_whitespace) => self.inner('{'),
            '}' if self.starts() && self.outer('{') => {}
            // Where the output goes, as in `2>&1`, `&>x` and `>|x`.
            '&' if self.target && matches!(before, Some('>' | '<')) => {}
            '|' if self.target && before == Some('>') => {}
            '&' if self.peek() == Some('>') => self.end(),
            '|' => self.part(before != Some('|') && self.peek() != Some('|')),
            ';' | '&' => self.part(false),
            '<' if self.peek() == Some('<') && self.at > self.math => self.input(),
            '<' | '>' => self.redirected(c),
            '{' | '}' | ',' => {
                self.mark(c, dollars);
                self.push(c)
            }
            ' ' | '\t' => self.end(),
            c if c.is_whitespace() => self.odd_blank(c),
            c => self.push(c),
        }
    }
    /// A blank for PowerShell, and a sign as any other for a shell of Unix.
    fn odd_blank(&mut self, c: char) {
        self.ahead.doubts.bash = true;
        match (self.loose(), c) {
            (false, _) => self.push(c),
            (_, '\r') => self.part(false),
            _ => self.end(),
        }
    }
    /// Whether the next word is the first one of a command.
    fn starts(&self) -> bool {
        self.word.is_none() && self.all[self.now].words.is_empty()
    }
    /// A quote. One that never ends is a sign as any other, as in a text for a program.
    fn quoted(&mut self, quote: char, dollars: usize) {
        let way = self.ahead.way;
        if dollars > 0 && quote == '\'' {
            self.ahead.doubts.dash = true;
            // The end of `$$`, or the begin of `$'`.
            self.ahead.doubts.bash |= dollars > 1;
            self.ahead.doubts.zsh |= dollars > 1
        }
        let dollar = match way {
            Way::Loose | Way::Zsh => dollars > 0,
            Way::Bash => dollars % 2 == 1,
            Way::Dash => false,
        };
        let escapes = quote == '"' || dollar;
        let Some((end, own)) = self.ahead.quote(self.at, quote, escapes) else {
            self.ahead.doubts.flat |= way != Way::Loose;
            return self.push(quote);
        };
        let texts = own
            .iter()
            .map(|own| self.text[own.clone()].iter().collect());
        self.all[self.now].quoted.extend(texts);
        let mut own = own.into_iter().filter(|_| way != Way::Loose).peekable();
        let mut word = self.word.take().unwrap_or_default();
        if dollar {
            word.pop();
        }
        while self.at < end {
            // A command in there is read later, as it stands there.
            if let Some(own) = own.next_if(|own| own.start == self.at) {
                word.extend(&self.text[own.clone()]);
                self.at = own.end;
                continue;
            }
            let c = self.text[self.at];
            self.at += 1;
            let hidden = match self.peek().filter(|_| escapes && c == '\\') {
                Some('\n') if quote == '"' && way != Way::Loose => {
                    self.at += 1;
                    continue;
                }
                Some(next) if quote == '"' => {
                    self.ahead.doubts.bash = true;
                    matches!(next, '"' | '\\' | '`' | '$').then_some((next, 1))
                }
                Some(_) => escape(&self.text[self.at..end]),
                None => None,
            };
            let (sign, more) = hidden.unwrap_or((c, 0));
            // Here a shell ends the text, whatever comes behind it.
            if sign == '\0' {
                break;
            }
            word.push(sign);
            self.at += more
        }
        self.at = end + 1;
        self.word = Some(word)
    }
    /// A shell of Unix takes the sign behind a `\` as it is.
    fn taken(&mut self) {
        match self.peek() {
            Some('\n') => self.at += 1,
            Some(c) => {
                self.at += 1;
                self.push(c)
            }
            None => self.push('\\'),
        }
    }
    /// A command between backticks, where a `\` stands before each one that belongs to a further
    /// command in there.
    fn ticked(&mut self) {
        let Some(end) = self.ahead.tick(self.at) else {
            self.ahead.doubts.flat = true;
            return self.push('`');
        };
        let inside = without_ticks(&self.text[self.at..end]);
        let place = self.place('`');
        self.at = end + 1;
        let inside = self.inside(&inside, self.deep, self.sure);
        self.adopt(inside, Some(place), false);
        self.goes_on = true
    }
    fn escaped(&mut self) {
        match self.peek() {
            // The line goes on in the next one.
            Some(c @ ('\n' | '\r')) => {
                self.ahead.doubts.bash |= c == '\r';
                self.skip_line()
            }
            Some(c @ (' ' | '\'' | '"')) => {
                self.push('\\');
                if c == ' ' && self.word.as_deref().is_some_and(folder) {
                    self.ahead.doubts.bash = true;
                    return;
                }
                self.word.as_mut().map(String::pop);
                self.at += 1;
                self.push(c)
            }
            Some(c @ ('{' | '}' | ',')) => {
                self.ahead.doubts.bash = true;
                self.push('\\');
                self.at += 1;
                self.push(c)
            }
            // Windows writes its folders with it.
            _ => {
                self.ahead.doubts.bash = true;
                self.push('\\')
            }
        }
    }
    fn skip_line(&mut self) {
        self.at += usize::from(self.peek() == Some('\r'));
        self.at += usize::from(self.peek() == Some('\n'))
    }
    /// `2>x`, `>>x` and `<<<x`. In `<(x)` a command stands there.
    fn redirected(&mut self, sign: char) {
        let digits = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
        let number = self.word.as_deref().is_some_and(digits);
        self.target = false;
        self.end();
        self.push(sign);
        while self.peek() == Some(sign) {
            self.at += 1;
            self.push(sign)
        }
        self.end();
        if self.peek() == Some('(') {
            return;
        }
        self.target = true;
        let now = &mut self.all[self.now];
        let last = now.words.len() - 1;
        // In `>1>x` the number is the target of the first one.
        if number && now.aside.last() != Some(&(last - 1)) {
            now.aside.push(last - 1)
        }
        now.aside.push(last)
    }
    /// `<<END` and `<<<text`.
    fn input(&mut self) {
        if self.text.get(self.at + 1) == Some(&'<') || self.missed == DOCS {
            return self.redirected('<');
        }
        let doc = self.ahead.name(self.at + 1);
        if self.loose() && !doc.plain {
            self.ahead.doubts.bash = true;
            return self.redirected('<');
        }
        self.end();
        self.at = doc.end;
        if !doc.name.is_empty() {
            self.docs.push((self.now, doc))
        }
    }
    fn line_ends(&mut self) {
        self.part(false);
        let docs = std::mem::take(&mut self.docs);
        if docs.is_empty() {
            self.line = self.now;
            return;
        }
        let line = &self.all[self.line..];
        let shell = line.iter().any(input::runs);
        let text = !shell && line.iter().any(input::keeps);
        let known = self.all.len();
        for (reader, doc) in docs {
            let (end, next) = match self.ahead.doc(self.at, &doc) {
                Some(found) => found,
                None if self.loose() => {
                    self.missed += 1;
                    self.ahead.doubts.bash = true;
                    continue;
                }
                None => (self.text.len(), self.text.len()),
            };
            let inside = &self.text[self.at..end];
            self.all[reader].reads = Some(inside.iter().collect());
            // Without a quote in the name it takes a `\\` away first.
            let hides = !doc.quoted && !text && inside.contains(&'\\');
            self.ahead.doubts.bash |= hides;
            if hides && !self.loose() {
                self.script(&without_ticks(inside), self.sure && shell)
            } else if !text {
                self.script(inside, self.sure && shell)
            }
            // The shell itself runs these before it gives the text away.
            if !doc.quoted {
                let runs = self.runs(self.at, end);
                self.script(&runs, self.sure)
            }
            self.at = next
        }
        if self.all.len() > known {
            let now = std::mem::take(&mut self.all[self.now]);
            self.begin(now)
        }
        self.line = self.now
    }
    fn script(&mut self, text: &[char], sure: bool) {
        if text.is_empty() {
            return;
        }
        let Some(deep) = self.deep.checked_sub(1) else {
            return self.room.lost(sure);
        };
        let inside = self.inside(text, deep, sure);
        self.adopt(inside, None, self.sure && !sure)
    }
    /// What stands in `$(x)` and between backticks in a text, each in a line of its own.
    fn runs(&mut self, mut at: usize, end: usize) -> Vec<char> {
        let mut all = Vec::new();
        while at < end {
            let next = self.text.get(at + 1);
            match self.text[at] {
                '\\' => at += 1,
                '$' if next == Some(&'(') => {
                    if let Some(to) = self.ahead.inner(at + 2).filter(|to| *to < end) {
                        all.extend(&self.text[at + 2..to]);
                        all.push('\n');
                        at = to
                    }
                }
                '`' => {
                    if let Some(to) = self.ahead.tick(at + 1).filter(|to| *to < end) {
                        all.extend(without_ticks(&self.text[at + 1..to]));
                        all.push('\n');
                        at = to
                    }
                }
                _ => {}
            }
            at += 1
        }
        all
    }
}
/// What a shell reads between two backticks.
fn without_ticks(text: &[char]) -> Vec<char> {
    let mut plain = Vec::with_capacity(text.len());
    let mut all = text.iter().peekable();
    while let Some(&c) = all.next() {
        let hidden = all.next_if(|next| c == '\\' && matches!(**next, '`' | '\\' | '$'));
        plain.push(*hidden.unwrap_or(&c))
    }
    plain
}

#[cfg(test)]
mod tests;
