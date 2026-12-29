//! A question of the assistant in the terminal: its choices, and below them always a row for an
//! answer in own words. The answer goes straight to the assistant.
use crate::{
    approval::PasteMode,
    editor,
    paint::*,
    terminal::{self, Guard},
};
use huddlemux_core::stream::{Answer, Ask, Question};
use std::{
    io::{self, Read},
    time::{Duration, Instant},
};

/// Enter counts only after the card has been there for a moment: it was meant for something
/// else.
const GUARD: Duration = Duration::from_millis(700);
const OWN: &str = "Kendi yanıtın";
/// Lines of the own answer that are in view.
const FIELD: usize = 4;

/// What the user has said.
#[derive(Debug, Default, PartialEq)]
pub struct Said {
    pub answer: Answer,
    /// The form takes nothing but its own choices, so these words go out as a message.
    pub beside: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
enum Key {
    Up,
    Down,
    Left,
    Right,
    /// The next question, or the one before it.
    Turn(bool),
    Enter,
    Erase,
    Clear,
    Escape,
    Leave,
    Text(String),
}
#[derive(Clone, Default)]
struct Row {
    /// Where the arrows stand. The row after the last choice is the own answer.
    at: Option<usize>,
    picked: Vec<usize>,
    own: Vec<char>,
    pos: usize,
}
struct Card<'a> {
    ask: &'a Ask,
    page: usize,
    rows: Vec<Row>,
}

impl Row {
    fn words(&self, q: &Question) -> Vec<String> {
        let last = q.options.len();
        let one = self.at.filter(|at| !q.many && *at < last);
        let picked = if q.many { &self.picked[..] } else { &[] };
        let labels = picked.iter().copied().chain(one);
        let mut words: Vec<_> = labels.map(|i| q.options[i].label.clone()).collect();
        let own = self.own.iter().collect::<String>().trim().to_owned();
        let mine = q.many || self.at == Some(last);
        if mine && !own.is_empty() && !words.contains(&own) {
            words.push(own)
        }
        words
    }
    fn step(&mut self, last: usize, down: bool) {
        self.at = Some(match (self.at, down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
        })
    }
    fn toggle(&mut self, i: usize) {
        match self.picked.iter().position(|&p| p == i) {
            Some(at) => drop(self.picked.remove(at)),
            None => {
                self.picked.push(i);
                self.picked.sort_unstable()
            }
        }
    }
    fn write(&mut self, text: &str) {
        let hidden = |c: char| {
            c != '\n' && c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        };
        let mut size: usize = self.own.iter().map(|c| c.len_utf8()).sum();
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        for c in text.chars().filter(|&c| !hidden(c)) {
            size += c.len_utf8();
            if size > Ask::WORDS {
                break;
            }
            self.own.insert(self.pos, c);
            self.pos += 1
        }
    }
}
impl<'a> Card<'a> {
    fn new(ask: &'a Ask) -> Self {
        // Without choices the field is all that there is.
        let row = |q: &Question| Row {
            at: q.options.is_empty().then_some(0),
            ..Row::default()
        };
        Self {
            ask,
            page: 0,
            rows: ask.questions.iter().map(row).collect(),
        }
    }
    fn answers(&self) -> Vec<Vec<String>> {
        let rows = self.ask.questions.iter().zip(&self.rows);
        rows.map(|(q, row)| row.words(q)).collect()
    }
    fn begun(&self) -> bool {
        let begun = |row: &Row| !row.own.is_empty() || !row.picked.is_empty();
        self.rows.iter().any(begun)
    }
    fn turn(&mut self, on: bool) {
        let last = self.rows.len().saturating_sub(1);
        self.page = match on {
            true => (self.page + 1).min(last),
            false => self.page.saturating_sub(1),
        }
    }
    /// The last thing that is left to do is to send it.
    fn enter(&mut self) -> Option<Said> {
        let q = &self.ask.questions[self.page];
        let row = &mut self.rows[self.page];
        // Of several the one under the arrows is meant when none is ticked.
        if q.many && row.words(q).is_empty() {
            let at = row.at.filter(|at| *at < q.options.len());
            row.picked.extend(at)
        }
        let answers = self.answers();
        let open = answers.iter().any(Vec::is_empty);
        if open && self.page + 1 < answers.len() {
            self.turn(true);
            return None;
        }
        if answers.iter().all(Vec::is_empty) {
            return None;
        }
        let offered = |q: &Question, s: &String| q.options.iter().any(|o| o.label == *s);
        let mut all = self.ask.questions.iter().zip(&answers);
        let beside = all.any(|(q, row)| !q.free && row.iter().any(|s| !offered(q, s)));
        Some(match beside {
            true => Said {
                answer: Answer::Deny,
                beside: Some(self.ask.told(&answers, true)),
            },
            false => Said {
                answer: self.ask.settle(Answer::Choices(answers)),
                beside: None,
            },
        })
    }
    fn text(&mut self, text: &str) {
        let q = &self.ask.questions[self.page];
        let last = q.options.len();
        let row = &mut self.rows[self.page];
        if row.at != Some(last) {
            let digit = text.parse::<usize>().ok().filter(|_| text.len() == 1);
            match digit {
                Some(n) if (1..=last).contains(&n) => {
                    row.at = Some(n - 1);
                    if q.many {
                        row.toggle(n - 1)
                    }
                    return;
                }
                Some(n) if n == last + 1 => return row.at = Some(last),
                _ if text == " " => {
                    if let Some(at) = row.at.filter(|_| q.many) {
                        row.toggle(at)
                    }
                    return;
                }
                _ => row.at = Some(last),
            }
        }
        row.write(text)
    }
    /// None: it goes on.
    fn press(&mut self, key: Key, ready: bool) -> Option<Said> {
        let begun = self.begun();
        let last = self.ask.questions[self.page].options.len();
        let row = &mut self.rows[self.page];
        let writes = row.at == Some(last) && !row.own.is_empty();
        match key {
            Key::Enter if ready => return self.enter(),
            Key::Escape if begun => {}
            Key::Escape | Key::Leave => return Some(Said::default()),
            Key::Up => row.step(last, false),
            Key::Down => row.step(last, true),
            Key::Left if writes => row.pos = row.pos.saturating_sub(1),
            Key::Right if writes => row.pos = (row.pos + 1).min(row.own.len()),
            Key::Left => self.turn(false),
            Key::Right => self.turn(true),
            Key::Turn(on) => self.turn(on),
            Key::Erase if writes && row.pos > 0 => {
                row.pos -= 1;
                row.own.remove(row.pos);
            }
            Key::Clear if writes => {
                row.own.clear();
                row.pos = 0
            }
            Key::Text(text) => self.text(&text),
            Key::Enter | Key::Erase | Key::Clear => {}
        }
        None
    }
}

