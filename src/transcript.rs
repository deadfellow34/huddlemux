//! Streaming Markdown, with complete lines committed to normal terminal scrollback.
mod blocks;
mod code;
mod depth;
mod diagram;
mod marks;
mod page;
mod past;
mod table;
use crate::{
    editor::{self, Draft},
    hud::Hud,
    paint::*,
    progress::{Detail, Progress},
    terminal,
};
use crate::{hud_view::HudView, progress_view::ProgressView};
use blocks::Renderer;
use code::Fence;
use depth::{Aside, Depth};
use marks::inline;
use page::Part;
pub use page::{below, fit, keep_rows, keep_text, open, stale};
pub use past::retold;
use std::{
    collections::HashSet,
    io::{self, Write},
    time::{Duration, Instant},
};

/// Words of one line with their styles.
type Runs = Vec<(String, String)>;
fn run(runs: &mut Runs, color: &str, text: &str) {
    match runs.last_mut() {
        _ if text.is_empty() => (),
        Some((last, words)) if last == color => words.push_str(text),
        _ => runs.push((color.into(), text.into())),
    }
}
/// Breaks text into lines. A word may have several styles and stays in one piece.
struct Lines {
    lines: Vec<Runs>,
    runs: Runs,
    used: usize,
    word: Runs,
    wide: usize,
    limit: usize,
}
impl Lines {
    fn new(limit: usize) -> Self {
        Self {
            lines: vec![],
            runs: vec![],
            used: 0,
            word: vec![],
            wide: 0,
            limit: limit.max(2),
        }
    }
    fn wrap(&mut self) {
        self.lines.push(std::mem::take(&mut self.runs));
        self.used = 0
    }
    fn place(&mut self) {
        let wide = std::mem::take(&mut self.wide);
        if self.used > 0 && self.used + wide > self.limit && wide <= self.limit {
            self.wrap()
        }
        let whole = self.used + wide <= self.limit;
        for (color, text) in std::mem::take(&mut self.word) {
            if whole {
                run(&mut self.runs, &color, &text);
                continue;
            }
            for (unit, n) in units(&text) {
                if self.used > 0 && self.used + n > self.limit {
                    self.wrap()
                }
                run(&mut self.runs, &color, unit);
                self.used += n
            }
        }
        if whole {
            self.used += wide
        }
    }
    fn end(&mut self) {
        self.place();
        self.wrap()
    }
    fn add(&mut self, color: &str, text: &str) {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.end()
            }
            for part in line.split_inclusive(' ') {
                let word = part.strip_suffix(' ').unwrap_or(part);
                run(&mut self.word, color, word);
                self.wide += width(word);
                if word.len() < part.len() {
                    self.place();
                    // The space at the edge is the break itself.
                    if self.used < self.limit {
                        run(&mut self.runs, color, " ");
                        self.used += 1
                    }
                }
            }
        }
    }
    fn finish(mut self) -> Vec<String> {
        self.end();
        let paint = |runs: &Runs| runs.iter().map(|(color, s)| style(color, s)).collect();
        self.lines.iter().map(paint).collect()
    }
}
#[derive(Default, Clone)]
struct Markdown {
    fence: Option<Fence>,
    /// Where the words of the last item stand in the source and on the screen.
    list: Option<(usize, usize)>,
}
impl Markdown {
    fn line(&mut self, s: &str, w: usize) -> Vec<String> {
        let expanded;
        let s = if s.contains('\t') {
            expanded = s.replace('\t', "    ");
            &expanded
        } else {
            s
        };
        if let Some(fence) = &self.fence {
            if fence.closed_by(s) {
                self.fence = None;
                return vec![format!("  {}", style(EDGE, "╰────────────────"))];
            }
            let mut out = Lines::new(w.saturating_sub(6));
            fence.paint(s, &mut out);
            let edge = format!("  {}  ", style(EDGE, "│"));
            return out.finish().iter().map(|l| format!("{edge}{l}")).collect();
        }
        if let Some((fence, name)) = Fence::open(s) {
            self.fence = Some(fence);
            let name = style(SKY, if name.is_empty() { "kod" } else { name });
            return vec![format!("  {} {name}", style(EDGE, "╭─"))];
        }
        self.prose(s, w)
    }
    /// A paragraph, an item, a heading or a quote. It has several lines when a
    /// mark goes on over their ends.
    fn prose(&mut self, s: &str, w: usize) -> Vec<String> {
        let (deep, s) = marks::quoted(s);
        let (bars, base) = match deep {
            0 => ("  ".into(), BODY),
            _ => (format!("  {}  ", style(LILAC, "▏".repeat(deep))), DIM),
        };
        // Nested items keep a readable width in a narrow window.
        let most = 12.min(w / 4);
        let blank = s.len() - s.trim_start().len();
        let (indent, sign, color, words) = if marks::ruled(s) {
            return vec![format!(
                "{bars}{}",
                rule(w.saturating_sub(1 + width(&bars)))
            )];
        } else if let Some(words) = marks::heading(s) {
            (0, "◆ ", SKY, words)
        } else if let Some((deep, sign, words)) = marks::item(s) {
            let deep = deep.min(most);
            let source = blank + width(sign.trim_end()) + 1;
            self.list = Some((source, deep + width(sign) + 1));
            (deep, sign, MINT, words)
        } else {
            if blank == 0 && !s.is_empty() {
                self.list = None
            }
            let deep = match self.list {
                Some((from, to)) if blank >= from => blank - from + to,
                _ => blank,
            };
            (deep.min(most), "", BODY, s.trim_start())
        };
        let mut first = format!("{bars}{}", " ".repeat(indent));
        let mut rest = first.clone();
        if !sign.is_empty() {
            let shown = sign.trim_end();
            let wide = width(sign) + 1;
            first.push_str(&style(color, shown));
            first.push_str(&" ".repeat(wide - width(shown)));
            rest.push_str(&" ".repeat(wide))
        }
        let mut out = Lines::new(w.saturating_sub(1 + width(&rest)));
        inline(words, if color == SKY { SKY } else { base }, &mut out);
        let lines = out.finish().into_iter().enumerate();
        lines
            .map(|(i, l)| format!("{}{l}", if i == 0 { &first } else { &rest }))
            .collect()
    }
    /// Whether a mark of this line can be closed in the next one.
    fn goes_on(&self, s: &str) -> bool {
        self.fence.is_none()
            && Fence::open(s).is_none()
            && marks::heading(s).is_none()
            && !marks::ruled(s)
            && marks::unclosed(s).is_some()
    }
}
/// The words of a line that belongs to the paragraph before it.
fn continued<'a>(before: &str, s: &'a str) -> Option<&'a str> {
    let ((quote, _), (bars, words)) = (marks::quoted(before), marks::quoted(s));
    let own = words.trim().is_empty()
        || Fence::open(words).is_some()
        || marks::heading(words).is_some()
        || marks::item(words).is_some()
        || marks::ruled(words);
    (quote == bars && !own).then(|| words.trim_start())
}

