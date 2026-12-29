//! Text of one tool step for the window: bounded, and without characters
//! that could control the display or reorder what is around them.
use crate::{
    json::{Value, quote},
    model::clean,
};
use std::time::Duration;

/// Bytes kept of what was asked and of what came back, marks included.
const INPUT: usize = 4 * 1024;
const OUTPUT: usize = 8 * 1024;
/// Output can arrive in many small pieces. The window gets a copy this often.
pub(crate) const PACE: Duration = Duration::from_millis(120);
/// Stands behind a text whose end is missing.
pub(crate) const REST_CUT: &str = "\n… Devamı kısaltıldı.";
pub(crate) const START_CUT: &str = "… Önceki çıktı kısaltıldı.\n";
/// Read of a longer value, so that `input` still sees that something is missing.
const VALUE: usize = INPUT + 4;
/// Of one huge piece only this much is read; more cannot reach the kept end.
const PIECE: usize = 8 * OUTPUT;

fn hidden(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t'))
        || matches!(c, '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}
/// At most the first `max` bytes, never half a character.
pub(crate) fn head(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1
    }
    &text[..end]
}
/// Where the last `max` bytes of the text begin.
fn tail(text: &str, max: usize) -> usize {
    let mut start = text.len().saturating_sub(max);
    while !text.is_char_boundary(start) {
        start += 1
    }
    start
}

/// What was asked. The start matters most, so the end is cut. Only single
/// characters are dropped: a command must not look shorter than it is.
pub(crate) fn input(text: &str) -> String {
    let text = text.trim();
    let long = text.len() > INPUT;
    let room = if long { INPUT - REST_CUT.len() } else { INPUT };
    let mut out: String = head(text, room).chars().filter(|c| !hidden(*c)).collect();
    if long {
        out.push_str(REST_CUT)
    }
    out
}

/// What came back, when all of it is there.
pub(crate) fn output(text: &str) -> String {
    let mut tail = Tail::default();
    tail.push(text);
    tail.text()
}

/// The end of a text in `max` bytes, with a mark where the front is missing.
pub(crate) fn end(all: &str, max: usize) -> String {
    let room = max - START_CUT.len();
    let mut start = tail(all, room);
    // Begin with a whole line when one starts near the cut.
    if start > 0
        && let Some(n) = all[start..].find('\n').filter(|n| *n < room / 8)
    {
        start += n + 1
    }
    format!("{START_CUT}{}", &all[start..])
}

/// A tool call by name, with its arguments on the next line.
pub(crate) fn call(owner: &str, tool: &str, args: &Value<'_>) -> String {
    let name = |s: &str| clean(head(s, 200));
    let mut text = if owner.is_empty() {
        name(tool)
    } else {
        format!("{} · {}", name(owner), name(tool))
    };
    let given = match args {
        Value::Null => false,
        Value::Object(o) => !o.is_empty(),
        Value::Array(a) => !a.is_empty(),
        _ => true,
    };
    if given {
        text.push('\n');
        write(args, &mut text)
    }
    input(&text)
}

/// Questions a provider asks the user, with the choices it offers.
pub(crate) fn questions(items: &[Value<'_>]) -> String {
    let mut text = String::new();
    for q in items.iter().take(8) {
        text.push_str(&format!("\n\n{}", head(q["question"].text(), VALUE)));
        for o in q["options"].items().iter().take(16) {
            let about = clean(head(o["description"].text(), 400));
            let mark = if about.is_empty() { "" } else { " · " };
            let label = clean(head(o["label"].text(), 200));
            text.push_str(&format!("\n• {label}{mark}{about}"))
        }
    }
    input(&text)
}

/// A value as compact JSON.
pub(crate) fn json(v: &Value<'_>) -> String {
    let mut text = String::new();
    write(v, &mut text);
    input(&text)
}
/// Writes only about as far as `input` keeps it.
fn write(v: &Value<'_>, out: &mut String) {
    match v {
        Value::String(s) => out.push_str(&quote(head(s, VALUE))),
        Value::Number(n) => out.push_str(head(n, VALUE)),
        Value::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if out.len() > INPUT {
                    break;
                }
                if i > 0 {
                    out.push(',')
                }
                write(v, out)
            }
            out.push(']')
        }
        Value::Object(fields) => {
            out.push('{');
            for (i, (k, v)) in fields.iter().enumerate() {
                if out.len() > INPUT {
                    break;
                }
                if i > 0 {
                    out.push(',')
                }
                out.push_str(&quote(head(k, VALUE)));
                out.push(':');
                write(v, out)
            }
            out.push('}')
        }
        Value::Null | Value::Bool(_) => out.push_str(&v.encode()),
    }
}

