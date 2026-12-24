//! Small, scrollback-friendly terminal renderer. Only our own SGR codes reach write().
use crate::terminal;
use std::{
    env,
    io::{self, IsTerminal, Write},
    sync::OnceLock,
};

pub const MINT: &str = "1;38;5;79";
pub const SKY: &str = "1;38;5;111";
pub const LILAC: &str = "1;38;5;141";
pub const GOLD: &str = "1;38;5;215";
pub const ROSE: &str = "1;38;5;204";
pub const DIM: &str = "38;5;245";
pub const BODY: &str = "0";
pub const BOLD: &str = "1";
pub const ITALIC: &str = "3";
pub const BOTH: &str = "1;3";
/// Also stands behind another style, as in "1;9".
pub const STRUCK: &str = "9";
pub const EDGE: &str = "38;5;240";
pub const ACTIVE: &str = "1;38;5;123;48;5;24";
pub const SEN: &str = "1;38;5;16;48;5;79";
pub const BOT: &str = "1;38;5;16;48;5;147";
pub const USER: &str = "38;5;195;48;5;236";
pub const CODE: &str = "38;5;153";
pub const TYPED: &str = "38;5;195";
pub const GREEN: &str = "38;5;114";
pub const PURPLE: &str = "38;5;177";

pub fn enabled() -> bool {
    io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && env::var("TERM").as_deref() != Ok("dumb")
}
fn theme(code: &str) -> &str {
    static LIGHT: OnceLock<bool> = OnceLock::new();
    let light = LIGHT.get_or_init(|| {
        match env::var("HUDDLEMUX_THEME")
            .or_else(|_| env::var("ORTAK_THEME"))
            .as_deref()
        {
            Ok("light") => true,
            Ok("dark") => false,
            _ => env::var("COLORFGBG")
                .is_ok_and(|colors| matches!(colors.rsplit(';').next(), Some("7" | "15"))),
        }
    });
    if !light {
        return code;
    }
    match code {
        MINT => "1;38;5;29",
        SKY => "1;38;5;25",
        LILAC => "1;38;5;97",
        GOLD => "1;38;5;130",
        ROSE => "1;38;5;161",
        DIM => "38;5;241",
        EDGE => "38;5;249",
        CODE => "38;5;25",
        TYPED => "38;5;23",
        GREEN => "38;5;28",
        PURPLE => "38;5;91",
        USER => "38;5;23;48;5;195",
        SEN => "1;38;5;231;48;5;29",
        BOT => "1;38;5;231;48;5;97",
        _ => code,
    }
}
pub fn style(code: &str, s: impl AsRef<str>) -> String {
    static COLOR: OnceLock<bool> = OnceLock::new();
    let s = s.as_ref();
    if code == BODY || !COLOR.get_or_init(|| enabled() && env::var_os("NO_COLOR").is_none()) {
        return s.to_owned();
    }
    let (code, struck) = match code.strip_suffix(";9") {
        Some(code) => (code, ";9"),
        None => (code, ""),
    };
    format!("\x1b[{}{struck}m{s}\x1b[0m", theme(code))
}
pub use crate::model::safe;
pub fn cells(c: char) -> usize {
    match c as u32 {
        0..=31
        | 127..=159
        | 0x300..=0x36f
        | 0x1ab0..=0x1aff
        | 0x1dc0..=0x1dff
        | 0x20d0..=0x20ff
        | 0x200b..=0x200f
        | 0xfe00..=0xfe0f
        | 0x1f3fb..=0x1f3ff => 0,
        0x1100..=0x115f
        | 0x2329..=0x232a
        | 0x231a..=0x231b
        | 0x23e9..=0x23ec
        | 0x23f0
        | 0x23f3
        | 0x25fd..=0x25fe
        | 0x2614..=0x2615
        | 0x2648..=0x2653
        | 0x267f
        | 0x2693
        | 0x26a1
        | 0x26aa..=0x26ab
        | 0x26bd..=0x26be
        | 0x26c4..=0x26c5
        | 0x26ce
        | 0x26d4
        | 0x26ea
        | 0x26f2..=0x26f3
        | 0x26f5
        | 0x26fa
        | 0x26fd
        | 0x2705
        | 0x270a..=0x270b
        | 0x2728
        | 0x274c
        | 0x274e
        | 0x2753..=0x2755
        | 0x2757
        | 0x2795..=0x2797
        | 0x27b0
        | 0x27bf
        | 0x2b1b..=0x2b1c
        | 0x2b50
        | 0x2b55
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe10..=0xfe19
        | 0xfe30..=0xfe6f
        | 0xff01..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1faff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}
// Keep accents, emoji modifiers and common joined emoji together when
// wrapping. Only locally generated SGR sequences reach this iterator.
pub fn units(mut s: &str) -> impl Iterator<Item = (&str, usize)> {
    std::iter::from_fn(move || {
        let first = s.chars().next()?;
        let mut n = first.len_utf8();
        let mut cols = cells(first);
        if first == '\x1b' {
            n = s.find('m').map_or(s.len(), |i| i + 1);
        } else if s.as_bytes().get(n).is_some_and(|b| !b.is_ascii()) {
            let mut join = false;
            let mut flag = matches!(first, '\u{1f1e6}'..='\u{1f1ff}');
            for c in s[n..].chars() {
                if c == '\u{200d}' {
                    join = true
                } else if c == '\u{fe0f}' || c == '\u{20e3}' {
                    cols = 2
                } else if flag && matches!(c, '\u{1f1e6}'..='\u{1f1ff}') {
                    cols = 2;
                    flag = false
                } else if join && cells(c) > 0 {
                    cols = cols.max(cells(c));
                    join = false
                } else if c == '\x1b' || cells(c) > 0 {
                    break;
                }
                n += c.len_utf8();
            }
        }
        let (unit, rest) = s.split_at(n);
        s = rest;
        Some((unit, cols))
    })
}
fn scan(s: &str, n: usize) -> (usize, usize) {
    if s.as_bytes().iter().all(|&b| (32..127).contains(&b)) {
        return (s.len().min(n), s.len().min(n));
    }
    let (mut bytes, mut cols) = (0, 0);
    for (unit, w) in units(s) {
        if cols + w > n {
            break;
        }
        bytes += unit.len();
        cols += w;
    }
    (bytes, cols)
}
pub fn width(s: &str) -> usize {
    scan(s, usize::MAX).1
}
pub fn clip(s: &str, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    if width(s) <= n {
        return s.to_owned();
    }
    let i = scan(s, n - 1).0;
    format!(
        "{}{}…",
        &s[..i],
        if s.contains('\x1b') { "\x1b[0m" } else { "" }
    )
}
pub fn pad(s: &str, n: usize) -> String {
    let mut s = clip(s, n);
    s.push_str(&" ".repeat(n.saturating_sub(width(&s))));
    s
}
pub fn rule(n: usize) -> String {
    style(EDGE, "─".repeat(n))
}
pub fn cols() -> usize {
    terminal::size().0.saturating_sub(1).max(1)
}
pub fn print(lines: &[String]) {
    crate::transcript::keep_rows(lines);
    write(lines)
}
pub fn write(lines: &[String]) {
    let mut out = io::stdout().lock();
    let w = cols();
    for l in lines {
        let _ = writeln!(out, "{}", clip(l, w));
    }
    let _ = out.flush();
}

/// A replaceable inline region. Permanent messages stay in the terminal scrollback.
#[derive(Default)]
pub struct Block {
    lines: Vec<String>,
    row: usize,
    col: usize,
    size: (usize, usize),
}
impl Block {
    pub fn draw(
        &mut self,
        mut lines: Vec<String>,
        row: usize,
        col: usize,
        show: bool,
    ) -> io::Result<()> {
        let size = terminal::size();
        let w = size.0.saturating_sub(1).max(1);
        let h = size.1.saturating_sub(1).max(1);
        lines.truncate(h);
        for l in &mut lines {
            if width(l) > w {
                *l = clip(l, w)
            }
        }
        let row = row.min(lines.len().saturating_sub(1));
        if size == self.size && self.lines == lines && self.row == row && self.col == col && show {
            return Ok(());
        }
        // In another window the old lines were broken again before these took their place.
        let old = self.lines.iter().filter(|_| self.size != size);
        let old = old.map(|l| width(l).max(1).div_ceil(size.0)).sum::<usize>();
        crate::transcript::below(old.max(lines.len()), size);
        let mut frame = String::from("\x1b[?25l\r");
        // The terminal reflows old full-width rules and text on a resize.
        // Count their new physical rows before finding the top of the block.
        let mut at = if size.0 < self.size.0 && !self.lines.is_empty() {
            (self
                .lines
                .iter()
                .take(self.row)
                .map(|l| width(l).max(1).div_ceil(size.0))
                .sum::<usize>()
                + self.col / size.0)
                .min(h)
        } else {
            self.row
        };
        let resized = self.size != size && !self.lines.is_empty();
        let move_to = |out: &mut String, at: &mut usize, n: usize| {
            use std::fmt::Write;
            if *at > n {
                let _ = write!(out, "\x1b[{}A", *at - n);
            }
            if *at < n {
                let _ = write!(out, "\x1b[{}B", n - *at);
            }
            *at = n;
        };
        if self.size == size && self.lines.len() == lines.len() && !lines.is_empty() {
            for (i, (old, line)) in self.lines.iter().zip(&lines).enumerate() {
                if old == line {
                    continue;
                }
                move_to(&mut frame, &mut at, i);
                frame.push_str("\x1b[2K");
                frame.push_str(line);
                frame.push('\r');
            }
        } else {
            move_to(&mut frame, &mut at, 0);
            for (i, line) in lines.iter().enumerate() {
                if i != 0 {
                    frame.push_str("\r\n")
                }
                frame.push_str("\x1b[2K");
                frame.push_str(line);
                at = i;
            }
            if resized || lines.len() < self.lines.len() {
                frame.push_str("\x1b[J")
            }
            frame.push('\r')
        }
        move_to(&mut frame, &mut at, row);
        if col > 0 {
            frame.push_str(&format!("\x1b[{}C", col.min(w)))
        }
        if show {
            frame.push_str("\x1b[?25h")
        }
        self.lines = lines;
        self.row = row;
        self.col = col.min(w);
        self.size = size;
        let mut out = io::stdout().lock();
        out.write_all(frame.as_bytes()).and_then(|_| out.flush())
    }
    /// How many lines the cursor stands below the first one.
    pub fn top(&self) -> usize {
        self.row
    }
    /// The last of its lines, or that of the cursor when it has none.
    pub fn end(&self) -> usize {
        self.lines.len().saturating_sub(1).max(self.row)
    }
    /// Its lines are gone from the screen by another way.
    pub fn forget(&mut self) {
        self.lines.clear();
        (self.row, self.col, self.size) = (0, 0, (0, 0));
    }
    pub fn clear(&mut self) {
        if !self.lines.is_empty() {
            let _ = self.draw(vec![], 0, 0, true);
        }
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        self.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn common_clusters_do_not_break_columns() {
        for symbol in ["✅", "界", "⚠️", "👩🏽‍💻", "🇹🇷", "1️⃣"] {
            assert_eq!(width(symbol), 2, "{symbol}");
            assert_eq!(units(symbol).count(), 1);
            assert_eq!(clip(&format!("a{symbol}bc"), 3), "a…");
            assert_eq!(width(&pad(symbol, 8)), 8);
        }
    }
    #[test]
    fn width_ignores_color_and_combining_marks() {
        assert_eq!(width("\x1b[1;38;5;18mÇığ界e\u{301}\x1b[0m"), 6);
        assert_eq!(clip("yazı界abc", 6), "yazı…");
        assert_eq!(safe("x\u{1b}[2J\u{202e}y"), "x[2Jy");
    }
}
