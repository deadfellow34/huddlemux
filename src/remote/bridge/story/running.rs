//! What an answer that runs has done until now, in the order in which it began.
use super::{Room, Steps, body};
use crate::{
    archive::story::Part,
    json::quote,
    model::safe,
    progress::Progress,
    stream::{Tool, detail::head},
};

/// No turn has more of them, and so much of the contents of its steps is kept while it runs.
const ROWS: usize = 4096;
const KEPT: usize = 8 << 20;
/// No remark is so long. One row has to fit into a frame.
const TEXT: usize = 256 * 1024;

/// Thoughts, remarks, steps and the plan of an answer. The window is told only what it does
/// not know yet, and all of it in the order in which it began.
#[derive(Default)]
pub(in crate::remote) struct Kept {
    /// Moves with every change.
    count: u64,
    rows: Vec<Row>,
    /// So long is the answer itself by now.
    said: usize,
    /// So much of the thinking stands in the rows.
    thought: usize,
    /// Earlier summaries may no longer grow across a user message.
    live_boundary: usize,
    /// What comes next is another remark.
    next: bool,
}
struct Row {
    part: Part,
    /// The count when it began, and when it last changed.
    began: u64,
    changed: u64,
    /// So long was the answer when it began.
    after: usize,
    /// Of a thought: where it begins in all of the thinking.
    start: usize,
    /// How long its text was at which count.
    grown: Vec<(u64, usize)>,
}
impl Row {
    fn text(&mut self) -> Option<&mut String> {
        match &mut self.part {
            Part::Thought(text) | Part::Remark(text) => Some(text),
            _ => None,
        }
    }
    /// So much of its text is known to a window that was told everything up to `seen`.
    fn known(&self, seen: u64) -> usize {
        let told = self.grown.iter().rev().find(|(count, _)| *count <= seen);
        told.map_or(0, |(_, length)| *length)
    }
    /// The place at which it is told: a new one when it began, any other when it changed.
    fn turn(&self, seen: u64) -> u64 {
        match self.began > seen {
            true => self.began,
            false => self.changed,
        }
    }
    fn encode(&self, number: usize, seen: u64, steps: Steps) -> String {
        let (mut from, after) = (0, self.after);
        let (name, body) = match &self.part {
            Part::Thought(text) | Part::Remark(text) => {
                from = self.known(seen);
                let name = match self.part {
                    Part::Thought(_) => "thought",
                    _ => "remark",
                };
                (name, quote(text.get(from..).unwrap_or_default()))
            }
            part => body(part, steps.room()),
        };
        format!(
            r#"{{"user":false,"at":null,"n":{number},"after":{after},"from":{from},"{name}":{body}}}"#
        )
    }
}
impl Kept {
    /// Index of the first row that can follow a live user message.
    pub(in crate::remote) fn live_message(&mut self) -> usize {
        self.next = true;
        self.live_boundary = self.rows.len();
        self.live_boundary
    }
    /// So long is the answer now. A thought that comes after more of it is another one.
    pub(in crate::remote) fn said(&mut self, length: usize) {
        self.said = length
    }
    fn begin(&mut self, part: Part, start: usize) {
        if self.rows.len() >= ROWS {
            return;
        }
        self.count += 1;
        self.rows.push(Row {
            part,
            began: self.count,
            changed: self.count,
            after: self.said,
            start,
            grown: Vec::new(),
        });
        let last = self.rows.len() - 1;
        self.grew(last)
    }
    fn grew(&mut self, place: usize) {
        let count = self.count;
        let row = &mut self.rows[place];
        row.changed = count;
        if let Some(length) = row.text().map(|text| text.len()) {
            row.grown.push((count, length))
        }
    }
    /// Gives a row another text. When it only goes on, the window needs no more than that.
    fn write(&mut self, place: usize, new: &str) {
        let row = &mut self.rows[place];
        let Some(text) = row.text().filter(|text| *text != new) else {
            return;
        };
        let goes_on = new.starts_with(text.as_str());
        *text = new.to_owned();
        if !goes_on {
            row.grown.clear()
        }
        self.count += 1;
        self.grew(place)
    }
    fn last(&self, kind: fn(&Part) -> bool) -> Option<usize> {
        self.rows.iter().rposition(|row| kind(&row.part))
    }

