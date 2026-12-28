//! What was done in a chat of another computer: the thoughts, the commands and what came
//! back. The program there tells it because this window asks for it, over the SSH connection
//! of the user, and it goes no further than a chat of this computer: not to a phone, a
//! shared page or the disk.
use super::*;
use crate::{
    app::Doc,
    platform::Prefs,
    story::{Kind, past},
    worker::Output,
};
use huddlemux_core::{
    agents::public,
    archive::story::{Entry, Part},
    model::{safe, safe_id},
    progress::Detail,
    remote::bridge::story::FEATURE,
    stream::{Event, Tool},
    time,
};

/// More than a host sends at one time.
const ENTRIES: usize = 1000;
const ROWS: usize = 64;
/// Two times of one message are not further apart, in seconds.
const SAME: i64 = 3;
/// A page can begin in the middle of a turn. So many are read at most until it is whole.
const PAGES: usize = 12;

/// How much of the steps the host is asked for.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(crate) enum Look {
    /// None of them is shown.
    Names,
    /// Also what is behind a step, for whoever opens it.
    Short,
    Full,
}
impl Look {
    pub(super) fn of(p: &Prefs) -> Self {
        match p.detail {
            _ if !p.summary || !p.steps => Self::Names,
            Detail::Full => Self::Full,
            _ => Self::Short,
        }
    }
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Names => "names",
            Self::Short => "short",
            Self::Full => "full",
        }
    }
}

/// How far the steps of a chat are known here.
#[derive(Default)]
pub struct Known {
    /// So far the answer that runs was told, if it was at all.
    seen: u64,
    told: bool,
    /// The question on its way asks for less than is to be seen now. All of the answer is
    /// told once more after it.
    late: bool,
    /// The last thought and the last remark of that answer.
    thought: Option<u64>,
    remark: Option<u64>,
    /// The chat was read when less of it was to be seen.
    again: bool,
    /// What was read of the history and waits for the beginning of its first turn.
    page: Option<Vec<Entry>>,
    pages: usize,
    /// Whether the chat is followed, as the first of these pages told.
    first: Value,
    /// So many questions are to stand there again.
    asked: usize,
    /// Where the user reads: so many questions stand after that one, and whether it is in the
    /// answer.
    place: Option<(usize, bool)>,
}

impl Known {
    pub(super) fn so_far(&self) -> (u64, bool) {
        (self.seen, self.told)
    }
    /// The message that began the next answer was not taken.
    pub(super) fn go_back(&mut self, (seen, told): (u64, bool)) {
        (self.seen, self.told) = (seen, told)
    }
}

/// The clocks of two computers differ. A time from there is told by the one here.
pub(super) struct Clock(i64);
impl Clock {
    pub(super) fn of(v: &Value) -> Self {
        let there = v["now"].as_i64().filter(|at| time::plausible(*at));
        Self(there.map_or(0, |there| time::now() - there))
    }
    pub(super) fn here(&self, at: &Value) -> Option<i64> {
        let at = at.as_i64().filter(|at| time::plausible(*at))?;
        Some(at.saturating_add(self.0)).filter(|at| time::plausible(*at))
    }
}

