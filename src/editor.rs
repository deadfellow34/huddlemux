//! UTF-8 editor and inline command palette. History belongs to this chat and stays in memory.
use crate::hud_view::HudView;
use crate::{
    catalog::Catalog,
    chat::Chat,
    hud::Hud,
    index::{Filter, Index},
    menu::{Kind, Menu, bare, command},
    model::{Provider, clean},
    paint::*,
    quota::Quota,
    terminal, time,
};
use std::io::IsTerminal;
use std::{
    env,
    io::{self, BufRead, Read, Write},
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Editor {
    history: Vec<String>,
    pending: Option<mpsc::Receiver<Home>>,
    home: Option<Home>,
    draft: Option<(Vec<char>, usize)>,
    pub welcome: bool,
}

struct Paste;
impl Drop for Paste {
    fn drop(&mut self) {
        let _ = io::stdout().write_all(b"\x1b[?2004l");
    }
}
fn byte(input: &mut impl Read) -> io::Result<Option<u8>> {
    let mut b = [0];
    Ok((input.read(&mut b)? > 0).then_some(b[0]))
}
pub(crate) fn escape(input: &mut impl Read) -> io::Result<String> {
    let mut seq = String::new();
    for _ in 0..12 {
        let Some(b) = byte(input)? else { break };
        seq.push(b as char);
        if seq.len() > 1 && (0x40..=0x7e).contains(&b) {
            break;
        }
    }
    Ok(seq)
}
fn unicode(input: &mut impl Read, first: u8) -> io::Result<Option<char>> {
    let n = match first {
        0..=127 => 1,
        194..=223 => 2,
        224..=239 => 3,
        240..=244 => 4,
        _ => return Ok(None),
    };
    let mut data = [first; 4];
    for b in &mut data[1..n] {
        let Some(next) = byte(input)? else {
            return Ok(None);
        };
        *b = next;
    }
    Ok(std::str::from_utf8(&data[..n])
        .ok()
        .and_then(|s| s.chars().next()))
}

#[derive(Default)]
struct Home {
    quota: Option<Quota>,
    all: usize,
    here: usize,
    recent: Vec<(String, String, String, String)>,
}
impl Home {
    fn load(data: &Index, cwd: std::path::PathBuf, provider: Provider) -> Self {
        let now = time::now();
        let filter = Filter {
            dir: cwd.canonicalize().unwrap_or(cwd),
            ..Filter::default()
        };
        let r = data.snapshot(&filter, 7, now);
        let quota = data.latest_quota(provider).cloned();
        let recent = r
            .sessions
            .iter()
            .take(3)
            .map(|s| {
                (
                    s.log.id.clone(),
                    s.log.label().to_owned(),
                    s.label.to_owned(),
                    time::age(now - s.last),
                )
            })
            .collect();
        let all = data
            .snapshot(
                &Filter {
                    all: true,
                    ..Filter::default()
                },
                7,
                now,
            )
            .sessions
            .len();
        Self {
            all,
            here: r.sessions.len(),
            quota,
            recent,
        }
    }
}
fn logo(chat: &Chat, w: usize) -> Vec<String> {
    let mut path = clean(&chat.cwd.to_string_lossy());
    if let Some(home) = env::var_os("HOME")
        && let Ok(relative) = chat.cwd.strip_prefix(home)
    {
        path = if relative.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", clean(&relative.to_string_lossy()))
        }
    }
    let name = chat.provider_name();
    let mode = if chat.connection.profile().is_some() {
        "Yerel ACP · Ücretlenebilir"
    } else if chat.connection.api() {
        "Metin · Ayrı ücretlenebilir"
    } else {
        "Abonelik · Proje araçları"
    };
    let color = if chat.connection.provider() == Provider::Codex {
        MINT
    } else {
        GOLD
    };
    if w < 52 {
        return vec![format!(
            "  {}   {}   {}",
            style(MINT, "HUDDLEMUX"),
            style(BOLD, name),
            style(DIM, path)
        )];
    }
    let version = style(DIM, concat!("v", env!("CARGO_PKG_VERSION")));
    let len = w.saturating_sub(34);
    if width(&path) > len {
        let tail = path
            .chars()
            .rev()
            .take(len.saturating_sub(1))
            .collect::<Vec<_>>();
        path = format!("…{}", tail.iter().rev().collect::<String>())
    }
    vec![
        String::new(),
        format!(
            "  {}{}{}   {}  {version}",
            style(MINT, "█▀█ █▀█ "),
            style(SKY, "▀█▀ "),
            style(LILAC, "▄▀█ █▄▀"),
            style(BOLD, pad(&path, len))
        ),
        format!(
            "  {}{}{}   {} {}  {}",
            style(MINT, "█▄█ █▀▄ "),
            style(SKY, " █  "),
            style(LILAC, "█▀█ █ █"),
            style(color, "●"),
            style(BOLD, name),
            style(DIM, mode)
        ),
    ]
}
fn tint(s: &str) -> String {
    let mut result = String::new();
    for token in s.split_inclusive(' ') {
        let color = if token.starts_with('/') {
            MINT
        } else if token.starts_with('@') || token.starts_with("http") {
            SKY
        } else if token.starts_with('`') || token.starts_with("--") {
            GOLD
        } else if token.starts_with('#') || token.starts_with("**") {
            LILAC
        } else {
            TYPED
        };
        result.push_str(&style(color, token));
    }
    result
}
pub fn prompt_height(rows: usize) -> usize {
    match rows {
        0..=14 => 1,
        15..=19 => 2,
        20..=29 => 3,
        _ => 4,
    }
}
/// Keeps the text off the line above it, where the window has room for that.
pub fn airy(mut rows: Vec<String>, y: usize, h: usize) -> (Vec<String>, usize) {
    if h < AIR {
        return (rows, y);
    }
    rows.insert(0, String::new());
    if rows.last().is_some_and(String::is_empty) && rows.len() > y + 2 {
        rows.pop();
    }
    (rows, y + 1)
}
/// From this height on the boxes of a chat stand apart.
pub const AIR: usize = 20;
pub fn border(w: usize, draft: bool) -> String {
    let tag = if draft {
        style(SKY, " TASLAK ")
    } else {
        style(SEN, " SEN ")
    };
    if w < 12 {
        return rule(w);
    }
    format!("{}{}{}", rule(1), tag, rule(w - 1 - width(&tag)))
}
pub fn compose(chars: &[char], pos: usize, w: usize, height: usize) -> (Vec<String>, usize, usize) {
    let limit = w.saturating_sub(4).max(3);
    let mut rows = vec![String::new()];
    let mut x = 0;
    let mut cursor = (0, 0);
    for (i, &c) in chars.iter().enumerate() {
        if c != '\n' && x + cells(c) > limit {
            rows.push(String::new());
            x = 0
        }
        if i == pos {
            cursor = (rows.len() - 1, x)
        }
        if c == '\n' {
            rows.push(String::new());
            x = 0
        } else {
            rows.last_mut().unwrap().push(c);
            x += cells(c)
        }
    }
    if pos == chars.len() {
        cursor = (rows.len() - 1, x)
    }
    let from = cursor.0.saturating_sub(height.saturating_sub(1));
    let lines = rows
        .iter()
        .enumerate()
        .skip(from)
        .take(height)
        .map(|(i, s)| {
            let marker = if i == 0 {
                style(MINT, "❯")
            } else {
                style(EDGE, "│")
            };
            let content = if chars.is_empty() {
                style(DIM, "Mesaj yaz veya / ile komutları aç")
            } else {
                tint(s)
            };
            format!(" {marker} {content}")
        })
        .collect();
    (lines, cursor.0 - from, cursor.1 + 3)
}
/// A key that deletes goes on by itself while it is held. When it has emptied a command and
/// the message that was put aside is back, it must not go on there.
#[derive(Default)]
struct Held {
    key: u8,
    back: Option<Instant>,
}
impl Held {
    fn ignores(&mut self, key: u8) -> bool {
        let same = std::mem::replace(&mut self.key, key) == key && matches!(key, 8 | 21 | 127);
        let held = same && self.back.is_some_and(|t| t.elapsed() < RELEASED);
        self.back = held.then(Instant::now);
        held
    }
}
/// A held key is repeated in a shorter time than this.
const RELEASED: Duration = Duration::from_millis(600);

