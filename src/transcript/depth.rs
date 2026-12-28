//! What the highest level writes between the words of an answer: the thoughts, the
//! remarks, and each step with all that was asked and the end of what came back. The
//! texts come from others and are shown on this terminal only. None of them may move
//! its cursor.
use super::{Lines, marks::inline};
use crate::paint::*;
use huddlemux_core::{
    git::status::LONG, model::clean, remote::bridge::story::COUNT, stream::Tool, time,
};
use std::{collections::HashSet, time::Instant};

/// Lines of an output or of a change. More would push the conversation out of sight.
const MOST: usize = 60;
/// More steps than any real turn has.
const STEPS: usize = 4096;
/// So long a thought is written before it ends.
const THOUGHT: usize = 64 * 1024;
/// Live rows of a thought, and of the steps that run.
const SAID: usize = 5;
const RUNS: usize = 3;

/// Text that does not depend on the width of the window.
struct Line {
    /// Its colour and itself. It stands before the first row, inside the indent.
    sign: Option<(&'static str, &'static str)>,
    indent: usize,
    runs: Vec<(&'static str, String)>,
    /// The signs of Markdown in it count.
    marks: bool,
}
pub(super) struct Aside(Vec<Line>);

fn untabbed(text: &str) -> String {
    safe(text).replace('\t', "    ")
}
impl Aside {
    fn words(sign: (&'static str, &'static str), color: &'static str, text: &str) -> Self {
        let lines = untabbed(text.trim());
        let lines = lines.split('\n').enumerate().map(|(i, line)| Line {
            sign: (i == 0).then_some(sign),
            indent: 4,
            runs: vec![(color, line.into())],
            marks: true,
        });
        Self(lines.collect())
    }
    pub(super) fn thought(text: &str) -> Self {
        Self::words((DIM, "∴"), DIM, text)
    }
    pub(super) fn remark(text: &str) -> Self {
        Self::words((SKY, "›"), BODY, text)
    }
    /// Why a step was turned down without asking the user.
    pub(super) fn refusal(why: &str) -> Self {
        Self::words((ROSE, "!"), GOLD, why)
    }
    /// A step that is over, or of which nothing more was heard. `ms` is how long it took.
    pub(super) fn step(t: &Tool, ms: Option<u64>) -> Self {
        let end = End::of(&t.status);
        let failed = !matches!(end, End::Well);
        let (sign, name, fact) = if failed {
            ((ROSE, "×"), ROSE, ROSE)
        } else {
            ((MINT, "✓"), BOLD, DIM)
        };
        let mut facts = String::new();
        if let Some(ms) = ms {
            facts = match ms {
                ..1000 => format!("  ·  {ms} ms"),
                _ => format!("  ·  {}", time::elapsed(ms / 1000)),
            }
        }
        match (end, t.exit) {
            (End::Failed, Some(code)) => facts.push_str(&format!("  ·  çıkış {code}")),
            _ if !failed => {}
            _ => facts.push_str(&format!("  ·  {}", end.word())),
        }
        let mut lines = vec![Line {
            sign: Some(sign),
            indent: 4,
            runs: vec![(name, t.label().into()), (fact, facts)],
            marks: false,
        }];
        let mut add = |indent: usize, color: &'static str, text: String| {
            lines.push(Line {
                sign: None,
                indent,
                runs: vec![(color, text)],
                marks: false,
            })
        };
        let input = untabbed(t.input.trim());
        for line in input.lines() {
            add(4, CODE, line.into())
        }
        for line in untabbed(t.reason.trim()).lines() {
            add(4, GOLD, line.into())
        }
        for (color, line) in changed(&untabbed(&t.patch), &input) {
            add(6, color, line)
        }
        for line in returned(&untabbed(&t.output)) {
            add(6, DIM, line)
        }
        Self(lines)
    }
    /// The rows for a window of this width, and an empty one below them.
    pub(super) fn rows(&self, w: usize) -> Vec<String> {
        let mut out = Vec::new();
        for line in &self.0 {
            let mut text = Lines::new(w.saturating_sub(1 + line.indent));
            for (color, run) in &line.runs {
                if line.marks {
                    inline(run, color, &mut text)
                } else {
                    text.add(color, run)
                }
            }
            for (i, row) in text.finish().into_iter().enumerate() {
                out.push(match line.sign.filter(|_| i == 0) {
                    Some((color, sign)) => {
                        format!(
                            "{}{} {row}",
                            " ".repeat(line.indent - 2),
                            style(color, sign)
                        )
                    }
                    None if row.is_empty() => row,
                    None => format!("{}{row}", " ".repeat(line.indent)),
                })
            }
        }
        out.push(String::new());
        out
    }
}