/// A text in lines of this width.
fn wrap(text: &str, w: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for part in text.split('\n') {
        let (mut line, mut used) = (String::new(), 0);
        for word in part.split_inclusive(' ') {
            let n = width(word.trim_end());
            if used > 0 && used + n > w {
                lines.push(std::mem::take(&mut line));
                used = 0
            }
            for (unit, n) in units(word) {
                if used + n > w {
                    lines.push(std::mem::take(&mut line));
                    used = 0
                }
                line.push_str(unit);
                used += n
            }
        }
        lines.push(line)
    }
    lines
}
/// The own answer as it is written, and where the cursor stands in it.
fn field(row: &Row, secret: bool, w: usize) -> (Vec<String>, usize, usize) {
    let (mut lines, mut x, mut cursor) = (vec![String::new()], 0, (0, 0));
    for (i, &c) in row.own.iter().enumerate() {
        let c = if secret && c != '\n' { '•' } else { c };
        if c != '\n' && x + cells(c) > w {
            lines.push(String::new());
            x = 0
        }
        if i == row.pos {
            cursor = (lines.len() - 1, x)
        }
        match c {
            '\n' => {
                lines.push(String::new());
                x = 0
            }
            c => {
                lines.last_mut().expect("it begins with one").push(c);
                x += cells(c)
            }
        }
    }
    if row.pos == row.own.len() {
        cursor = (lines.len() - 1, x)
    }
    let from = cursor.0.saturating_sub(FIELD - 1);
    let lines = lines.into_iter().skip(from).take(FIELD).collect();
    (lines, cursor.0 - from, cursor.1)
}
/// The card in a window of this size, and the cursor when it stands in the own answer.
struct View {
    lines: Vec<String>,
    cursor: Option<(usize, usize)>,
}
impl Card<'_> {
    fn view(&self, (cols, height): (usize, usize)) -> View {
        let q = &self.ask.questions[self.page];
        let row = &self.rows[self.page];
        let (w, last) = (cols - 1, q.options.len());
        let mut body: Vec<_> = wrap(&q.text, w - 4)
            .into_iter()
            .filter(|_| !q.text.is_empty())
            .map(|line| format!("  {}", style(BODY, line)))
            .collect();
        // The rows on which the arrows stand, so that they are always in view.
        let mut seen = (0, 0);
        for (i, choice) in q.options.iter().enumerate() {
            let from = body.len();
            let sign = match (q.many, row.picked.contains(&i)) {
                (false, _) => "",
                (true, true) => "[x] ",
                (true, false) => "[ ] ",
            };
            let label = format!("{sign}{}", choice.label);
            body.extend(head(&label, i, row.at == Some(i), w));
            if !choice.detail.is_empty() {
                let lines = wrap(&choice.detail, w - 6);
                body.extend(lines.iter().map(|l| format!("     {}", style(DIM, l))))
            }
            if row.at == Some(i) {
                seen = (from, body.len())
            }
        }
        let mine = row.at == Some(last);
        let from = body.len();
        body.extend(head(OWN, last, mine, w));
        let (own, y, x) = field(row, q.secret, w - 7);
        let mut cursor = None;
        if mine || !row.own.is_empty() {
            cursor = mine.then_some((body.len() + y, x + 5));
            body.extend(own.iter().map(|l| format!("     {}", style(CODE, l))))
        }
        if !q.free && mine {
            let words = "Yalnızca yukarıdakiler seçilebiliyor. Bu, mesaj olarak gider.";
            let words = wrap(words, w - 6);
            body.extend(words.iter().map(|l| format!("     {}", style(DIM, l))))
        }
        if mine {
            seen = (from, body.len())
        }
        let page = height.saturating_sub(5).max(1);
        let top = seen.1.saturating_sub(page).min(seen.0);
        let mut lines = vec![clip(&self.title(), w), rule(w)];
        lines.extend(body.into_iter().skip(top).take(page));
        lines.push(rule(w));
        lines.push(clip(&style(DIM, self.help()), w));
        let cursor = cursor.map(|(y, x)| (y.saturating_sub(top) + 2, x));
        View { lines, cursor }
    }
    fn title(&self) -> String {
        let count = self.ask.questions.len();
        let at = match count {
            1 => String::new(),
            _ => format!(" {}/{count}", self.page + 1),
        };
        let title = &self.ask.questions[self.page].title;
        let what = style(GOLD, format!("Sana soruyor{at}"));
        format!(" {what}  {}", style(BOLD, title))
    }
    fn help(&self) -> String {
        let q = &self.ask.questions[self.page];
        let tick = if q.many { "  Boşluk işaretle" } else { "" };
        let turn = if self.rows.len() > 1 {
            "  Tab sonraki soru"
        } else {
            ""
        };
        let leave = if self.begun() { "Ctrl+C" } else { "Esc" };
        format!(" ↑↓ seç{tick}{turn}  Enter yanıtla  {leave} yanıtlamadan geç")
    }
}
/// The first lines of a choice.
fn head(label: &str, i: usize, on: bool, w: usize) -> Vec<String> {
    let lines = wrap(label, w - 6).into_iter().enumerate();
    let line = |(n, line): (usize, String)| {
        let sign = if on && n == 0 { "❯" } else { " " };
        let number = match n {
            0 => format!("{}", i + 1),
            _ => " ".into(),
        };
        let text = style(if on { BOLD } else { BODY }, line);
        format!(
            "{} {} {text}",
            style(MINT, sign),
            style(DIM, format!("{number:>2}"))
        )
    };
    lines.map(line).collect()
}

