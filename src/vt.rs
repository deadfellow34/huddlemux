//! #14 VT100/ANSI Cell-Grid Emulator & #13 Persistent `tmux` Session Bridge.
//! Renders full-screen TUIs (`btop`, `htop`, `vim`, `lazygit`) and progress bars cleanly
//! inside the embedded terminal, with persistent local & SSH `tmux` sessions.
use crate::{model::clean, system};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// How wide the screen of a terminal is, and with it a session of `tmux`: a line that is wider
/// there would be broken here.
pub const COLUMNS: usize = 96;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnsiColor {
    #[default]
    Default,
    Red,
    Green,
    Yellow,
    Blue,
    Cyan,
    Muted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: AnsiColor,
    pub bold: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: AnsiColor::Default,
            bold: false,
        }
    }
}

/// Resizable VT100 character+color screen buffer with scrollback.
pub struct VtGrid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Vec<Cell>>,
    pub scrollback: Vec<Vec<Cell>>,
    pub cur_r: usize,
    pub cur_c: usize,
    pub fg: AnsiColor,
    pub bold: bool,
}

impl VtGrid {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.clamp(40, 200);
        let rows = rows.clamp(12, 80);
        Self {
            cols,
            rows,
            cells: vec![vec![Cell::default(); cols]; rows],
            scrollback: Vec::new(),
            cur_r: 0,
            cur_c: 0,
            fg: AnsiColor::Default,
            bold: false,
        }
    }

    pub fn clear(&mut self) {
        self.cells = vec![vec![Cell::default(); self.cols]; self.rows];
        self.scrollback.clear();
        self.cur_r = 0;
        self.cur_c = 0;
        self.fg = AnsiColor::Default;
        self.bold = false;
    }

    /// Feeds raw PTY/ANSI output into the VT100 grid.
    pub fn feed(&mut self, input: &str) {
        let bytes = input.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == 0x1b && i + 1 < bytes.len() {
                if bytes[i + 1] == b'[' {
                    let start = i + 2;
                    let mut end = start;
                    while end < bytes.len() && !bytes[end].is_ascii_alphabetic() {
                        end += 1;
                    }
                    if end < bytes.len() {
                        let params = std::str::from_utf8(&bytes[start..end]).unwrap_or("");
                        let cmd = bytes[end] as char;
                        self.handle_csi(params, cmd);
                        i = end + 1;
                        continue;
                    }
                } else if bytes[i + 1] == b']' {
                    // OSC sequence (title etc.) terminated by BEL or ST
                    i += 2;
                    while i < bytes.len() && bytes[i] != 0x07 {
                        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                    if i < bytes.len() && bytes[i] == 0x07 {
                        i += 1;
                    }
                    continue;
                }
                // The one after ESC can take several bytes.
                let next = input[i + 1..].chars().next();
                i += 1 + next.map_or(0, char::len_utf8);
                continue;
            }
            let slice = &input[i..];
            let Some(ch) = slice.chars().next() else {
                break;
            };
            i += ch.len_utf8();
            match ch {
                '\r' => self.cur_c = 0,
                // What comes through a pipe or from tmux has no CR before it.
                '\n' => {
                    self.cur_c = 0;
                    self.newline()
                }
                '\x08' => self.cur_c = self.cur_c.saturating_sub(1),
                '\t' => {
                    let next = ((self.cur_c / 8) + 1) * 8;
                    self.cur_c = next.min(self.cols - 1);
                }
                c if !c.is_control() => {
                    if self.cur_c >= self.cols {
                        self.cur_c = 0;
                        self.newline();
                    }
                    self.cells[self.cur_r][self.cur_c] = Cell {
                        ch: c,
                        fg: self.fg,
                        bold: self.bold,
                    };
                    self.cur_c += 1;
                }
                _ => {}
            }
        }
    }

    fn newline(&mut self) {
        if self.cur_r + 1 < self.rows {
            self.cur_r += 1;
        } else {
            let top = self.cells.remove(0);
            self.scrollback.push(top);
            if self.scrollback.len() > 400 {
                self.scrollback.remove(0);
            }
            self.cells.push(vec![Cell::default(); self.cols]);
        }
    }

    fn handle_csi(&mut self, params: &str, cmd: char) {
        let p = params.trim_start_matches('?');
        let nums: Vec<usize> = p
            .split(';')
            .filter_map(|n| n.parse::<usize>().ok())
            .collect();
        let n0 = nums.first().copied().unwrap_or(1).max(1);
        match cmd {
            'm' => {
                if p.is_empty() {
                    self.fg = AnsiColor::Default;
                    self.bold = false;
                } else {
                    for part in p.split(';') {
                        match part {
                            "" | "0" => {
                                self.fg = AnsiColor::Default;
                                self.bold = false;
                            }
                            "1" => self.bold = true,
                            "22" => self.bold = false,
                            "31" | "91" => self.fg = AnsiColor::Red,
                            "32" | "92" => self.fg = AnsiColor::Green,
                            "33" | "93" => self.fg = AnsiColor::Yellow,
                            "34" | "94" => self.fg = AnsiColor::Blue,
                            "36" | "96" => self.fg = AnsiColor::Cyan,
                            "90" => self.fg = AnsiColor::Muted,
                            "39" => self.fg = AnsiColor::Default,
                            _ => {}
                        }
                    }
                }
            }
            'H' | 'f' => {
                let r = nums.first().copied().unwrap_or(1).saturating_sub(1);
                let c = nums.get(1).copied().unwrap_or(1).saturating_sub(1);
                self.cur_r = r.min(self.rows - 1);
                self.cur_c = c.min(self.cols - 1);
            }
            'A' => self.cur_r = self.cur_r.saturating_sub(n0),
            'B' => self.cur_r = (self.cur_r + n0).min(self.rows - 1),
            'C' => self.cur_c = (self.cur_c + n0).min(self.cols - 1),
            'D' => self.cur_c = self.cur_c.saturating_sub(n0),
            'G' => self.cur_c = n0.saturating_sub(1).min(self.cols - 1),
            'J' => {
                if nums.first().copied().unwrap_or(0) == 2 {
                    self.cells = vec![vec![Cell::default(); self.cols]; self.rows];
                    self.cur_r = 0;
                    self.cur_c = 0;
                }
            }
            'K' => {
                let mode = nums.first().copied().unwrap_or(0);
                if mode == 0 {
                    for c in self.cur_c..self.cols {
                        self.cells[self.cur_r][c] = Cell::default();
                    }
                } else if mode == 2 {
                    self.cells[self.cur_r] = vec![Cell::default(); self.cols];
                }
            }
            _ => {}
        }
    }

    /// Renders visible screen (plus recent non-empty scrollback) as clean ANSI text for iced rich_text.
    pub fn render_ansi(&self) -> String {
        let mut out = String::new();
        let all_rows = self.scrollback.iter().chain(self.cells.iter());
        let rows: Vec<&Vec<Cell>> = all_rows.collect();
        // Trim trailing blank rows so empty canvas doesn't look sparse
        let last_non_empty = rows
            .iter()
            .rposition(|r| r.iter().any(|c| c.ch != ' '))
            .map_or(0, |i| i + 1);
        let mut active_fg = AnsiColor::Default;
        let mut active_bold = false;
        for row in rows.into_iter().take(last_non_empty) {
            let end = row.iter().rposition(|c| c.ch != ' ').map_or(0, |i| i + 1);
            for cell in &row[..end] {
                if cell.fg != active_fg || cell.bold != active_bold {
                    active_fg = cell.fg;
                    active_bold = cell.bold;
                    out.push_str("\x1b[0");
                    if active_bold {
                        out.push_str(";1");
                    }
                    match active_fg {
                        AnsiColor::Red => out.push_str(";31"),
                        AnsiColor::Green => out.push_str(";32"),
                        AnsiColor::Yellow => out.push_str(";33"),
                        AnsiColor::Blue => out.push_str(";34"),
                        AnsiColor::Cyan => out.push_str(";36"),
                        AnsiColor::Muted => out.push_str(";90"),
                        AnsiColor::Default => {}
                    }
                    out.push('m');
                }
                out.push(cell.ch);
            }
            out.push('\n');
        }
        if active_fg != AnsiColor::Default || active_bold {
            out.push_str("\x1b[0m");
        }
        out
    }
}