#[derive(Clone, Copy, Default)]
enum Escape {
    #[default]
    None,
    Start,
    Sequence,
    Text,
}

/// The end of a growing output. Its memory stays the same however much arrives.
#[derive(Default)]
pub(crate) struct Tail {
    text: String,
    /// Where the current line starts, for programs that write it again.
    line: usize,
    rewrite: bool,
    cut: bool,
    escape: Escape,
}
impl Tail {
    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub(crate) fn push(&mut self, piece: &str) {
        let start = tail(piece, PIECE);
        if start > 0 {
            *self = Self {
                cut: true,
                ..Self::default()
            }
        }
        for c in piece[start..].chars() {
            if self.escaped(c) {
                continue;
            }
            match c {
                '\n' => {
                    self.rewrite = false;
                    self.text.push(c);
                    self.line = self.text.len()
                }
                // The next character decides: a new line, or the same one again.
                '\r' => self.rewrite = true,
                c if hidden(c) => {}
                c => {
                    if std::mem::take(&mut self.rewrite) {
                        self.text.truncate(self.line)
                    }
                    self.text.push(c)
                }
            }
            if self.text.len() > 2 * OUTPUT {
                let start = tail(&self.text, OUTPUT);
                self.text.drain(..start);
                self.line = self.line.saturating_sub(start);
                self.cut = true
            }
        }
    }
    /// Follows a terminal sequence, which can be split between pieces. True
    /// while the character belongs to one and must not be shown.
    fn escaped(&mut self, c: char) -> bool {
        self.escape = match (self.escape, c) {
            (_, '\u{1b}') => Escape::Start,
            (Escape::Start, '[') => Escape::Sequence,
            (Escape::Start, ']' | 'P' | 'X' | '^' | '_') => Escape::Text,
            (Escape::Start, ' '..='/') => Escape::Start,
            (Escape::Sequence, ' '..='?') => Escape::Sequence,
            (Escape::Start, '0'..='~')
            | (Escape::Sequence, '@'..='~')
            | (Escape::Text, '\u{7}') => Escape::None,
            (Escape::Text, c) if c != '\n' => Escape::Text,
            // Anything else ends a broken sequence and is ordinary text.
            _ => {
                self.escape = Escape::None;
                return false;
            }
        };
        true
    }
    /// Adds a part that begins on its own line.
    pub(crate) fn part(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.escape = Escape::None;
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.push("\n")
        }
        self.push(text)
    }
    /// The text of content blocks. MCP, Codex, Claude Code and ACP share these shapes.
    pub(crate) fn blocks(&mut self, items: &[Value<'_>]) {
        for item in items {
            match item["type"].text() {
                "text" | "input_text" | "inputText" => self.part(item["text"].text()),
                "image" | "input_image" | "inputImage" => self.part("[Görsel]"),
                "audio" | "input_audio" | "inputAudio" => self.part("[Ses]"),
                "content" => self.blocks(std::slice::from_ref(&item["content"])),
                "resource" => {
                    let r = &item["resource"];
                    let text = r["text"].text();
                    self.part(if text.is_empty() {
                        r["uri"].text()
                    } else {
                        text
                    })
                }
                "tool_reference" => self.part(item["tool_name"].text()),
                // Plain strings, links and search results.
                _ => {
                    self.part(item.text());
                    for key in ["title", "url", "uri"] {
                        self.part(item[key].text())
                    }
                    self.blocks(item["content"].items())
                }
            }
        }
    }
    /// A copy for the window, with a mark where the front is missing.
    pub(crate) fn text(&self) -> String {
        let all = self.text.trim_end();
        if !self.cut && all.len() <= OUTPUT {
            return all.to_owned();
        }
        end(all, OUTPUT)
    }
}

#[cfg(test)]
mod tests;