/// How a step ended. The providers spell it in their own ways.
#[derive(Clone, Copy, PartialEq)]
enum End {
    Well,
    Failed,
    Refused,
    Stopped,
    /// Nobody has said it.
    Open,
}
impl End {
    fn of(status: &str) -> Self {
        match status {
            "completed" | "Tamamlandı" => Self::Well,
            "failed" | "Hata" => Self::Failed,
            "rejected" | "Reddedildi" => Self::Refused,
            "cancelled" | "Durduruldu" => Self::Stopped,
            _ => Self::Open,
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Well => "",
            Self::Failed => "hata",
            Self::Refused => "reddedildi",
            Self::Stopped => "durduruldu",
            Self::Open => "sonucu gelmedi",
        }
    }
}

/// The end of an output, below a line that says how much of it is missing.
fn returned(output: &str) -> Vec<String> {
    let lines: Vec<_> = output.trim_end().lines().collect();
    let left = lines.len().saturating_sub(MOST);
    let mut out = Vec::new();
    if left > 0 {
        // Its beginning may have been gone before, and then nobody knows how long it was.
        out.push(if lines[0].starts_with("… Önceki çıktı") {
            format!("… önceki {left} satırdan fazlası gösterilmedi")
        } else {
            format!("… önceki {left} satır gösterilmedi")
        })
    }
    out.extend(lines[left..].iter().map(|line| line.to_string()));
    out
}
/// Enough of a long text for the live rows, which are drawn many times a second.
fn end(text: &str) -> &str {
    let mut from = text.len().saturating_sub(4096);
    while !text.is_char_boundary(from) {
        from += 1
    }
    &text[from..]
}
/// The lines of a change with their colours, and its files. One alone that `input` names
/// already is not named again.
fn changed(patch: &str, input: &str) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&str, String)> = Vec::new();
    let mut names = 0;
    // Lines of a change that was cut before it came here.
    let (mut missing, mut counted, mut named) = (0, false, false);
    let total = |told: &str| {
        let numbers = told.split(' ').flat_map(str::parse::<usize>);
        numbers.fold(0, usize::saturating_add)
    };
    let asked = input.lines().map(|l| l.split(" → ").next().unwrap_or(l));
    let asked: HashSet<_> = asked.collect();
    let mut lines = patch.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some(file) = line.strip_prefix("diff --git ") {
            let told = |line: &str| line.starts_with(COUNT) || line.starts_with(LONG);
            // Among the lines that name it, as "rename from".
            let title = |l: &&str| !l.starts_with(['@', '+', '-']) && !l.starts_with("diff --git ");
            let told = lines.clone().take_while(title).position(told);
            counted = told.is_some();
            named = counted;
            if let Some(between) = told {
                lines.by_ref().take(between).for_each(drop);
                names += 1;
                let path = file.rsplit_once(" b/").map_or(file, |(_, path)| path);
                out.push((SKY, path.to_owned()));
                continue;
            }
        } else if let Some(told) = line.strip_prefix(COUNT).filter(|_| counted) {
            missing = usize::saturating_add(missing, total(told));
            continue;
        } else if let Some(told) = line.strip_prefix(LONG).filter(|_| counted) {
            let words = format!("{} satır, burada gösterilmeyecek kadar uzun", total(told));
            out.push((DIM, words));
            continue;
        }
        // A line that was taken away can begin like the head of a file.
        let head = line.strip_prefix("--- ").and_then(|old| {
            let new = lines.next_if(|next| next.starts_with("+++ "))?;
            let path = Some(&new[4..]).filter(|new| *new != "/dev/null");
            let path = path.unwrap_or(old);
            let bare = path.strip_prefix("a/").or_else(|| path.strip_prefix("b/"));
            Some(bare.unwrap_or(path))
        });
        // Codex puts the bare path above the lines of a file.
        // It stands there already, from the line above the count.
        if std::mem::take(&mut named) && head.is_some() {
            continue;
        }
        if let Some(path) = head.or_else(|| asked.get(line).copied()) {
            names += 1;
            out.push((SKY, path.to_owned()));
            continue;
        }
        missing -= usize::from(counted && missing > 0 && line.starts_with(['+', '-']));
        let color = match line.as_bytes().first() {
            Some(b'+') => GREEN,
            Some(b'-') => ROSE,
            _ => DIM,
        };
        out.push((color, line.to_owned()))
    }
    if names == 1 && out[0].0 == SKY && input.contains(&out[0].1) {
        out.remove(0);
    }
    let left = out.len().saturating_sub(MOST).saturating_add(missing);
    if left > 0 {
        out.truncate(MOST);
        out.push((DIM, format!("… {left} satır daha var")))
    }
    out
}