fn speaker(tag: &str, color: &str, name: &str, w: usize) -> String {
    let title = if name.is_empty() {
        format!(" {} ", style(color, tag))
    } else {
        format!(" {} {} ", style(color, tag), style(BOLD, name))
    };
    let remaining = w.saturating_sub(width(&title));
    format!("{title}{}", rule(remaining))
}
pub fn user(text: &str) {
    page::write(Part::User(text.into()))
}
fn label(name: &str) {
    page::write(Part::Label(name.into()))
}
fn answer_line(line: &str) -> String {
    format!("{}{line}", style(LILAC, "│"))
}
pub(crate) fn reader_rows(user: bool, text: &str, w: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut md = Renderer::default();
    for line in text.lines() {
        if user {
            let mut out = Lines::new(w.saturating_sub(3));
            out.add(BODY, &line.replace('\t', "    "));
            rows.extend(
                out.finish()
                    .into_iter()
                    .map(|s| format!("{} {}", style(MINT, "┃"), style(TYPED, s))),
            );
        } else {
            rows.extend(md.line(line, w).iter().map(|s| answer_line(s)));
        }
    }
    rows.extend(md.end(w).iter().map(|s| answer_line(s)));
    rows
}
pub fn history(messages: &[(bool, String)], name: &str) {
    for (you, text) in messages {
        if *you {
            user(text);
            continue;
        }
        label(name);
        page::write(Part::Answer(text.lines().map(String::from).collect()))
    }
    page::complete()
}
/// A line that the user types below the chat, where the terminal itself shows it behind
/// the prompt. Nothing comes at the end of the input.
pub fn typed(prompt: &str) -> Result<Option<String>, String> {
    let told = |e: io::Error| e.to_string();
    print!("{prompt}");
    io::stdout().flush().map_err(told)?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line).map_err(told)? == 0 {
        if !prompt.is_empty() {
            println!();
            keep_text(prompt)
        }
        return Ok(None);
    }
    keep_text(&format!("{prompt}{}", line.trim_end_matches(['\r', '\n'])));
    Ok(Some(line))
}
/// The row of a plan that is being worked on.
fn current(plan: &[String]) -> &str {
    let now = plan.iter().find(|s| s.starts_with("Sürüyor"));
    now.or(plan.last()).map_or("", String::as_str)
}
pub fn warning(message: &str) {
    print(&[format!(
        "  {}  {}",
        style(ROSE, "!"),
        style(GOLD, crate::model::clean(message))
    )])
}

