//! What Antigravity writes about a turn while it runs: its tokens, and the commands that go on
//! in the background. Every row is read once and a step that is written again counts once, as
//! in the usage of the whole computer.
use crate::{chores::Chores, json, model::Tokens};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

/// So much is read at once.
const PART: u64 = 4 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Ledger {
    at: u64,
    steps: HashMap<u64, Tokens>,
    /// Rows that do not say which step they are.
    loose: Tokens,
    /// How much of the context the last step has used.
    pub context: Option<u64>,
    /// The commands that it goes on running.
    pub left: Chores,
    /// Nobody was told yet that they are others now.
    news: bool,
    /// The last row is an answer that asks for nothing more.
    pub rests: bool,
}
fn add(sum: &mut Tokens, t: Tokens) {
    sum.input = sum.input.saturating_add(t.input);
    sum.read = sum.read.saturating_add(t.read);
    sum.output = sum.output.saturating_add(t.output);
    sum.total = sum.input.saturating_add(sum.output)
}
impl Ledger {
    /// A turn begins now: what stands in the file belongs to earlier ones. Only the commands
    /// that still run stay, and for them a row that is being written is read to its end.
    pub fn next_turn(&mut self, path: Option<&Path>) {
        let len = || path.and_then(|p| std::fs::metadata(p).ok());
        let at = match path.filter(|_| !self.left.rows().is_empty()) {
            Some(path) => {
                while self.read(path) {}
                self.at
            }
            None => len().map_or(0, |m| m.len()),
        };
        *self = Self {
            at,
            left: std::mem::take(&mut self.left),
            news: self.news,
            ..Self::default()
        }
    }
    /// So far it was read.
    pub fn at(&self) -> u64 {
        self.at
    }
    /// The turn is over.
    pub fn turn_ends(&mut self) {
        self.news |= self.left.turn_ends()
    }
    /// Its tokens are told. What comes now belongs to the next one.
    pub fn settle(&mut self) {
        self.steps.clear();
        self.loose = Tokens::default()
    }
    pub fn forget_left(&mut self) {
        self.news |= !self.left.rows().is_empty();
        self.left.clear()
    }
    /// True once when other commands run on now.
    pub fn news(&mut self) -> bool {
        std::mem::take(&mut self.news)
    }
    /// Reads on. Says whether there may be more.
    pub fn read(&mut self, path: &Path) -> bool {
        let mut data = Vec::new();
        let read = File::open(path).and_then(|mut file| {
            file.seek(SeekFrom::Start(self.at))?;
            file.take(PART).read_to_end(&mut data)
        });
        if read.is_err() || data.is_empty() {
            return false;
        }
        let full = data.len() as u64 == PART;
        // The last row may still be written.
        let end = match data.iter().rposition(|&b| b == b'\n') {
            Some(end) => end + 1,
            // No row of these tokens is that long.
            None if full => data.len(),
            None => return false,
        };
        self.at += end as u64;
        for line in data[..end].split(|&b| b == b'\n') {
            self.row(line)
        }
        full
    }
    fn row(&mut self, line: &[u8]) {
        let Some(v) = json::parse(line) else {
            return;
        };
        self.news |= self.left.agy(&v);
        let answers = v["type"].text() == "PLANNER_RESPONSE";
        self.rests = answers && v["tool_calls"].items().is_empty();
        if !answers {
            return;
        }
        let count = |name: &str| v[name].number::<u64>().unwrap_or(0);
        let (read, output) = (count("cache_read_tokens"), count("output_tokens"));
        let input = count("input_tokens").saturating_add(read);
        let mut t = Tokens::default();
        add(
            &mut t,
            Tokens {
                input,
                read,
                output,
                ..Tokens::default()
            },
        );
        if input > 0 {
            self.context = Some(input)
        }
        match v["step_index"].number() {
            // A row without tokens does not take back what was told of the step.
            Some(step) if t.total > 0 => {
                self.steps.insert(step, t);
            }
            Some(_) => (),
            None => add(&mut self.loose, t),
        }
    }
    pub fn sum(&self) -> Option<Tokens> {
        let mut sum = self.loose;
        self.steps.values().for_each(|t| add(&mut sum, *t));
        (sum.total > 0).then_some(sum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    #[test]
    fn an_end_that_is_only_half_written_when_a_turn_begins_is_heard() {
        let file = std::env::temp_dir().join(format!("hm-ledger-end-{}", std::process::id()));
        let begins = r#"{"type":"GENERIC","status":"RUNNING","content":"Tool is running as a background task with task id: s/task-1\nTask Description: npm run dev"}"#;
        let ends = r#"{"type":"SYSTEM_MESSAGE","content":"[Message] sender=s/task-1 content=Task id \"s/task-1\" was canceled"}"#;
        fs::write(&file, format!("{begins}\n{}", &ends[..40])).unwrap();
        let mut ledger = Ledger::default();
        while ledger.read(&file) {}
        assert_eq!(ledger.left.rows().len(), 1);
        ledger.next_turn(Some(&file));
        fs::write(&file, format!("{begins}\n{ends}\n")).unwrap();
        while ledger.read(&file) {}
        assert!(ledger.left.rows().is_empty());
        fs::remove_file(file).unwrap()
    }
    #[test]
    fn a_step_counts_once_and_a_long_turn_loses_nothing() {
        let file = std::env::temp_dir().join(format!("hm-ledger-{}", std::process::id()));
        let row = |step: u64, output: u64| {
            format!(
                r#"{{"type":"PLANNER_RESPONSE","step_index":{step},"input_tokens":90,"cache_read_tokens":10,"output_tokens":{output}}}"#
            ) + "\n"
        };
        fs::write(&file, row(1, 1000)).unwrap();
        let mut ledger = Ledger::default();
        ledger.next_turn(Some(&file));
        assert!(
            !ledger.read(&file) && ledger.sum().is_none(),
            "an earlier turn"
        );
        let mut log = fs::OpenOptions::new().append(true).open(&file).unwrap();
        let mut writes = |text: &str| log.write_all(text.as_bytes()).unwrap();
        writes(&row(2, 5));
        writes(&row(2, 7));
        // More than what one look reads, and a row that is only half written.
        writes(&format!(
            "{{\"type\":\"TOOL\",\"text\":\"{}\"}}\n",
            "x".repeat(PART as usize)
        ));
        let last = row(3, 20);
        writes(&last[..30]);
        while ledger.read(&file) {}
        assert_eq!(ledger.sum().map(|t| (t.input, t.total)), Some((100, 107)));
        writes(&last[30..]);
        while ledger.read(&file) {}
        let sum = ledger.sum().unwrap();
        assert_eq!(
            (sum.input, sum.read, sum.output, sum.total),
            (200, 20, 27, 227)
        );
        assert_eq!(ledger.context, Some(100));
        fs::remove_file(file).unwrap()
    }
}