/// The entries of an answer, with times of the clock here. None when it has none.
pub(super) fn entries(v: &Value) -> Option<Vec<Entry>> {
    let clock = Clock::of(v);
    let entry = |v: &Value| {
        Some(Entry {
            user: v["user"] == true,
            part: part(v)?,
            at: clock.here(&v["at"]),
            pictures: number(v, "pictures") as usize,
            // Only how many there were is told by the other computer.
            sent: Vec::new(),
            mark: Some(get(v, "mark")).filter(|id| safe_id(id)),
        })
    };
    let all = v["entries"].as_array()?.iter().take(ENTRIES);
    Some(all.filter_map(entry).collect())
}
fn part(v: &Value) -> Option<Part> {
    let text = |v: &Value| v.as_str().map(safe);
    if let Some(text) = text(&v["text"]) {
        return Some(Part::Text(text));
    }
    if v["user"] == false && v["stopped"] == true {
        return Some(Part::Stopped);
    }
    if let Some(text) = text(&v["remark"]) {
        return Some(Part::Remark(text));
    }
    if let Some(text) = text(&v["thought"]) {
        return Some(Part::Thought(text));
    }
    if let Some(rows) = v["plan"].as_array() {
        let rows = rows.iter().take(ROWS).filter_map(Value::as_str);
        return Some(Part::Plan(rows.map(clean).collect()));
    }
    let step = v.get("step").filter(|step| !get(step, "id").is_empty())?;
    Some(Part::Step(Box::new(tool(step))))
}
fn tool(v: &Value) -> Tool {
    let text = |name: &str| safe(v[name].as_str().unwrap_or_default());
    Tool {
        id: get(v, "id"),
        kind: get(v, "kind"),
        // The line over the message box and a phone show it as well.
        detail: public(&get(v, "detail")),
        status: get(v, "status"),
        duration: v["duration"].as_u64(),
        exit: v["exit"].as_i64(),
        input: text("input"),
        output: text("output"),
        reason: text("reason"),
        patch: text("patch"),
        ..Default::default()
    }
}

/// A row of an answer that runs: what it is, where it stands, and what of it is known here.
struct Row {
    part: Part,
    number: u64,
    /// So much of the answer was there when it began.
    after: usize,
    /// So much of its text is known. The rest comes with it.
    from: usize,
}
fn row(v: &Value) -> Option<Row> {
    Some(Row {
        part: part(v)?,
        number: v["n"].as_u64()?,
        after: number(v, "after") as usize,
        from: number(v, "from") as usize,
    })
}
/// The part of the answer itself that has come with the rows, and where it begins.
pub(super) struct Said<'a> {
    pub text: &'a str,
    pub at: usize,
    /// The accepted instruction belongs between these bytes and steps.
    pub receipt: Option<(usize, u64, String)>,
}
impl<'a> Said<'a> {
    pub(super) fn none() -> Self {
        Self {
            text: "",
            at: 0,
            receipt: None,
        }
    }
    pub(super) fn show_receipt(&mut self, t: &mut Tab) {
        if let Some((at, _, text)) = self.receipt.take() {
            let before = self.until(at);
            if !before.is_empty() {
                t.says(before);
            }
            t.steered(text);
        }
    }
    /// What of it stands before this place.
    fn until(&mut self, place: usize) -> &'a str {
        let split = self.text.split_at_checked(place.saturating_sub(self.at));
        let (before, rest) = split.unwrap_or_default();
        if !before.is_empty() {
            (self.text, self.at) = (rest, place)
        }
        before
    }
}