/// The keys are read here, or wait for whoever reads next. Without it Ctrl+C ends the program.
pub struct Input {
    _guard: terminal::Guard,
}
impl Input {
    pub fn open() -> Option<Self> {
        let guard = terminal::Guard::streaming().ok()?;
        let _ = io::stdout().write_all(b"\x1b[?2004h");
        Some(Self { _guard: guard })
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        let _ = io::stdout()
            .write_all(b"\x1b[?2004l")
            .and_then(|_| io::stdout().flush());
    }
}
pub struct Reply<'a> {
    pub excerpt: String,
    pub monitor: Option<&'a huddlemux_core::remote::live::Monitor>,
    pub hud: &'a mut Hud,
    screen: Block,
    rich: bool,
    partial: String,
    md: Renderer,
    since: Instant,
    painted: Option<Instant>,
    blank: bool,
    input: Option<Input>,
    pub draft: Draft,
    pub cancelled: bool,
    batch: String,
    provider: String,
    started: bool,
    w: usize,
    depth: Depth,
    /// What the running commands are, by the names of their steps.
    asked: Vec<(String, String)>,
    /// The steps that were turned down without a card, as far as the user knows of them.
    refused: HashSet<String>,
    /// The command that the user ends, until the assistant is asked to.
    end: Option<String>,
    /// Questions that the assistant has asked without waiting.
    open: Vec<huddlemux_core::stream::Question>,
}
/// More commands do not run at once.
const ASKED: usize = 64;
impl<'a> Reply<'a> {
    pub fn start(hud: &'a mut Hud, rich: bool, provider: String) -> Self {
        // What the last answer left running still belongs to the chat.
        let mut crew = std::mem::take(&mut hud.progress.agents);
        crew.move_on();
        hud.progress = Progress::new(hud.progress.level);
        hud.progress.agents = crew;
        let mut reply = Self {
            hud,
            monitor: None,
            excerpt: String::new(),
            screen: Block::default(),
            rich,
            partial: String::new(),
            md: Renderer::default(),
            since: Instant::now(),
            painted: None,
            blank: false,
            input: None,
            draft: Draft::default(),
            cancelled: false,
            batch: String::new(),
            provider,
            started: false,
            w: if rich { cols() } else { 80 },
            depth: Depth::default(),
            asked: Vec::new(),
            refused: HashSet::new(),
            end: None,
            open: Vec::new(),
        };
        reply.refresh();
        reply
    }
    /// Words of the user that go to the assistant at once, or as the next message.
    fn say(&mut self, words: String) {
        if !self.draft.direct(&words) {
            let before = self.draft.answer.take();
            let all = before.into_iter().chain([words]).collect::<Vec<_>>();
            self.draft.answer = Some(all.join("\n\n"))
        }
    }
    /// Codex has asked something and works on, so the answer goes into the running one. Other
    /// assistants end their answer with such questions, and hear of it with the next message.
    fn open_question(&mut self, list: Vec<huddlemux_core::stream::Question>) {
        self.open = list;
        if self.draft.codex {
            self.answer_open(true)
        }
    }
    /// Asks what the assistant has asked without waiting.
    pub fn answer_open(&mut self, busy: bool) {
        use huddlemux_core::stream::{Answer, Ask};
        let list = std::mem::take(&mut self.open);
        if list.is_empty() || !self.pause_for_approval() {
            return;
        }
        let ask = Ask::with_questions("Soru", list);
        let said = crate::question::ask(&ask, &mut || true);
        if let Answer::Choices(rows) = &said.answer {
            self.say(ask.told(rows, busy))
        }
    }
    pub fn pause_for_approval(&mut self) -> bool {
        self.pause();
        !self.cancelled && !self.draft.in_paste()
    }
    fn pause(&mut self) {
        // What led to the question stands above it.
        self.rest();
        self.poll();
        self.close()
    }
    /// Leaves the keys to another reader.
    fn close(&mut self) {
        self.flush();
        self.screen.clear();
        self.input = None;
        self.painted = None;
    }
    fn poll(&mut self) {
        let crew = self.hud.progress.agents.rows.len();
        let draft = &mut self.draft;
        draft.beside = crew + self.hud.left.rows().len();
        draft.first = crate::shells_view::first(crew);
        draft.selection = draft.selection.min(draft.beside);
        draft.panel &= draft.beside > 0;
        if self.input.is_some() && !draft.poll() {
            self.cancelled = true
        }
        if std::mem::take(&mut draft.ends) {
            let chosen = crate::shells_view::at(crew, &self.hud.left, draft.selection);
            if let Some(id) = chosen.filter(|c| c.ends).map(|c| c.id.clone()) {
                self.hud.left.end(&id);
                self.end = Some(id)
            }
        }
    }
    /// The command itself, for this terminal only. The name of a step can also go elsewhere.
    fn runs(&mut self, step: &huddlemux_core::stream::Tool) {
        if !matches!(step.label(), "Bash" | "PowerShell" | "Komut") || step.input.trim().is_empty()
        {
            return;
        }
        let active = &self.hud.progress.active;
        self.asked
            .retain(|(id, _)| *id != step.id && active.contains_key(id));
        if self.asked.len() < ASKED {
            let title = huddlemux_core::chores::title(&step.input);
            self.asked.push((step.id.clone(), title))
        }
    }
    /// Nobody was asked about this step, so the user has to read why it was not done and what
    /// helps. A step is told several times. True when this is news.
    fn turned_down(&mut self, step: &huddlemux_core::stream::Tool) -> bool {
        let why = step.reason.trim();
        !why.is_empty() && self.refused.insert(format!("{}\n{why}", step.id))
    }
    /// Whether the thoughts and the steps are written between the words of the answer.
    fn deep(&self) -> bool {
        self.rich && self.hud.progress.level == Detail::Full
    }
    /// Every piece of a thought has to be seen, because only the end of it is kept.
    fn think(&mut self) {
        if self.deep() {
            let p = &self.hud.progress;
            self.depth.think(&p.summary, p.summary_cut);
            self.tell()
        }
    }
    /// The answer goes on, so what was said before it is complete.
    fn rest(&mut self) {
        if self.deep() {
            self.think();
            self.depth.end();
            self.tell()
        }
    }
    fn tell(&mut self) {
        for aside in self.depth.take() {
            self.aside(aside)
        }
    }
    /// Ends the answer so far, with one empty line below it, and writes this after it.
    fn aside(&mut self, aside: Aside) {
        if !self.started {
            self.begin();
            self.blank = true
        }
        if !self.partial.is_empty() {
            self.commit()
        }
        self.commit();
        let tail = self.md.end(self.w);
        self.enqueue(tail);
        self.md = Renderer::default();
        self.enqueue(aside.rows(self.w));
        page::aside(aside);
        self.blank = true
    }
    pub fn refresh(&mut self) {
        self.think();
        if let Some(m) = self.monitor {
            m.metrics(self.hud)
        }
        if !self.rich && crate::jobs::cancelled() {
            self.cancelled = true;
            return;
        }
        if !self.rich
            || self
                .painted
                .is_some_and(|t| t.elapsed() < Duration::from_millis(40))
        {
            return;
        }
        if self.input.is_none() {
            self.input = Input::open()
        }
        self.poll();
        self.flush();
        if page::stale()
            && let Some(md) = page::again(&mut self.screen)
            && self.started
        {
            self.md = md
        }
        let (cols, rows) = terminal::size();
        let (w, h) = (cols.saturating_sub(1).max(1), rows.saturating_sub(1).max(1));
        self.w = w;
        let mut live = Vec::new();
        for line in self.md.preview(&self.partial, w, h) {
            live.push(answer_line(&line))
        }
        let p = &self.hud.progress;
        let elapsed = self.since.elapsed();
        let counts = if p.level != Detail::Low && p.tools > 0 {
            format!(" · {}", p.counts())
        } else {
            String::new()
        };
        let mark = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
            [(elapsed.as_millis() / 120 % 10) as usize];
        let detail = if w > 78 {
            format!("  ·  {}  ·  Ctrl+C durdur", p.level.name())
        } else {
            String::new()
        };
        let status = format!(
            " {}  {}{}",
            style(LILAC, mark),
            style(BOLD, &p.phase),
            style(
                DIM,
                format!("  ·  {} sn{counts}{detail}", elapsed.as_secs())
            )
        );
        let (compose, y, x) = self.draft.lines(w, h);
        let (mut compose, y) = editor::airy(compose, y, h);
        // The status and the box below it each stand apart.
        let gap = usize::from(h >= editor::AIR);
        let mut info = self.hud.chat_rows(w, h);
        if h < info.len() + compose.len() + 8 {
            info.clear()
        }
        let free = h.saturating_sub(compose.len() + info.len() + 3 + 2 * gap);
        let budget = free.saturating_sub(2);
        let mut progress = if self.draft.folded {
            vec![]
        } else if self.deep() {
            // The rest of it has been written above.
            let mut rows = crate::progress_view::running(p, w, 2, |id| !self.depth.runs(id), &[]);
            rows.extend(self.depth.live(w));
            rows
        } else {
            p.rows_of(w, false, &self.asked)
        };
        let agents = &p.agents.rows;
        let left = &self.hud.left;
        if self.draft.panel {
            let place = self.draft.selection;
            progress =
                crate::shells_view::panel(agents, left, (w, budget), place, self.draft.details)
        } else {
            let beside = crate::shells_view::beside(agents, left, w);
            let n = budget
                .saturating_sub(usize::from(!beside.is_empty()))
                .min(if h < 23 { 3 } else { 7 });
            if progress.len() > n {
                progress.drain(..progress.len() - n);
            }
            if !beside.is_empty() && budget > 0 {
                progress.push(beside)
            }
        }
        let skip = live
            .len()
            .saturating_sub(free.saturating_sub(progress.len()));
        live.drain(..skip);
        live.resize(live.len() + gap, String::new());
        live.push(clip(&status, w));
        live.extend(progress);
        live.resize(live.len() + gap, String::new());
        live.push(editor::border(w, true));
        let cursor = live.len() + y;
        live.append(&mut compose);
        live.push(rule(w));

        live.extend(info);
        let _ = self.screen.draw(live, cursor, x, true);
        self.painted = Some(Instant::now());
    }
    fn begin(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.screen.clear();
        self.painted = None;
        label(&format!(
            "{}  ·  {}  ·  {}",
            self.provider, self.hud.model, self.hud.effort
        ));
    }
    pub fn push(&mut self, s: &str) {
        let s = safe(s);
        if self.rich && self.excerpt.len() < 8192 {
            let mut end = (8192 - self.excerpt.len()).min(s.len());
            while !s.is_char_boundary(end) {
                end -= 1
            }
            self.excerpt.push_str(&s[..end]);
        }
        if !self.rich {
            let mut stdout = io::stdout().lock();
            let _ = stdout.write_all(s.as_bytes()).and_then(|_| stdout.flush());
            return;
        }
        if !s.trim().is_empty() {
            self.rest();
            self.begin()
        }
        if !self.started {
            return;
        }
        if self.hud.progress.phase != "Yanıt yazılıyor" {
            self.hud.progress.phase = "Yanıt yazılıyor".into()
        }
        for part in s.split_inclusive('\n') {
            self.partial.push_str(part.trim_end_matches('\n'));
            if part.ends_with('\n') || self.partial.len() > 8192 {
                self.commit()
            }
        }
        self.refresh();
    }
    /// Its last line has no end yet, and would be gone for as long as a question stands there.
    fn said(&mut self) {
        if self.rich && !self.partial.is_empty() {
            self.commit()
        }
    }
    fn commit(&mut self) {
        if self.partial.is_empty() && self.blank && !self.md.in_code() {
            return;
        }
        self.blank = self.partial.is_empty();
        page::answer(&self.partial);
        let lines = self.md.line(&self.partial, self.w);
        self.partial.clear();
        self.enqueue(lines)
    }
    fn enqueue(&mut self, lines: Vec<String>) {
        if !lines.is_empty() {
            page::laid(self.w)
        }
        for line in lines {
            let line = answer_line(&line);
            self.batch.push_str(&clip(&line, self.w));
            self.batch.push('\n');
        }
        if self.batch.len() >= 32 * 1024 {
            self.flush()
        }
    }
    fn flush(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        self.screen.clear();
        let mut out = io::stdout().lock();
        let _ = out
            .write_all(self.batch.as_bytes())
            .and_then(|_| out.flush());
        self.batch.clear()
    }
    pub fn finish(mut self) -> Draft {
        if self.deep() {
            self.think();
            self.depth.finish();
            self.tell()
        }
        self.said();
        let tail = self.md.end(self.w);
        self.enqueue(tail);
        page::complete();
        // The last look at the keys can find the beginning of a paste as well.
        self.poll();
        while self.input.is_some() && self.draft.arriving() {
            std::thread::sleep(Duration::from_millis(2));
            self.poll()
        }
        self.close();
        let p = &mut self.hud.progress;
        p.elapsed = Some(self.since.elapsed().as_secs());
        if !self.rich {
            let _ = crate::output("");
        } else if !self.cancelled
            && p.level != Detail::Low
            && (p.tools > 0 || !p.summary.is_empty())
        {
            // At the highest level all of it stands above already.
            let told = p.level == Detail::Full;
            let expanded = !told && p.level >= Detail::High && terminal::size().1 >= 26;
            let mut rows = if expanded {
                p.rows(self.w, false)
            } else {
                Vec::new()
            };
            let count = if p.tools > 0 {
                format!("{}  ·  ", p.counts())
            } else {
                String::new()
            };
            let summary = if !told && !expanded && !p.summary.is_empty() {
                // One line, whatever the summary is made of.
                format!("  ·  {}", crate::model::clean(&p.summary))
            } else {
                String::new()
            };
            rows.insert(0, String::new());
            rows.push(style(
                DIM,
                format!(
                    "  ╰  {count}{} sn  ·  /activity{summary}",
                    self.since.elapsed().as_secs()
                ),
            ));
            print(&rows);
        }
        self.draft
    }
}