/// What a turn has shown so far. Everything is handed over once, in the order in which it
/// ended. Until then it is one of the live rows.
#[derive(Default)]
pub(super) struct Depth {
    /// The thought that goes on, and where it began.
    thought: String,
    start: usize,
    /// How far the thoughts have been read.
    told: usize,
    remark: String,
    /// The last row of the plan.
    plan: String,
    running: Vec<(Tool, Instant)>,
    ended: HashSet<String>,
    ready: Vec<Aside>,
}
impl Depth {
    /// `summary` is the end of what the provider shares of its thinking, after `cut`
    /// bytes that are gone.
    pub(super) fn think(&mut self, summary: &str, cut: usize) {
        let end = cut + summary.len();
        if end == self.told {
            return;
        }
        let told = std::mem::replace(&mut self.told, end);
        let from = |at: usize| summary.get(at.saturating_sub(cut)..).unwrap_or_default();
        // A piece longer than what is kept has lost its front before anybody saw it.
        let gap = if told < cut { "… " } else { "" };
        if self.thought.is_empty() {
            let new = from(told).trim_start();
            if !new.is_empty() {
                self.end();
                (self.start, self.thought) = (told, format!("{gap}{new}"))
            }
        } else if self.start < cut {
            // What is gone cannot be set again, only added to.
            self.thought.push_str(gap);
            self.thought.push_str(from(told))
        } else {
            self.thought = from(self.start).trim_start().into()
        }
        if self.thought.len() > THOUGHT {
            self.end()
        }
    }
    /// A piece of what the assistant says between its steps. An empty one starts the next.
    pub(super) fn remark(&mut self, text: &str) {
        if self.remark.is_empty() || text.is_empty() {
            self.end()
        }
        self.remark.push_str(text)
    }
    /// The row of the plan that is being worked on.
    pub(super) fn plan(&mut self, row: &str) {
        if self.plan != row {
            self.plan = row.into();
            self.remark("");
            self.remark(row);
            self.end()
        }
    }
    /// A step is told several times, each time with what is new about it.
    pub(super) fn step(&mut self, t: &Tool) {
        if self.ended.contains(&t.id) {
            return;
        }
        let known = self.running.iter().position(|(old, _)| old.id == t.id);
        let i = known.unwrap_or(self.running.len());
        if known.is_none() {
            if self.running.len() + self.ended.len() >= STEPS {
                return;
            }
            self.end();
            self.running.push((Tool::default(), Instant::now()))
        }
        let step = &mut self.running[i].0;
        for (old, new) in [
            (&mut step.id, &t.id),
            (&mut step.status, &t.status),
            (&mut step.kind, &t.kind),
            (&mut step.input, &t.input),
            (&mut step.output, &t.output),
            (&mut step.reason, &t.reason),
            (&mut step.patch, &t.patch),
        ] {
            if !new.is_empty() {
                old.clone_from(new)
            }
        }
        step.exit = t.exit.or(step.exit);
        step.duration = t.duration.or(step.duration);
        if End::of(&step.status) != End::Open {
            self.end();
            let (step, since) = self.running.remove(i);
            // One that was not seen running has a length only when it is told.
            let seen = known.map(|_| since.elapsed().as_millis() as u64);
            self.ready.push(Aside::step(&step, step.duration.or(seen)));
            if !step.id.is_empty() {
                self.ended.insert(step.id);
            }
        }
    }
    /// Something else comes now, so the thought or the remark before it is complete.
    pub(super) fn end(&mut self) {
        for (text, aside) in [
            (&mut self.thought, Aside::thought as fn(&str) -> Aside),
            (&mut self.remark, Aside::remark),
        ] {
            if !text.trim().is_empty() {
                self.ready.push(aside(text))
            }
            text.clear()
        }
    }
    /// The turn is over. A step without a result is shown as it is.
    pub(super) fn finish(&mut self) {
        self.end();
        for (step, _) in std::mem::take(&mut self.running) {
            self.ready.push(Aside::step(&step, None))
        }
    }
    pub(super) fn take(&mut self) -> Vec<Aside> {
        std::mem::take(&mut self.ready)
    }
    /// The end of what is being said, and what was asked in the steps that still run.
    pub(super) fn live(&self, w: usize) -> Vec<String> {
        let mut rows = match (end(&self.thought), end(&self.remark)) {
            ("", "") => vec![],
            ("", text) => Aside::remark(text).rows(w),
            (text, _) => Aside::thought(text).rows(w),
        };
        rows.pop();
        rows.drain(..rows.len().saturating_sub(SAID));
        for (step, since) in self.running.iter().rev().take(RUNS).rev() {
            let asked = clean(step.input.lines().next().unwrap_or_default());
            let gap = if asked.is_empty() { "" } else { "  ·  " };
            let time = time::elapsed(since.elapsed().as_secs());
            let row = format!("  › {}  ·  {time}{gap}{asked}", step.label());
            rows.push(style(SKY, clip(&row, w)))
        }
        rows
    }
    /// Whether one of the live rows shows this step.
    pub(super) fn runs(&self, id: &str) -> bool {
        self.running.iter().any(|(step, _)| step.id == id)
    }
}

#[cfg(test)]
mod tests;