impl Tab {
    /// A message goes out, and its answer is told from the beginning.
    pub(super) fn steps_begin(&mut self) {
        if let Some(s) = &mut self.ssh {
            (s.steps.seen, s.steps.told) = (0, false);
            (s.steps.thought, s.steps.remark) = (None, None)
        }
    }
    /// Whether each thought and remark of this answer comes by itself. One that began with
    /// the short words of an older host, or without steps, goes on with those.
    pub(super) fn tells_apart(&self, v: &Value) -> bool {
        let before = &self.state;
        let fresh = before.summary.is_empty() && before.note.is_empty();
        before.apart || v["entries"].is_array() && fresh
    }
    /// What was done since the last question, in the order in which it began. The answer
    /// itself goes between it. False when the host was not asked for the steps.
    pub(super) fn steps_run(&mut self, v: &Value, said: &mut Said<'_>) -> bool {
        let Some(rows) = v["entries"].as_array() else {
            return false;
        };
        for row in rows.iter().take(ENTRIES).filter_map(row) {
            if said
                .receipt
                .as_ref()
                .is_some_and(|(_, n, _)| row.number >= *n)
            {
                said.show_receipt(self);
            }
            let before = said.until(row.after);
            if !before.is_empty() {
                self.says(before)
            }
            let event = match row.part {
                Part::Step(tool) => Event::Tool(*tool),
                Part::Plan(rows) => Event::Plan(rows),
                _ => {
                    self.said_apart(row);
                    continue;
                }
            };
            self.apply_output(Output::Notice(event))
        }
        true
    }
    /// More of the answer. One that a terminal there writes is only looked at.
    fn says(&mut self, text: &str) {
        if self.busy {
            return self.apply_output(Output::Delta(text.into()));
        }
        if let Some(d) = self.reply() {
            d.append(text)
        }
    }
    /// A thought or a remark: a new one, or the last one of its kind goes on.
    fn said_apart(&mut self, row: Row) {
        let (kind, text) = match &row.part {
            Part::Thought(text) => (Kind::Thought, text),
            Part::Remark(text) => (Kind::Remark, text),
            _ => return,
        };
        let Some(s) = self.ssh.as_mut().filter(|_| self.state.apart) else {
            return;
        };
        let last = match kind {
            Kind::Thought => &mut s.steps.thought,
            _ => &mut s.steps.remark,
        };
        let before = last.replace(row.number.max(last.unwrap_or(0)));
        let known = before == Some(row.number);
        if before.is_some_and(|n| n > row.number) {
            // It was told, and the whole answer is told once more.
            return;
        }
        let Some(d) = self.reply() else { return };
        let sound = match known {
            true => d.goes_on(kind, row.from, text),
            false => {
                d.begins(kind, text);
                row.from == 0
            }
        };
        if let Some(s) = self.ssh.as_mut().filter(|_| !sound) {
            s.steps.again = true
        }
    }
    /// So far the answer is known. What did not fit into the last word about it is in the
    /// history.
    pub(super) fn steps_told(&mut self, v: &Value, over: bool) {
        let Some(s) = &mut self.ssh else { return };
        let late = std::mem::take(&mut s.steps.late);
        if let Some(told) = v["told"].as_u64() {
            s.steps.told = true;
            s.steps.again |= over && v["left"] == true;
            if !late {
                s.steps.seen = told
            }
        }
    }
    /// A terminal there runs this turn, which is told from its beginning. What the history
    /// has of it already goes, so that it does not stand there twice. The same words can have
    /// been said before, so the time counts as well.
    pub(super) fn told_anew(&mut self, prompt: &str, v: &Value) {
        let began = Clock::of(v).here(&v["at"]);
        let asked = self.docs.iter().rposition(|d| d.user && d.raw == prompt);
        if let (Some(i), Some(began)) = (asked, began)
            && self.docs[i].at.is_some_and(|at| at >= began - SAME)
            && self.docs[i + 1..].iter().all(|d| !d.user)
        {
            self.docs.truncate(i + 1);
            self.response = None;
            self.reflow()
        }
    }
    /// The chat is read from its end, or goes on before what is there.
    pub(super) fn reads_steps(&mut self, older: bool) {
        let place = self.place_of_reading();
        let asked = self.docs.iter().filter(|d| d.user).count();
        let Some(s) = &mut self.ssh else { return };
        let again = !older && std::mem::take(&mut s.steps.again);
        s.steps = Known {
            seen: s.steps.seen,
            again: s.steps.again,
            asked: if again { asked } else { 0 },
            place: place.filter(|_| again),
            ..Default::default()
        }
    }
    fn place_of_reading(&self) -> Option<(usize, bool)> {
        let top = self.stands_at()?;
        let answer = !self.docs[top].user;
        let after = self.docs[top + 1..].iter().filter(|d| d.user).count();
        Some((after, answer))
    }
    /// Takes a page of the history. Gives the question for the one before it when that has
    /// the beginning of the first turn, or else what was told first.
    pub(super) fn takes_page(&mut self, v: Value, older: &str) -> Result<Value, Value> {
        let Some(s) = &mut self.ssh else { return Ok(v) };
        let known = &mut s.steps;
        let Some(mut page) = entries(&v) else {
            return Ok(v);
        };
        page.append(known.page.get_or_insert_default());
        let whole = page.first().is_none_or(|e| e.user);
        let asked = page.iter().filter(|e| e.user).count();
        known.page = Some(page);
        known.pages += 1;
        if known.pages == 1 {
            known.first = v
        }
        let enough = whole && asked >= known.asked;
        if older.is_empty() || enough || known.pages >= PAGES {
            return Ok(known.first.take());
        }
        Err(json!({"op":"read","before":older}))
    }
    /// The turns of the pages that were read.
    pub(super) fn turns_there(&mut self) -> Option<Vec<Doc>> {
        let page = self.ssh.as_mut()?.steps.page.take()?;
        Some(past::turns(page, self.chat.connection))
    }
    /// The user reads on where that was, as far as it is there.
    pub(super) fn stays_there(&mut self) -> Task<Msg> {
        let place = self.ssh.as_mut().and_then(|s| s.steps.place.take());
        let Some((from_end, answer)) = place else {
            return Task::none();
        };
        let mut asked = (0..self.docs.len()).rev().filter(|&i| self.docs[i].user);
        let doc = asked.nth(from_end).map_or(0, |i| i + usize::from(answer));
        self.stand_at(doc.min(self.docs.len().saturating_sub(1)))
    }
}
impl App {
    /// Puts into a question how much of the steps is to be told. An older host is not asked.
    pub(super) fn asks_steps(&self, op: Op, link: &Link, s: &Target, req: &mut Value) {
        if !link.knows(FEATURE) {
            return;
        }
        let look = Look::of(&self.prefs);
        match op {
            Op::Read(_) | Op::Follow | Op::Aide(_) => req["steps"] = json!(look.word()),
            // An answer whose steps were told goes on like that at each level, and only the
            // contents of new ones stay away.
            Op::Poll | Op::Watch if look > Look::Names || s.steps.told => {
                req["steps"] = json!(look.word());
                req["seen"] = json!(s.steps.seen)
            }
            _ => {}
        }
    }
    /// The settings are others now. When more is to be seen than before, the chats that are
    /// open are read again.
    pub(crate) fn ssh_deeper(&mut self, before: &Prefs) -> Task<Msg> {
        if Look::of(&self.prefs) <= Look::of(before) {
            return Task::none();
        }
        for t in &mut self.tabs {
            let Some(s) = &mut t.ssh else { continue };
            let link = self.ssh.links.get(&s.space);
            if !link.is_some_and(|l| l.knows(FEATURE)) {
                continue;
            }
            // What is just being read was asked for at the level before.
            s.steps.again |= !t.docs.is_empty() || t.loading;
            // The answer that runs is told once more as well.
            let runs = t.busy || !s.terminal.is_empty();
            (s.steps.seen, s.steps.late) = (0, runs && s.polling);
            if let Some(sheet) = &mut t.aides.open {
                sheet.far.again()
            }
        }
        self.ssh_pulse()
    }
    /// Reads one of them again, the chat in view before all others, when nothing runs in it
    /// and nothing else is asked of its computer.
    pub(super) fn ssh_again(&mut self) -> Task<Msg> {
        let mut order: Vec<_> = (0..self.tabs.len()).collect();
        order.sort_by_key(|&i| i != self.active);
        let due = order.into_iter().map(|i| &self.tabs[i]).find(|t| {
            let Some(s) = t.ssh.as_ref().filter(|s| s.steps.again) else {
                return false;
            };
            let link = self.ssh.links.get(&s.space);
            let idle = |l: &Link| Arc::strong_count(&l.pipe) == 1 && !l.pipe.closed();
            // Someone reads what was said before this assistant. That is not in what comes.
            let before = t.stands_at().is_some_and(|i| t.docs[i].lent);
            link.is_some_and(idle) && t.rests() && !t.runs_there() && !before
        });
        match due.map(|t| t.id) {
            Some(id) => self.ssh_read(id, false),
            None => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests;