impl huddlemux_core::stream::Sink for Reply<'_> {
    fn steering(&mut self, state: huddlemux_core::stream::Steering) {
        // Claude Code takes directions as well, but not from the terminal.
        if !self.draft.codex {
            return;
        }
        self.draft.steering(state);
        if state == huddlemux_core::stream::Steering::Unconfirmed {
            self.hud.notice = "Yönlendirme doğrulanamadı. Taslağı kontrol et.".into();
        }
    }
    fn take_direction(&mut self) -> Option<String> {
        self.draft.take_direction()
    }
    fn take_end(&mut self) -> Option<String> {
        self.end.take()
    }
    fn session(&mut self, c: &huddlemux_core::chat::Chat) {
        if let Some(m) = self.monitor {
            m.identify(c)
        }
    }
    fn state(&mut self) -> &mut Hud {
        self.hud
    }
    fn push(&mut self, s: &str) {
        if let Some(m) = self.monitor {
            m.push(s)
        }
        self.push(s)
    }
    fn refresh(&mut self) {
        self.refresh()
    }
    fn cancelled(&self) -> bool {
        self.cancelled
    }
    fn approve(&mut self, action: &str, detail: &str) -> bool {
        self.pause_for_approval() && crate::approval::ask(action, detail)
    }
    fn questions(&self) -> bool {
        self.rich && crate::question::possible()
    }
    /// A question has no end but the answer of the user, or that of the turn.
    fn ask(
        &mut self,
        ask: &huddlemux_core::stream::Ask,
        alive: &mut dyn FnMut() -> bool,
    ) -> huddlemux_core::stream::Answer {
        use huddlemux_core::stream::Answer;
        // The assistant waits for this itself, so what it said before is complete.
        if !ask.permission() {
            self.said()
        }
        if ask.permission() || ask.plan {
            let yes = match ask.plan {
                true => self.pause_for_approval() && crate::approval::plan(&ask.detail),
                false if ask.by.is_empty() => self.approve_while(&ask.action, &ask.detail, alive),
                false => {
                    // What it wants comes first, for a narrow window cuts the end off.
                    let action = format!("{} · {}", ask.action, ask.by);
                    self.approve_while(&action, &ask.detail, alive)
                }
            };
            return if yes { Answer::Allow } else { Answer::Deny };
        }
        if !self.pause_for_approval() {
            return Answer::Deny;
        }
        let said = crate::question::ask(ask, alive);
        if let Some(words) = said.beside {
            self.say(words)
        }
        said.answer
    }
    fn event(&mut self, e: huddlemux_core::stream::Event) {
        use huddlemux_core::stream::{Event, needed};
        if let Some(m) = self.monitor {
            m.event(&e)
        }
        match e {
            Event::Limits(cards) => self.hud.limits = cards,
            Event::Agents(agents) => {
                if let Some(m) = self.monitor {
                    m.agents(&agents)
                }
            }
            Event::Plan(items) => {
                let current = current(&items);
                self.hud.progress.note(current);
                if self.deep() {
                    self.think();
                    self.depth.plan(current);
                    self.tell()
                }
                self.refresh()
            }
            Event::Tool(step) if self.deep() => {
                self.think();
                self.depth.step(&step);
                self.tell();
                self.refresh()
            }
            Event::Tool(step) => {
                self.runs(&step);
                if !self.turned_down(&step) {
                    return;
                }
                if self.rich {
                    self.aside(Aside::refusal(&step.reason));
                    self.refresh()
                } else {
                    eprintln!("{}", crate::model::clean(&step.reason))
                }
            }
            Event::Standing(list) if self.questions() => self.open_question(list),
            Event::Chores(rows) => {
                self.hud.left.tell(&rows);
                self.refresh()
            }
            Event::Remark(text) if self.deep() => {
                self.think();
                self.depth.remark(&text);
                self.tell()
            }
            Event::Remark(text) if needed(&text) => {
                if self.rich {
                    self.aside(Aside::remark(&text));
                    self.refresh()
                } else {
                    eprintln!("\n{text}")
                }
            }
            Event::History(user, s) => {
                self.push(&format!("{} · {s}\n", if user { "Sen" } else { "Ajan" }))
            }
            Event::Notice(n) | Event::Stop(n) if n != "Tamamlandı" => {
                self.push(&format!("\n{n}\n"))
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::stream::{Event, Sink, Tool};
    #[test]
    fn a_command_is_shown_by_its_own_words_and_ended_from_the_panel() {
        let chat = crate::chat::Chat::new(crate::model::Provider::Codex, None).unwrap();
        let mut hud = Hud::new(&chat, &Default::default());
        let mut reply = Reply::start(&mut hud, false, "Codex".into());
        let step = |id: &str, kind: &str, input: &str| {
            Event::Tool(Tool {
                id: id.into(),
                kind: kind.into(),
                input: input.into(),
                ..Default::default()
            })
        };
        reply.event(step("a", "commandExecution", "set -e\nnpm run dev"));
        reply.event(step("b", "Read", "/yol/gizli.txt"));
        assert_eq!(reply.asked, [("a".to_owned(), "npm run dev".to_owned())]);
        let chore = |id: &str, ends| huddlemux_core::chores::Chore {
            ends,
            ..huddlemux_core::chores::Chore::new(id, id)
        };
        reply.event(Event::Chores(vec![chore("a", true), chore("c", false)]));
        assert_eq!(reply.hud.left.rows().len(), 2);
        for (place, ended) in [(0, None), (2, None), (1, Some("a"))] {
            (reply.draft.panel, reply.draft.ends) = (true, true);
            reply.draft.selection = place;
            reply.poll();
            assert_eq!(reply.take_end().as_deref(), ended, "{place}");
            assert_eq!(reply.take_end(), None, "it is asked for once")
        }
        assert!(reply.hud.left.ends("a") && !reply.hud.left.ends("c"));
        // The panel closes when nothing is left to be shown.
        reply.event(Event::Chores(Vec::new()));
        reply.poll();
        assert!(!reply.draft.panel && reply.draft.selection == 0);
    }
    #[test]
    fn a_step_that_nobody_was_asked_about_says_why_once() {
        let chat = crate::chat::Chat::new(crate::model::Provider::Claude, None).unwrap();
        let mut hud = Hud::new(&chat, &Default::default());
        let mut reply = Reply::start(&mut hud, false, "Claude".into());
        let step = |id: &str, reason: &str| Tool {
            id: id.into(),
            reason: reason.into(),
            ..Default::default()
        };
        assert!(!reply.turned_down(&step("a", "")));
        assert!(reply.turned_down(&step("a", "Uzun")));
        assert!(!reply.turned_down(&step("a", "Uzun")) && reply.turned_down(&step("b", "Uzun")));
    }
    #[test]
    fn a_sub_agent_that_still_works_comes_along_to_the_next_answer() {
        let chat = crate::chat::Chat::new(crate::model::Provider::Claude, None).unwrap();
        let mut hud = Hud::new(&chat, &Default::default());
        for id in ["a", "b"] {
            let line = format!(
                r#"{{"type":"system","subtype":"task_started","task_id":"{id}","tool_use_id":"u{id}","task_type":"local_agent","description":"Ajan"}}"#
            );
            let line = crate::json::parse(line.as_bytes()).unwrap();
            hud.progress.agents.claude(&line)
        }
        let end = r#"{"type":"system","subtype":"task_notification","task_id":"a","tool_use_id":"ua","status":"completed"}"#;
        let end = crate::json::parse(end.as_bytes()).unwrap();
        hud.progress.agents.claude(&end);
        let reply = Reply::start(&mut hud, false, "Claude".into());
        let crew = &reply.hud.progress.agents;
        assert!(crew.running() && crew.rows.len() == 1, "{:?}", crew.rows);
    }
    #[test]
    fn fenced_blocks_and_markdown_keep_text() {
        let mut md = Markdown::default();
        assert_eq!(md.line("## **Örnek**", 40)[0].trim(), "◆  Örnek");
        assert!(md.line("```rust", 60)[0].contains("rust"));
        assert!(md.line("fn main() { let x = 3; }", 60)[0].contains("fn main()"));
        md.line("```", 60);
        assert_eq!(
            md.line("- `Türkçe` **metin**", 60)[0].trim(),
            "•  Türkçe metin"
        );
        assert!(
            md.line("界".repeat(30).as_str(), 22)
                .iter()
                .all(|l| width(l) <= 22)
        )
    }
    #[test]
    fn wrapped_words_keep_every_letter_and_their_style() {
        let text =
            "Bir **kalın `kod()`**, *eğik\nsöz*. 界界 [ad](https://ornek.dev/uzun_yol) ~~son~~!";
        let flat = |limit: usize| {
            let mut out = Lines::new(limit);
            inline(text, BODY, &mut out);
            out.end();
            for line in &out.lines {
                let wide: usize = line.iter().map(|(_, s)| width(s)).sum();
                assert!(wide <= limit, "{limit} {line:?}")
            }
            let runs = out.lines.into_iter().flatten();
            runs.flat_map(|(color, s)| {
                let letters: Vec<_> = s.chars().filter(|c| *c != ' ').collect();
                letters.into_iter().map(move |c| (c, color.clone()))
            })
            .collect::<Vec<_>>()
        };
        let wide = flat(500);
        assert!((2..90).all(|limit| flat(limit) == wide));
        // The comma does not leave the word it stands behind.
        let mut out = Lines::new(8);
        inline("bir **kalın**, son", BODY, &mut out);
        assert_eq!(out.finish(), ["bir ", "kalın, ", "son"]);
    }
    #[test]
    fn lists_stand_under_each_other() {
        let mut md = Markdown::default();
        let rows: Vec<_> = [
            "- a",
            "  - b",
            "    devam",
            "12. c",
            "    devam",
            "son",
            "---",
        ]
        .iter()
        .flat_map(|s| md.line(s, 30))
        .collect();
        assert_eq!(
            rows[..6],
            [
                "  •  a",
                "    •  b",
                "       devam",
                "  12. c",
                "      devam",
                "  son"
            ]
        );
        assert_eq!(rows[6].trim(), "─".repeat(27));
        let deep = md.line(&format!("      - {}", "uzun söz ".repeat(9)), 30);
        assert!(deep.len() > 1 && deep.iter().all(|l| width(l) < 30));
        assert!(deep[1].starts_with("           uzun"), "{deep:?}");
    }
    #[test]
    fn only_codex_is_steered_from_the_terminal() {
        use huddlemux_core::{chat::Chat, connection::Connection, stream::*};
        for connection in [Connection::Codex, Connection::Claude] {
            let chat = Chat::at(connection, "/".into(), None).unwrap();
            let mut hud = Hud::new(&chat, &Default::default());
            let mut reply = Reply::start(&mut hud, false, chat.provider_name());
            reply.draft.codex = connection == Connection::Codex;
            reply.steering(Steering::Unconfirmed);
            assert_eq!(reply.draft.uncertain(), reply.draft.codex);
            assert_ne!(reply.hud.notice.is_empty(), reply.draft.codex);
        }
    }
}