// --- #13 Persistent `tmux` Session Bridge ---

fn safe_session(name: &str) -> Result<String, String> {
    let s = clean(name);
    if s.is_empty()
        || s.len() > 40
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("Geçersiz tmux oturum adı.".into());
    }
    Ok(s)
}

/// A host that was started over SSH has a short PATH, without the folders of Homebrew.
fn tmux() -> Command {
    static FOUND: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let find = || {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let usual = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from);
        let all = std::env::split_paths(&path).chain(usual);
        let all = all
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("tmux"));
        let found = all.into_iter().find(|file| system::valid(file));
        found.unwrap_or_else(|| "tmux".into())
    };
    Command::new(FOUND.get_or_init(find))
}

pub fn tmux_available() -> bool {
    let mut cmd = tmux();
    system::background(&mut cmd)
        .arg("-V")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.status().is_ok_and(|s| s.success())
}

/// Ensures a persistent detached `tmux` session exists in `dir`, sends `command` + Enter,
/// waits briefly, and captures the live ANSI screen buffer.
pub fn tmux_run(session: &str, dir: &Path, command: &str) -> Result<String, String> {
    let sess = safe_session(session)?;
    if !tmux_available() {
        return Err(
            "`tmux` kurulu değil. Kalıcı oturum için uzak veya yerel makineye tmux kur.".into(),
        );
    }
    // Create session if absent
    let mut has = tmux();
    system::background(&mut has)
        .args(["has-session", "-t", &sess])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if !has.status().is_ok_and(|s| s.success()) {
        let mut new = tmux();
        system::background(&mut new)
            .args([
                "new-session",
                "-d",
                "-s",
                &sess,
                "-x",
                &COLUMNS.to_string(),
                "-y",
                "30",
                "-c",
                &dir.to_string_lossy(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let out = new.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(clean(&String::from_utf8_lossy(&out.stderr)));
        }
    }
    if !command.is_empty() {
        let mut send = tmux();
        system::background(&mut send)
            .args(["send-keys", "-t", &sess, "-l", command])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = send.status();
        let mut enter = tmux();
        system::background(&mut enter)
            .args(["send-keys", "-t", &sess, "Enter"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = enter.status();
        std::thread::sleep(std::time::Duration::from_millis(350));
    }
    tmux_capture(&sess)
}

/// Sends a control/navigation key (`C-c`, `q`, `Up`, `Down`, `Enter`) to a live `tmux` session.
pub fn tmux_send_key(session: &str, key: &str) -> Result<String, String> {
    let sess = safe_session(session)?;
    if !matches!(
        key,
        "C-c" | "C-d" | "q" | "Up" | "Down" | "Enter" | "Escape"
    ) {
        return Err("Desteklenmeyen tuş.".into());
    }
    let mut send = tmux();
    system::background(&mut send)
        .args(["send-keys", "-t", &sess, key])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _ = send.status();
    std::thread::sleep(std::time::Duration::from_millis(200));
    tmux_capture(&sess)
}

/// Captures the live ANSI pane content of a `tmux` session (preserving colors for `VtGrid`).
pub fn tmux_capture(session: &str) -> Result<String, String> {
    let sess = safe_session(session)?;
    let mut cap = tmux();
    system::background(&mut cap)
        .args(["capture-pane", "-e", "-p", "-S", "-120", "-t", &sess])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cap.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(clean(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_begins_at_the_left_and_an_odd_sign_after_esc_is_skipped() {
        let mut g = VtGrid::new(20, 5);
        g.feed("bir\niki\n\u{1b}ışık\n");
        assert_eq!(g.render_ansi().trim_end(), "bir\niki\nşık");
    }

    #[test]
    fn vt_grid_handles_cursor_overwrite_and_colors() {
        let mut g = VtGrid::new(80, 24);
        g.feed("Progress: 10%\rProgress: \x1b[32m100%\x1b[0m\n");
        let rendered = g.render_ansi();
        assert!(rendered.contains("Progress: ") && rendered.contains("100%"));
        assert!(!rendered.contains("10%"));
        g.feed("\x1b[2J\x1b[1;1H\x1b[1;31mTOP\x1b[0m");
        let rendered = g.render_ansi();
        assert!(rendered.contains("TOP") && !rendered.contains("Progress"));
    }
}