    pub(in crate::remote) fn step(&mut self, new: &Tool) {
        let long = [&new.id, &new.kind, &new.status].map(String::len);
        if new.id.is_empty() || long.into_iter().any(|n| n > 256) {
            return;
        }
        let known = self.rows.iter_mut().enumerate().rev();
        let mut known = known.filter_map(|(place, row)| match &mut row.part {
            Part::Step(tool) => Some((place, tool)),
            _ => None,
        });
        let Some((place, old)) = known.find(|(_, tool)| tool.id == new.id) else {
            self.begin(Part::Step(Box::new(new.clone())), 0);
            return self.forget();
        };
        // It comes in pieces, and each of them says only what is new.
        let mut tool = old.clone();
        for (old, new) in [
            (&mut tool.kind, &new.kind),
            (&mut tool.detail, &new.detail),
            (&mut tool.status, &new.status),
            (&mut tool.input, &new.input),
            (&mut tool.output, &new.output),
            (&mut tool.reason, &new.reason),
            (&mut tool.patch, &new.patch),
        ] {
            if !new.is_empty() {
                old.clone_from(new)
            }
        }
        tool.duration = new.duration.or(tool.duration);
        tool.exit = new.exit.or(tool.exit);
        if tool != *old {
            *old = tool;
            self.count += 1;
            self.grew(place);
            self.forget()
        }
    }
    /// Lets go of the oldest contents. The window has them by then.
    fn forget(&mut self) {
        let steps = self.rows.iter_mut().filter_map(|row| match &mut row.part {
            Part::Step(tool) => Some(tool),
            _ => None,
        });
        let steps: Vec<_> = steps.collect();
        let size = |t: &Tool| t.input.len() + t.output.len() + t.patch.len();
        let mut all: usize = steps.iter().map(|tool| size(tool)).sum();
        for tool in steps {
            if all <= KEPT {
                break;
            }
            all -= size(tool);
            (tool.input, tool.output, tool.patch) = Default::default()
        }
    }
    /// The plan has one place, and its rows change there.
    pub(in crate::remote) fn plan(&mut self, rows: &[String]) {
        let known = self.last(|part| matches!(part, Part::Plan(_)));
        let new = Part::Plan(rows.to_vec());
        match known {
            None if rows.is_empty() => {}
            None => self.begin(new, 0),
            Some(place) => {
                let old = &mut self.rows[place].part;
                if !matches!(old, Part::Plan(old) if old == rows) {
                    *old = new;
                    self.count += 1;
                    self.grew(place)
                }
            }
        }
    }
    /// More of a remark. An empty text starts the next one.
    pub(in crate::remote) fn remark(&mut self, more: &str) {
        let more = safe(more);
        if more.is_empty() {
            self.next = true;
            return;
        }
        let known = self.last(|part| matches!(part, Part::Remark(_)));
        let next = std::mem::take(&mut self.next);
        match known.filter(|_| !next) {
            None => self.begin(Part::Remark(head(&more, TEXT).to_owned()), 0),
            Some(place) => {
                let old = self.rows[place].text().cloned().unwrap_or_default();
                let new = old + &more;
                self.write(place, head(&new, TEXT))
            }
        }
    }
    /// `summary` is the end of the thinking, after `summary_cut` bytes that are gone. What came
    /// after a step or after more of the answer is another thought.
    pub(in crate::remote) fn refresh(&mut self, p: &Progress) {
        let (summary, cut) = (&p.summary, p.summary_cut);
        let told = std::mem::replace(&mut self.thought, cut + summary.len());
        let from = |at: usize| safe(summary.get(at.saturating_sub(cut)..).unwrap_or_default());
        let going = self
            .rows
            .last()
            .filter(|_| self.rows.len() > self.live_boundary);
        let going = going.filter(|row| matches!(row.part, Part::Thought(_)));
        let going = going.filter(|row| row.after == self.said);
        let place = self.rows.len().saturating_sub(1);
        match going.map(|row| row.start) {
            // What is no longer there cannot be written again, only be added to.
            Some(start) if start < cut => {
                let old = self.rows[place].text().cloned().unwrap_or_default();
                let new = old + &from(told);
                self.write(place, head(&new, TEXT))
            }
            Some(start) => self.write(place, from(start).trim_start()),
            None if from(told).trim().is_empty() => {}
            None => self.begin(Part::Thought(from(told).trim_start().to_owned()), told),
        }
    }

    /// What is new or has changed since the window was told `seen`, and how far this goes.
    /// The next question gets what does not fit. New rows are chosen in the order in which
    /// they began, so a window never hears of one before those that stand above it. The text
    /// goes only to where the first of the others stands, for what is written after it.
    pub(in crate::remote) fn since(&self, seen: u64, steps: Steps) -> (String, (usize, usize)) {
        let new = self.rows.iter().enumerate();
        let mut new: Vec<_> = new.filter(|(_, row)| row.changed > seen).collect();
        new.sort_by_key(|(_, row)| row.turn(seen));
        let mut room = Room::of(Some(steps));
        let (mut rows, mut told, mut left) = (Vec::new(), self.count, false);
        let (mut last, mut until) = (seen, (usize::MAX, usize::MAX));
        let mut new = new.into_iter();
        while let Some((number, row)) = new.next() {
            let text = row.encode(number, seen, steps);
            if !room.takes(text.len()) {
                (told, left) = (last, true);
                let mut others = std::iter::once((number, row)).chain(new);
                if let Some((n, next)) = others.find(|(_, r)| r.began > seen) {
                    until = (next.after, n);
                }
                break;
            }
            rows.push((number, text));
            last = row.turn(seen)
        }
        rows.sort_by_key(|(number, _)| *number);
        let rows: Vec<_> = rows.into_iter().map(|(_, text)| text).collect();
        let rows = rows.join(",");
        let fields = format!(r#""entries":[{rows}],"told":{told},"left":{left},"#);
        (fields, until)
    }
}

#[cfg(test)]
mod tests;