impl Editor {
    pub fn start(chat: &Chat, data: &Index, hud: &mut Hud) -> Self {
        let mut editor = Self {
            welcome: chat.id.is_none(),
            ..Self::default()
        };
        if enabled() {
            if !chat.connection.api() && chat.native.is_none() {
                hud.limits = huddlemux_core::allowance::kept::read(chat.connection.provider())
            }
            if chat.id.is_some() {
                if !chat.connection.api()
                    && chat.native.is_none()
                    && let Some(q) = data.latest_quota(chat.connection.provider())
                    && hud.quota.as_ref().is_none_or(|live| q.rank() > live.rank())
                {
                    hud.quota = Some(q.clone())
                }
            } else if let Ok(mut next) = Index::new() {
                // The first keypress must never wait for a multi-gigabyte archive scan.
                let (tx, rx) = mpsc::channel();
                let cwd = chat.cwd.clone();
                let provider = chat.connection.provider();
                std::thread::spawn(move || {
                    next.preview();
                    let _ = tx.send(Home::load(&next, cwd, provider));
                });
                editor.pending = Some(rx);
            }
        }
        editor
    }
    fn header(&self, chat: &Chat, w: usize, space: usize) -> Vec<String> {
        if !self.welcome || space < 2 {
            return vec![];
        }
        let mut lines = logo(chat, w);
        if space >= lines.len() + 4 {
            lines.push(String::new());
            if let Some(home) = &self.home {
                let title = format!(
                    "  {}  {}",
                    style(BOLD, "Bu klasör"),
                    style(DIM, format!("· {} konuşma", home.here))
                );
                let all = format!(
                    "{} {}  ",
                    style(SKY, "/all"),
                    style(DIM, format!("Tüm makine · {}", home.all))
                );
                lines.push(format!(
                    "{}{}",
                    pad(&title, w.saturating_sub(width(&all))),
                    all
                ));
                if home.recent.is_empty() {
                    lines.push(style(DIM, "  Henüz konuşma yok. İlk mesajınla başla."));
                }
                for (i, (_, p, title, age)) in home
                    .recent
                    .iter()
                    .enumerate()
                    .take(space.saturating_sub(lines.len() + 1))
                {
                    let color = if matches!(p.as_str(), "Codex" | "OAI API") {
                        MINT
                    } else {
                        GOLD
                    };
                    lines.push(format!(
                        "  {}   {}  {}  {}",
                        style(DIM, format!("/{}", i + 1)),
                        style(color, pad(p, 7)),
                        pad(title, w.saturating_sub(25)),
                        style(DIM, age)
                    ))
                }
            } else {
                lines.push(style(DIM, "  Konuşmalar taranıyor…"))
            }
        }
        if space >= lines.len() + 2 {
            lines.push(String::new());
            let keys = [
                if chat.connection.provider() == Provider::Claude {
                    ("/codex", "Codex’e geç")
                } else {
                    ("/claude", "Claude’a geç")
                },
                ("/model", "Model"),
                ("/effort", "Effort"),
                ("/connect", "Asistan"),
                ("/resume", "Geçmiş"),
                ("/usage", "Kullanım"),
                ("/thinking", "Görünüm"),
            ];
            let mut row = "  ".to_string();
            for (k, desc) in keys {
                let item = format!("{} {}   ", style(SKY, k), style(DIM, desc));
                if width(&row) + width(&item) <= w {
                    row.push_str(&item)
                }
            }
            lines.push(row);
        }
        lines.truncate(space);
        lines
    }
    pub fn saved(&self) -> String {
        self.draft
            .as_ref()
            .map(|(s, _)| s.iter().collect())
            .unwrap_or_default()
    }
    pub fn stage(&mut self, text: String) {
        let chars = text.chars().collect::<Vec<_>>();
        let end = chars.len();
        self.draft = Some((chars, end));
    }
    pub fn carry_into(&mut self, draft: &mut Draft) {
        if let Some((chars, pos)) = self.draft.take() {
            draft.chars = chars;
            draft.pos = pos;
        }
    }
    pub fn restore(&mut self, draft: Draft) {
        self.put_aside(draft.chars, draft.pos)
    }
    /// Keeps a message for later, below one that waits already.
    fn put_aside(&mut self, line: Vec<char>, pos: usize) {
        if line.is_empty() {
            return;
        }
        let (mut text, _) = self.draft.take().unwrap_or_default();
        join(&mut text, &line);
        let pos = text.len() - line.len() + pos;
        self.draft = Some((text, pos))
    }
    pub fn read(
        &mut self,
        chat: &Chat,
        cat: &Catalog,
        hud: &mut Hud,
        work: &mut crate::work::Work,
        engine: &mut huddlemux_core::engine::Engine,
        monitor: Option<&huddlemux_core::remote::live::Monitor>,
    ) -> io::Result<Option<String>> {
        if !enabled() {
            if io::stdin().is_terminal() {
                eprint!("  Sen  ›  ")
            }
            let mut line = String::new();
            return Ok((io::stdin().read_line(&mut line)? > 0).then_some(line));
        }
        let _guard = terminal::Guard::open()?;
        let _paste = Paste;
        let mut block = Block::default();
        io::stdout().write_all(b"\x1b[?2004h")?;
        let mut input = terminal::input(false);
        let mut buffered = false;
        let (mut line, mut pos) = self.draft.take().unwrap_or_default();
        let mut saved = Vec::new();
        let mut history = self.history.len();
        let mut paste = false;
        let mut focus = false;
        let mut dismissed = false;
        let mut index = None;
        let mut size = (0, 0);
        let mut last = Instant::now();
        let mut render = true;
        let mut menu = None;
        let mut agent: Option<usize> = None;
        let mut detail = false;
        let mut held = Held::default();
        loop {
            // The command has been emptied, so the message that was put aside comes back.
            if line.is_empty()
                && let Some((old, i)) = self.draft.take()
            {
                (line, pos) = (old, i);
                held.back = Some(Instant::now());
                render = true
            }
            if !buffered && engine.idle(hud) {
                if let Some(m) = monitor {
                    m.agents(&hud.progress.agents.rows)
                }
                render = true
            }
            if !buffered && engine.hand_over(hud.progress.agents.running()) {
                if let Some(m) = monitor {
                    m.leave()
                }
                hud.notice =
                    "Bu sohbet başka bir pencerede sürüyor. Buradan yazınca geri gelir.".into();
                render = true
            }
            if !buffered && let Some(done) = work.jobs.poll() {
                hud.notice = done;
                render = true;
            }
            // Return to the chat loop before entering any approval UI.
            // Editing and bracketed pastes must never be interrupted.
            if line.is_empty() && !paste && !buffered && work.review_due(chat) {
                return Ok(Some(String::new()));
            }
            if let Some(rx) = &self.pending {
                match rx.try_recv() {
                    Ok(next) => {
                        if !chat.connection.api()
                            && chat.native.is_none()
                            && let Some(q) = &next.quota
                            && hud.quota.as_ref().is_none_or(|live| q.rank() > live.rank())
                        {
                            hud.quota = Some(q.clone())
                        }
                        self.home = Some(next);
                        self.pending = None;
                        render = true
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.pending = None;
                        self.home = Some(Home::default());
                        render = true
                    }
                    _ => {}
                }
            }
            // Where the window has a new width, the messages get it as well.
            if !paste && !buffered && size == terminal::size() && crate::transcript::stale() {
                crate::transcript::fit(&mut block);
                render = true
            }
            // Coalesce a burst of ordinary text already in stdin's buffer. Menus
            // still process each key, even when arrows and Enter arrive together.
            if !paste
                && (!buffered || line.first() == Some(&'/') || menu.is_some())
                && (render || terminal::size() != size || last.elapsed() > Duration::from_secs(15))
            {
                size = terminal::size();
                last = Instant::now();
                let (w, h) = (
                    size.0.saturating_sub(1).max(1),
                    size.1.saturating_sub(1).max(1),
                );
                menu = if !dismissed && line.first() == Some(&'/') {
                    Menu::for_line(&line.iter().collect::<String>(), chat, cat)
                } else {
                    None
                };
                let (mut prompt, y, x) = compose(&line, pos, w, (h * 2 / 5).clamp(1, 16));
                if menu.is_none() {
                    prompt.resize(prompt.len().max(prompt_height(h + 1)), String::new())
                }
                let (prompt, y) = airy(prompt, y, h);
                let mut info = hud.chat_rows(w, h);
                let gap = usize::from(h >= AIR);
                let mut space = h.saturating_sub(prompt.len() + 2 + gap);
                if menu.is_some() && space < info.len() + 4 {
                    info.clear()
                }
                space = space.saturating_sub(info.len());
                let options = if let Some(n) = agent {
                    crate::progress_view::agents(&hud.progress.agents.rows, w, space, n, detail)
                } else if let Some(m) = &menu {
                    let at = *index.get_or_insert_with(|| m.initial());
                    m.lines(w, space, at)
                } else {
                    vec![]
                };
                space = space.saturating_sub(options.len());
                let note = if !hud.notice.is_empty() {
                    style(MINT, format!("  ✓ {}", hud.notice))
                } else if agent.is_none() && menu.is_none() && !hud.progress.agents.rows.is_empty()
                {
                    style(
                        SKY,
                        format!(
                            "  {} · Ctrl+B",
                            huddlemux_core::agents::count(&hud.progress.agents.rows)
                        ),
                    )
                } else if work.jobs.running() > 0 && menu.is_none() {
                    style(
                        SKY,
                        format!("  ● {} görev çalışıyor   ·   /agents", work.jobs.running()),
                    )
                } else if self.welcome && !chat.connection.api() && menu.is_none() {
                    style(
                        DIM,
                        "  Yalnızca güvendiğin projelerde kullan. Hook’lar çalışabilir.",
                    )
                } else {
                    String::new()
                };
                let mut lines =
                    self.header(chat, w, space.saturating_sub(usize::from(!note.is_empty())));
                if !note.is_empty() && lines.len() < space {
                    if lines.is_empty() && space > 1 {
                        lines.push(String::new())
                    }
                    lines.push(note)
                }
                lines.resize(lines.len() + gap, String::new());
                lines.push(border(w, false));
                let row = lines.len() + y;
                lines.extend(prompt);
                lines.extend(options);
                lines.push(rule(w));
                lines.extend(info);
                block.draw(lines, row, x, true)?;
                render = false;
            }
            let available = input.fill_buf()?;
            buffered = available.len() > 1;
            let Some(&ch) = available.first() else {
                continue;
            };
            input.consume(1);
            render = true;
            if held.ignores(ch) {
                continue;
            }
            if !paste && panel_key(ch) && !hud.progress.agents.rows.is_empty() {
                agent = if agent.is_some() { None } else { Some(0) };
                detail = false;
                continue;
            }
            if !paste && agent.is_some() && matches!(ch, 10 | 13) {
                detail = !detail;
                continue;
            }
            if ch == 27 {
                let seq = escape(&mut input)?;
                buffered = false;
                match seq.as_str() {
                    "[200~" => paste = true,
                    "[201~" => {
                        paste = false;
                        index = None;
                        focus = false
                    }
                    _ if paste => {}
                    "" if agent.is_some() => {
                        agent = None;
                        detail = false;
                    }
                    "[A" | "[B" if agent.is_some() => {
                        let n = hud.progress.agents.rows.len() + 1;
                        agent =
                            Some((agent.unwrap_or(0) + if seq == "[A" { n - 1 } else { 1 }) % n);
                        detail = false;
                    }
                    "" => {
                        if menu.is_some() || command(&line.iter().collect::<String>()) {
                            line.clear();
                            pos = 0
                        }
                        dismissed = true;
                        focus = false;
                        index = None;
                    }
                    "[A" | "[B" if menu.is_some() => {
                        let n = menu.as_ref().unwrap().entries.len();
                        let i = index.unwrap_or(0);
                        index = Some((i + if seq == "[A" { n - 1 } else { 1 }) % n);
                        focus = true
                    }
                    "[A" | "[B" => {
                        if history == self.history.len() {
                            saved = line.clone()
                        }
                        history = if seq == "[A" {
                            history.saturating_sub(1)
                        } else {
                            (history + 1).min(self.history.len())
                        };
                        line = self
                            .history
                            .get(history)
                            .map_or_else(|| saved.clone(), |s| s.chars().collect());
                        pos = line.len();
                        index = None;
                        dismissed = false;
                    }
                    "[C" => pos = (pos + 1).min(line.len()),
                    "[D" => pos = pos.saturating_sub(1),
                    "[H" | "OH" => pos = 0,
                    "[F" | "OF" => pos = line.len(),
                    "[3~" if pos < line.len() => {
                        line.remove(pos);
                        index = None;
                        focus = false
                    }
                    "[13;2u" | "[27;2;13~" | "\r" | "\n" => {
                        line.insert(pos, '\n');
                        pos += 1
                    }
                    _ => {}
                }
                continue;
            }
            if !paste && matches!(ch, 15 | 16 | 7 | 18 | 11) {
                let listed = menu.is_some() || bare(&line.iter().collect::<String>());
                if !listed || ch == 15 && self.draft.is_none() {
                    self.put_aside(line, pos)
                }
                line = match ch {
                    15 => return Ok(Some("/read".into())),
                    11 => "/",
                    16 => "/model",
                    7 => "/effort",
                    _ => "/resume",
                }
                .chars()
                .collect();
                pos = line.len();
                index = None;
                focus = true;
                dismissed = false;
                continue;
            }
            if !paste
                && matches!(ch, 9 | 13 | 10)
                && let Some(m) = &menu
            {
                let entry = &m.entries[index.unwrap_or(0).min(m.entries.len() - 1)];
                let value = entry.value.clone();
                if m.kind == Kind::Commands {
                    if matches!(
                        value.as_str(),
                        "/agent"
                            | "/run"
                            | "/output"
                            | "/stop"
                            | "/undo"
                            | "/handoff"
                            | "/finding"
                            | "/worktree"
                            | "/ask"
                    ) {
                        line = format!("{value} ").chars().collect();
                        pos = line.len();
                        index = None;
                        focus = false;
                        continue;
                    }
                    if value == "/exit" && line.len() != value.len() && !focus {
                        continue;
                    }
                    if ch == 9
                        || matches!(
                            value.as_str(),
                            "/model"
                                | "/effort"
                                | "/thinking"
                                | "/options"
                                | "/connect"
                                | "/api"
                                | "/sub"
                                | "/acp"
                        )
                    {
                        line = value.chars().collect();
                        pos = line.len();
                        index = None;
                        focus = true;
                        continue;
                    }
                    if !focus && line.len() == 1 {
                        continue;
                    }
                } else if !focus && !line.contains(&' ') {
                    line.push(' ');
                    pos += 1;
                    focus = true;
                    continue;
                }
                if ch == 9 {
                    line = value.chars().collect();
                    pos = line.len();
                    index = None;
                    focus = true;
                    continue;
                }
                let typed = line.iter().collect::<String>();
                return Ok(Some(m.choice(value, typed, focus)));
            }
            if !paste && (ch == 13 || ch == 10) {
                let s: String = line.into_iter().collect();
                if let Some(i) = s.strip_prefix('/').and_then(|n| n.parse::<usize>().ok())
                    && self.welcome
                    && let Some((id, _, _, _)) = self
                        .home
                        .as_ref()
                        .and_then(|h| h.recent.get(i.wrapping_sub(1)))
                {
                    return Ok(Some(format!("/resume {id}")));
                }
                if !s.trim().is_empty() && s.len() < 8192 && self.history.last() != Some(&s) {
                    if self.history.len() == 64 {
                        self.history.remove(0);
                    }
                    self.history.push(s.clone())
                }
                return Ok(Some(s));
            }
            index = None;
            focus = false;
            dismissed = false;
            if !ch.is_ascii() {
                buffered = false
            }
            match ch {
                13 | 10 if line.len() < 96 * 1024 => {
                    line.insert(pos, '\n');
                    pos += 1
                }
                _ if paste && ch < 32 => {}
                3 if !line.is_empty() => {
                    line.clear();
                    pos = 0
                }
                3 | 4 => return Ok(None),
                1 => pos = 0,
                5 => pos = line.len(),
                21 => {
                    line.clear();
                    pos = 0
                }
                127 | 8 if pos > 0 => {
                    pos -= 1;
                    line.remove(pos);
                }
                _ => {
                    if let Some(c) = unicode(&mut input, ch)?
                        && !c.is_control()
                        && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                        && line.len() < 96 * 1024
                    {
                        line.insert(pos, c);
                        pos += 1
                    }
                }
            }
        }
    }
}