/// Whether a question can be asked here at all.
pub fn possible() -> bool {
    use std::io::IsTerminal;
    enabled() && io::stdin().is_terminal() && io::stderr().is_terminal()
}
/// Asks, and leaves the question and the answer in the terminal. `alive` turns false once
/// nobody waits any more.
pub fn ask(ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Said {
    if !possible() || !ask.fits() || ask.questions.is_empty() {
        return Said::default();
    }
    let said = prompt(ask, alive).unwrap_or_default();
    print(&record(ask, &said));
    said
}
/// Lines with a sign before the first one.
fn marked(sign: String, lines: &[String]) -> impl Iterator<Item = String> {
    let before = std::iter::once(sign).chain(std::iter::repeat(" ".into()));
    before
        .zip(lines)
        .map(|(sign, line)| format!("  {sign}  {line}"))
}
fn record(ask: &Ask, said: &Said) -> Vec<String> {
    let w = cols().saturating_sub(5).max(10);
    let mut lines = Vec::new();
    for (i, q) in ask.questions.iter().enumerate() {
        let asked = if q.text.is_empty() { &q.title } else { &q.text };
        lines.extend(marked(style(GOLD, "?"), &wrap(asked, w)));
        if let Answer::Choices(rows) = &said.answer {
            let words = match q.secret {
                true => "Gizli yanıt verildi".into(),
                false => rows[i].join(", "),
            };
            let words = if words.is_empty() {
                "—".into()
            } else {
                words
            };
            lines.extend(marked(style(MINT, "✓"), &wrap(&words, w)))
        }
    }
    if said.answer == Answer::Deny && said.beside.is_none() {
        lines.push(style(GOLD, "  ×  Yanıtlanmadı"))
    }
    lines
}
fn prompt(ask: &Ask, alive: &mut dyn FnMut() -> bool) -> io::Result<Said> {
    let _raw = Guard::open()?;
    #[cfg(windows)]
    terminal::discard_pending()?;
    let _paste_mode = PasteMode::begin()?;
    let mut block = Block::default();
    let mut input = terminal::input(false);
    let mut card = Card::new(ask);
    let mut paste = None;
    let since = Instant::now();
    loop {
        let size = terminal::size();
        if size.0 < 25 || size.1 < 8 || !alive() {
            return Ok(Said::default());
        }
        let view = card.view(size);
        let (y, x) = view.cursor.unwrap_or_default();
        block.draw(view.lines, y, x, view.cursor.is_some())?;
        let Some(key) = key(&mut input, &mut paste)? else {
            continue;
        };
        if let Some(said) = card.press(key, since.elapsed() >= GUARD) {
            return Ok(said);
        }
    }
}
/// The next key. None: nothing came, or nothing that means anything here.
fn key(input: &mut impl Read, paste: &mut Option<Vec<u8>>) -> io::Result<Option<Key>> {
    let mut byte = [0];
    if input.read(&mut byte)? == 0 {
        return Ok(None);
    }
    let byte = byte[0];
    if byte == 27 {
        return Ok(sequence(&editor::escape(input)?, paste));
    }
    if let Some(paste) = paste {
        if paste.len() < Ask::WORDS {
            paste.push(byte)
        }
        return Ok(None);
    }
    Ok(match byte {
        3 | 4 => Some(Key::Leave),
        9 => Some(Key::Turn(true)),
        // Ctrl+J, for terminals that keep Shift+Enter to themselves.
        10 => Some(Key::Text("\n".into())),
        13 => Some(Key::Enter),
        8 | 127 => Some(Key::Erase),
        21 => Some(Key::Clear),
        0..=31 => None,
        _ => editor::unicode(input, byte)?.map(|c| Key::Text(c.into())),
    })
}
fn sequence(sequence: &str, paste: &mut Option<Vec<u8>>) -> Option<Key> {
    if sequence == "[201~" {
        let words = paste.take()?;
        return Some(Key::Text(String::from_utf8_lossy(&words).into_owned()));
    }
    if paste.is_some() {
        return None;
    }
    match sequence {
        "" => Some(Key::Escape),
        "[200~" => {
            *paste = Some(Vec::new());
            None
        }
        "[A" | "OA" => Some(Key::Up),
        "[B" | "OB" => Some(Key::Down),
        "[C" | "OC" => Some(Key::Right),
        "[D" | "OD" => Some(Key::Left),
        "[Z" => Some(Key::Turn(false)),
        "[13;2u" | "[27;2;13~" | "\r" | "\n" => Some(Key::Text("\n".into())),
        _ => None,
    }
}

#[cfg(test)]
#[path = "question/tests.rs"]
mod tests;
