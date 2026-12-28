//! What Antigravity writes about the tokens of a turn while it runs. Every row is read once
//! and a step that is written again counts once, as in the usage of the whole computer.
use crate::{json, model::Tokens};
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
}
fn add(sum: &mut Tokens, t: Tokens) {
    sum.input = sum.input.saturating_add(t.input);
    sum.read = sum.read.saturating_add(t.read);
    sum.output = sum.output.saturating_add(t.output);
    sum.total = sum.input.saturating_add(sum.output)
}
impl Ledger {
    /// For a turn that begins now: what stands in the file belongs to earlier ones.
    pub fn after(path: Option<&Path>) -> Self {
        let len = path.and_then(|p| std::fs::metadata(p).ok());
        Self {
            at: len.map_or(0, |m| m.len()),
            ..Self::default()
        }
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
        let Some(v) = json::parse(line).filter(|v| v["type"].text() == "PLANNER_RESPONSE") else {
            return;
        };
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
    fn a_step_counts_once_and_a_long_turn_loses_nothing() {
        let file = std::env::temp_dir().join(format!("hm-ledger-{}", std::process::id()));
        let row = |step: u64, output: u64| {
            format!(
                r#"{{"type":"PLANNER_RESPONSE","step_index":{step},"input_tokens":90,"cache_read_tokens":10,"output_tokens":{output}}}"#
            ) + "\n"
        };
        fs::write(&file, row(1, 1000)).unwrap();
        let mut ledger = Ledger::after(Some(&file));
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