/// After so much silence the end of a paste got lost, and Enter must work again.
const LOST: Duration = Duration::from_secs(2);

// Keystrokes during a turn are held locally. Even a full pasted line can never
// answer an approval or dispatch a second request without a fresh Enter.
#[derive(Default)]
pub struct Draft {
    managing: bool,
    queue_cursor: usize,
    editing: Option<(u64, Vec<char>, usize)>,
    pub codex: bool,
    can_steer: bool,
    steer_failed: bool,
    direction: Option<String>,
    submitted: bool,
    pub queue: huddlemux_core::queue::Queue,
    pub turn: u64,
    chars: Vec<char>,
    pos: usize,
    bytes: Vec<u8>,
    esc: Option<String>,
    paste: bool,
    /// When the last key came in.
    heard: Option<Instant>,
    pub panel: bool,
    pub selection: usize,
    pub details: bool,
    pub folded: bool,
    pub agent_count: usize,
}
fn panel_key(ch: u8) -> bool {
    matches!(ch, 2 | 7)
        && ch
            == if std::env::var("HUDDLEMUX_AGENTS_KEY")
                .or_else(|_| std::env::var("ORTAK_AGENTS_KEY"))
                .as_deref()
                == Ok("ctrl+g")
            {
                7
            } else {
                2
            }
}
/// Puts a second text below the first one.
fn join(first: &mut Vec<char>, second: &[char]) {
    if !first.is_empty() {
        first.push('\n')
    }
    first.extend(second)
}
impl Draft {
    pub fn steering(&mut self, status: huddlemux_core::stream::Steering) {
        use huddlemux_core::stream::Steering;
        self.steer_failed = status == Steering::Unconfirmed;
        self.can_steer = !self.steer_failed;
        if status == Steering::Ready {
            return;
        }
        if let Some(text) = self.direction.take()
            && status == Steering::Accepted
            && self.chars.iter().copied().eq(text.chars())
        {
            self.chars.clear();
            self.pos = 0;
        }
        self.submitted = false;
        if status == Steering::Unconfirmed {
            self.queue.pause()
        }
    }
    pub fn take_direction(&mut self) -> Option<String> {
        if self.submitted {
            return None;
        }
        let text = self.direction.clone()?;
        self.submitted = true;
        Some(text)
    }
    pub fn uncertain(&self) -> bool {
        self.steer_failed || self.direction.is_some()
    }

    pub fn in_paste(&self) -> bool {
        self.paste || self.esc.is_some() && !self.lone_esc()
    }
    /// Somebody pressed Esc. What a terminal begins with one comes at once.
    fn lone_esc(&self) -> bool {
        let over = |t: Instant| t.elapsed() >= LOST / 20;
        self.esc.as_deref() == Some("") && self.heard.is_none_or(over)
    }
    /// Whether the rest of a paste is on its way. Another reader would take it for typed
    /// text, and a line break in it for Enter.
    pub fn arriving(&self) -> bool {
        // An Esc can be the beginning of the mark before a paste.
        let most = if self.paste { LOST } else { LOST / 20 };
        self.in_paste() && self.heard.is_some_and(|t| t.elapsed() < most)
    }
    pub fn poll(&mut self) -> bool {
        let mut input = terminal::input(true);
        let pending =
            self.esc.as_deref() == Some("") && (self.panel || self.managing) && !self.paste;
        let mut chunk = [0; 4096];
        for _ in 0..8 {
            match input.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if !self.feed(&chunk[..n]) {
                        return false;
                    }
                }
            }
        }
        if pending && self.esc.as_deref() == Some("") {
            self.esc = None;
            self.close_queue();
            self.panel = false;
            self.details = false
        }
        true
    }
    fn restore_text(&mut self) {
        if let Some((_, chars, pos)) = self.editing.take() {
            self.chars = chars;
            self.pos = pos;
            self.bytes.clear();
        }
    }
    fn close_queue(&mut self) {
        self.restore_text();
        self.managing = false;
    }
    /// The answer is over, and the queue cannot be changed in the box any more. A change that
    /// was not saved yet is saved now. What the queue refuses stays in the box.
    pub fn end_queue(&mut self) -> bool {
        let id = self.editing.as_ref().map(|(id, _, _)| *id);
        let change = id.map(|id| (id, self.chars.iter().collect::<String>()));
        self.close_queue();
        let Some((id, text)) = change.filter(|(_, text)| !text.trim().is_empty()) else {
            return false;
        };
        let saved = self.queue.edit(id, text.clone()).is_ok();
        if !saved {
            join(&mut self.chars, &text.chars().collect::<Vec<_>>());
            self.pos = self.chars.len()
        }
        saved
    }
    fn manage(&mut self, key: u8) {
        if key == b' ' {
            self.queue.paused = false;
            self.close_queue();
            return;
        }
        let Some(item) = self.queue.rows().get(self.queue_cursor) else {
            return;
        };
        match key {
            b'd' => {
                self.queue.remove(item.id);
                self.queue_cursor = self
                    .queue_cursor
                    .min(self.queue.rows().len().saturating_sub(1));
                if self.queue.rows().is_empty() {
                    self.queue.paused = false;
                    self.close_queue()
                }
            }
            b'e' => {
                let chars = item.text.chars().collect::<Vec<_>>();
                self.editing = Some((item.id, std::mem::replace(&mut self.chars, chars), self.pos));
                self.pos = self.chars.len()
            }
            _ => {}
        }
    }
    fn feed(&mut self, data: &[u8]) -> bool {
        if self.lone_esc() {
            self.esc = None
        }
        self.heard = Some(Instant::now());
        for &b in data {
            if b == 3 && !self.paste {
                return false;
            }
            if let Some(s) = &mut self.esc {
                s.push(b as char);
                if s.len() >= 12 || (s.len() > 1 && (0x40..=0x7e).contains(&b)) {
                    match s.as_str() {
                        "[200~" => self.paste = true,
                        "[201~" => self.paste = false,
                        "[A" | "[B" if self.managing && self.editing.is_none() && !self.paste => {
                            let n = self.queue.rows().len().max(1);
                            self.queue_cursor =
                                (self.queue_cursor + if s == "[A" { n - 1 } else { 1 }) % n;
                        }
                        "[A" | "[B" if self.panel && !self.paste => {
                            let n = self.agent_count + 1;
                            self.selection =
                                (self.selection + if s == "[A" { n - 1 } else { 1 }) % n;
                            self.details = false;
                        }
                        "[D" if !self.paste => self.pos = self.pos.saturating_sub(1),
                        "[C" if !self.paste => self.pos = (self.pos + 1).min(self.chars.len()),
                        _ => {}
                    }
                    self.esc = None;
                }
                continue;
            }
            match b {
                27 => self.esc = Some(String::new()),
                16 if !self.paste && self.bytes.is_empty() && self.direction.is_none() => {
                    if self.managing {
                        self.close_queue()
                    } else if !self.queue.rows().is_empty() {
                        self.panel = false;
                        self.managing = true;
                        self.queue.pause();
                        self.queue_cursor = 0;
                    }
                }
                _ if self.managing && self.editing.is_none() => {
                    if !self.paste {
                        self.manage(b)
                    }
                }
                13 | 10 if !self.paste && self.editing.is_some() => {
                    if let Some((id, _, _)) = &self.editing
                        && self.queue.edit(*id, self.chars.iter().collect()).is_ok()
                    {
                        self.restore_text()
                    }
                }
                18 | 25 if self.managing => {}
                _ if !self.managing && !self.paste && self.agent_count > 0 && panel_key(b) => {
                    self.panel = !self.panel;
                    self.selection = 0;
                    self.details = false
                }
                18 if self.can_steer
                    && !self.panel
                    && !self.in_paste()
                    && self.bytes.is_empty()
                    && self.direction.is_none() =>
                {
                    let text: String = self.chars.iter().collect();
                    if huddlemux_core::queue::validate(&text).is_ok() {
                        self.direction = Some(text)
                    }
                }
                25 if self.direction.is_none()
                    && !self.panel
                    && !self.in_paste()
                    && self.bytes.is_empty() =>
                {
                    if self
                        .queue
                        .add(self.chars.iter().collect(), self.turn)
                        .is_ok()
                    {
                        self.chars.clear();
                        self.pos = 0;
                    }
                }
                13 | 10 if self.panel && !self.paste => self.details = !self.details,
                20 | 15
                    if !self.paste
                        && b == if std::env::var("HUDDLEMUX_ACTIVITY_KEY")
                            .or_else(|_| std::env::var("ORTAK_ACTIVITY_KEY"))
                            .as_deref()
                            == Ok("ctrl+o")
                        {
                            15
                        } else {
                            20
                        } =>
                {
                    self.folded = !self.folded
                }
                127 | 8 if self.pos > 0 && !self.paste => {
                    self.pos -= 1;
                    self.chars.remove(self.pos);
                }
                21 if !self.paste => {
                    self.chars.clear();
                    self.pos = 0
                }
                1 if !self.paste => self.pos = 0,
                5 if !self.paste => self.pos = self.chars.len(),
                13 | 10 if self.chars.len() < 96 * 1024 => {
                    self.chars.insert(self.pos, '\n');
                    self.pos += 1
                }
                32..=126 | 128..=255 if self.chars.len() < 96 * 1024 => {
                    self.bytes.push(b);
                    match std::str::from_utf8(&self.bytes) {
                        Ok(s) => {
                            if let Some(c) = s.chars().next()
                                && !c.is_control()
                                && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                            {
                                self.chars.insert(self.pos, c);
                                self.pos += 1
                            }
                            self.bytes.clear()
                        }
                        Err(e) if e.error_len().is_some() => self.bytes.clear(),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        true
    }
    pub fn lines(&self, w: usize, h: usize) -> (Vec<String>, usize, usize) {
        let (mut rows, y, x) = compose(&self.chars, self.pos, w, (h / 4).clamp(1, 6));
        if self.managing && self.editing.is_none() {
            if let Some(entry) = self.queue.rows().get(self.queue_cursor) {
                rows = vec![
                    format!(
                        "Sıra durdu · {}/{} · ↑↓ · e düzenle · d sil",
                        self.queue_cursor + 1,
                        self.queue.rows().len()
                    ),
                    entry
                        .text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(w / 2)
                        .collect(),
                    "Boşluk devam · Ctrl+P kapat".into(),
                ];
                return (rows, 0, 0);
            }
        } else if self.editing.is_some() {
            let valid =
                huddlemux_core::queue::validate(&self.chars.iter().collect::<String>()).is_ok();
            rows.push(
                if valid {
                    "Sırayı düzenle · Enter kaydet · Ctrl+P vazgeç"
                } else {
                    "Düz mesaj gerekli · Ctrl+P vazgeç"
                }
                .into(),
            );
        } else if self.chars.is_empty() {
            rows[0] = format!(
                " {} {}",
                style(MINT, "❯"),
                style(
                    DIM,
                    format!(
                        "Sonraki mesaj · Ctrl+Y sıra ({}) · Ctrl+P yönet{}",
                        self.queue.rows().len(),
                        if self.can_steer {
                            " · Ctrl+R yönlendir"
                        } else if self.codex {
                            " · turn/steer veya tur kimliği doğrulanmadı"
                        } else {
                            ""
                        }
                    )
                )
            )
        }
        rows.resize(rows.len().max(prompt_height(h + 1)), String::new());
        (rows, y, x)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manage_pending_while_streaming() {
        let mut d = Draft::default();
        d.feed("bir\u{19}iki\u{19}taslak\u{10}".as_bytes());
        assert!(d.queue.paused);
        d.feed(b"e\x15new\r");
        assert_eq!(d.queue.rows()[0].text, "new");
        d.feed(b"\x1b[Bd");
        assert_eq!(d.queue.rows().len(), 1);
        d.feed(b"\x10");
        assert_eq!(d.chars.iter().collect::<String>(), "taslak");
    }
    #[test]
    fn a_change_that_was_not_saved_outlives_the_answer() {
        let end = |keys: &str| {
            let mut d = Draft::default();
            d.feed(format!("eski\u{19}taslak\u{10}e{keys}").as_bytes());
            let saved = d.end_queue();
            assert!(!d.managing && d.editing.is_none());
            let draft = d.chars.iter().collect::<String>();
            (saved, d.queue.rows()[0].text.clone(), draft)
        };
        let told = |saved, queued: &str, draft: &str| (saved, queued.into(), draft.into());
        assert_eq!(end(" söz"), told(true, "eski söz", "taslak"));
        assert_eq!(end("\u{15}"), told(false, "eski", "taslak"));
        // A path is ordinary text. A real command stays in the draft.
        assert_eq!(end("\u{15}/yol/a.txt"), told(true, "/yol/a.txt", "taslak"));
        assert_eq!(
            end("\u{15}/compact"),
            told(false, "eski", "taslak\n/compact")
        );
        assert_eq!(end(" söz\u{10}"), told(false, "eski", "taslak"));
        assert_eq!(end(" söz\r"), told(false, "eski söz", "taslak"));
    }
    #[test]
    fn refused_direction_preserves_draft_and_stops_dispatch() {
        use huddlemux_core::stream::Steering;
        let mut d = Draft::default();
        d.steering(Steering::Ready);
        d.feed("sırada\x19taslak\x12".as_bytes());
        assert_eq!(d.take_direction().as_deref(), Some("taslak"));
        d.steering(Steering::Unconfirmed);
        assert!(d.uncertain() && d.queue.next_after(true).is_none());
        assert_eq!(d.chars.iter().collect::<String>(), "taslak");
        assert!(d.take_direction().is_none());
    }
    #[test]
    fn draft_keeps_split_unicode_and_never_sends_enter() {
        let mut d = Draft::default();
        for b in "İyi\n\x1b[Dx".as_bytes() {
            assert!(d.feed(&[*b]))
        }
        assert_eq!(d.chars.iter().collect::<String>(), "İyix\n");
        assert!(!d.feed(&[3]));
    }
    #[test]
    fn the_rest_of_a_paste_is_waited_for_but_not_for_ever() {
        let mut d = Draft::default();
        for (keys, waits) in [("a", false), ("\x1b", true), ("[200~b\r", true)] {
            d.feed(keys.as_bytes());
            assert_eq!(d.arriving(), waits, "{keys:?}");
        }
        d.heard = Instant::now().checked_sub(LOST);
        assert!(d.in_paste() && !d.arriving());
        d.feed(b"\r\x1b[201~");
        assert!(!d.arriving());
        assert_eq!(d.chars.iter().collect::<String>(), "ab\n\n");
    }
    #[test]
    fn an_esc_on_its_own_takes_no_letters_and_no_question() {
        let mut d = Draft::default();
        d.feed(b"\x1b");
        assert!(d.in_paste());
        d.heard = Instant::now().checked_sub(LOST / 20);
        // A question can be shown, and what is typed next is kept.
        assert!(!d.in_paste());
        d.feed("evet".as_bytes());
        assert_eq!(d.chars.iter().collect::<String>(), "evet");
        // An arrow is still one key.
        d.feed(b"\x1b");
        d.feed(b"[D!");
        assert_eq!(d.chars.iter().collect::<String>(), "eve!t");
    }
    #[test]
    fn a_held_key_stops_at_the_message_that_comes_back() {
        for key in [8, 21, 127] {
            let mut held = Held::default();
            assert!(!held.ignores(key));
            held.back = Some(Instant::now());
            assert!(held.ignores(key) && held.ignores(key));
            // Another key, or a moment without it, and it deletes again.
            assert!(!held.ignores(b'a') && !held.ignores(key));
            held.back = Instant::now().checked_sub(RELEASED);
            assert!(!held.ignores(key) && !held.ignores(key));
        }
        let mut held = Held::default();
        held.ignores(b'a');
        held.back = Some(Instant::now());
        assert!(!held.ignores(b'a'));
    }
    #[test]
    fn the_text_keeps_off_the_label_where_there_is_room() {
        let rows = |n: usize| vec!["❯ metin".to_string(), String::new()][..n].to_vec();
        // The empty line below moves above, so the box does not grow.
        assert_eq!(airy(rows(2), 0, 30), (vec!["".into(), "❯ metin".into()], 1));
        assert_eq!(airy(rows(1), 0, 30).0.len(), 2);
        assert_eq!(airy(rows(2), 0, AIR - 1), (rows(2), 0));
    }
    #[test]
    fn composer_uses_available_width_and_grows() {
        let chars = "x".repeat(189).chars().collect::<Vec<_>>();
        let (rows, y, x) = compose(&chars, 189, 100, 10);
        assert_eq!((rows.len(), y, x), (2, 1, 96));
        assert_eq!(Draft::default().lines(90, 30).0.len(), 4);
    }
}
