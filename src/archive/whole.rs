//! Antigravity keeps two logs of a chat side by side. In `transcript.jsonl` every text over 4 KB
//! has "<truncated 812 bytes>" instead of its middle, and each argument of a call ends so after
//! 2 KB. The same line of `transcript_full.jsonl` has all of it, but also whole files and the
//! output of commands. So the short log is read, and only a message that was cut there is looked
//! up in the long one.
use super::Archive;
use crate::{connection, json, model::Provider};
use std::{ops::Range, path::Path};

const SHORT: &str = "transcript.jsonl";
const LONG: &str = "transcript_full.jsonl";
/// What stands behind the part that was kept.
const CUT: &str = "<truncated ";

pub(super) struct Whole {
    log: Box<Archive>,
    /// Pages are read from the last one back, so the next lines stand before this.
    next: u64,
    /// The length of the log at the last look. A chat that is followed goes on behind it.
    seen: u64,
}
/// A message that is not whole. Steps are counted anew when a chat goes back to an earlier
/// message, so the number alone does not tell which one it is. Both logs have the same time.
struct Part {
    line: Range<usize>,
    step: u64,
    at: String,
    kind: String,
    /// All of its text, or the beginning.
    text: String,
    begins: bool,
    /// The lines of the other log that can be it.
    whole: Vec<Vec<u8>>,
}
impl Whole {
    /// None for every other log, and when an older version did not write the long one.
    pub(super) fn beside(path: &Path, provider: Provider) -> Option<Self> {
        let agy = Provider::Acp(connection::Profile::Antigravity);
        if provider != agy || path.file_name()? != SHORT {
            return None;
        }
        let log = Archive::of(&path.with_file_name(LONG), agy, false).ok()?;
        let next = log.ends[0];
        Some(Self {
            log: Box::new(log),
            next,
            seen: next,
        })
    }
    /// The same lines, with the messages as they were written. What cannot be found, or not be
    /// told from another, stays cut.
    pub(super) fn restore(&mut self, bytes: Vec<u8>) -> Vec<u8> {
        let mut parts = cut(&bytes);
        if parts.is_empty() {
            return bytes;
        }
        let mut found = Vec::new();
        let end = self.log.file.metadata().map_or(self.seen, |m| m.len());
        let (next, seen) = (self.next.min(end), self.seen.min(end));
        self.seen = end;
        // What was added since then is little, and all before it can be very long.
        for (from, to) in [(end, seen), (next, 0), (seen, next)] {
            let mut at = from;
            while at > to && !parts.is_empty() {
                let Ok((start, lines)) = self.log.chunk(at) else {
                    break;
                };
                for line in lines.split(|&b| b == b'\n') {
                    look(&mut parts, line)
                }
                let here = parts.extract_if(.., |part| !part.whole.is_empty());
                let here: Vec<_> = here.collect();
                if to < seen && !here.is_empty() {
                    self.next = at
                }
                found.extend(here.into_iter().filter_map(Part::only));
                at = start
            }
        }
        found.sort_unstable_by_key(|(line, _)| line.start);
        let mut out = Vec::with_capacity(bytes.len());
        let mut done = 0;
        for (line, whole) in found {
            out.extend_from_slice(&bytes[done..line.start]);
            out.extend(whole);
            done = line.end
        }
        out.extend_from_slice(&bytes[done..]);
        out
    }
}
/// Keeps this line of the other log for each part that it can be.
fn look(parts: &mut [Part], line: &[u8]) {
    let Some(step) = step(line).filter(|step| parts.iter().any(|part| part.step == *step)) else {
        return;
    };
    let Some(row) = json::parse(line) else {
        return;
    };
    for part in parts.iter_mut().filter(|part| part.step == step) {
        if part.is_of(&row) && part.whole.iter().all(|known| known != line) {
            part.whole.push(line.to_vec())
        }
    }
}
impl Part {
    fn is_of(&self, row: &json::Value<'_>) -> bool {
        let text = row["content"].text();
        let same = match self.begins {
            true => text.starts_with(&self.text),
            false => text == self.text,
        };
        same && row["type"].text() == self.kind && row["created_at"].text() == self.at
    }
    /// Its place and what was found for it. None when that can be one of several.
    fn only(mut self) -> Option<(Range<usize>, Vec<u8>)> {
        let line = self.whole.pop().filter(|_| self.whole.is_empty())?;
        Some((self.line, line))
    }
}
/// The messages of these lines that are not whole. One without a time could be any other.
fn cut(bytes: &[u8]) -> Vec<Part> {
    const MARK: &[u8] = b"\"truncated_fields\"";
    let mut parts = Vec::new();
    let mut end = 0;
    for line in bytes.split(|&b| b == b'\n') {
        let start = end;
        end += line.len() + 1;
        if !line.windows(MARK.len()).any(|bytes| bytes == MARK) {
            continue;
        }
        let (Some(row), Some(step)) = (json::parse(line), step(line)) else {
            continue;
        };
        let (kind, at) = (row["type"].text(), row["created_at"].text());
        if at.is_empty() || !matches!(kind, "USER_INPUT" | "PLANNER_RESPONSE" | "CHECKPOINT") {
            continue;
        }
        let mut text = row["content"].text();
        // Often only the arguments of its calls are not whole.
        let mut fields = row["truncated_fields"].items().iter();
        let begins = fields.any(|field| field.text() == "content");
        if begins {
            // The message can speak of such a mark itself, before or behind the real one.
            text = text.find(CUT).map_or(text, |end| text[..end].trim_end())
        }
        parts.push(Part {
            line: start..start + line.len(),
            step,
            at: at.to_owned(),
            kind: kind.to_owned(),
            text: text.to_owned(),
            begins,
            whole: Vec::new(),
        })
    }
    parts
}
/// The number of a line. It is the first thing there, so the rest need not be read.
fn step(line: &[u8]) -> Option<u64> {
    const NAME: &[u8] = b"\"step_index\":";
    let head = &line[..line.len().min(64)];
    let name = head.windows(NAME.len()).position(|bytes| bytes == NAME)?;
    let digits = &head[name + NAME.len()..];
    let digits = digits.trim_ascii_start();
    let end = digits.iter().position(|b| !b.is_ascii_digit())?;
    std::str::from_utf8(&digits[..end]).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        archive::{
            follow::{Follow, Look},
            story::{self, story},
        },
        chat::Chat,
        connection::{Connection, Profile},
        handoff::{self, Transfer},
        json::quote,
    };
    use std::{fs, path::PathBuf};

    /// The folder, both logs and the minute in which the next line is written.
    struct Logs(PathBuf, String, String, u8);
    impl Logs {
        fn new(name: &str) -> Self {
            let name = format!("hmux-whole-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir, String::new(), String::new(), 0)
        }
        /// Writes a line into both logs as agy does.
        fn add(&mut self, step: usize, kind: &str, text: &str) {
            self.3 += 1;
            let minute = self.3;
            let row = |text: &str, more: &str| {
                let text = quote(text);
                format!(
                    r#"{{"step_index":{step},"source":"MODEL","type":"{kind}","status":"DONE","created_at":"2026-12-27T10:{minute:02}:00Z","content":{text}{more}}}"#
                ) + "\n"
            };
            self.2 += &row(text, "");
            self.1 += &if text.len() > 4096 {
                let (mut end, mut start) = (2048, text.len() - 2048);
                while !text.is_char_boundary(end) {
                    end -= 1
                }
                while !text.is_char_boundary(start) {
                    start += 1
                }
                let (n, head, tail) = (start - end, &text[..end], &text[start..]);
                let text = format!("{head}\n<truncated {n} bytes>\n{tail}");
                row(&text, r#","truncated_fields":["content"]"#)
            } else {
                row(text, "")
            };
            fs::write(self.0.join(SHORT), &self.1).unwrap();
            fs::write(self.0.join(LONG), &self.2).unwrap();
        }
        fn asks(&mut self, step: usize, text: &str) {
            let text = format!(
                "<USER_REQUEST>\n{text}\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nx\n</ADDITIONAL_METADATA>"
            );
            self.add(step, "USER_INPUT", &text)
        }
        fn chat(&self) -> Chat {
            let agy = Connection::LocalAcp(Profile::Antigravity);
            let mut chat = Chat::at(agy, self.0.clone(), None).unwrap();
            chat.source = Some(self.0.join(SHORT));
            chat
        }
        fn told(&self) -> Vec<(bool, String)> {
            let story = story(&self.0.join(SHORT), &self.chat(), None).unwrap();
            let text = |e: story::Entry| match e.part {
                story::Part::Text(text) => (e.user, text),
                other => panic!("{other:?}"),
            };
            story.entries.into_iter().map(text).collect()
        }
    }
    impl Drop for Logs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_long_question_and_a_long_answer_are_read_whole() {
        let mut logs = Logs::new("long");
        let (question, answer) = ("Şunu düzelt. ".repeat(900), "Çözüm şöyle. ".repeat(4000));
        logs.asks(0, question.trim());
        logs.add(1, "GENERIC", &"çıktı ".repeat(300_000));
        logs.add(2, "PLANNER_RESPONSE", answer.trim());
        logs.asks(3, "Sağ ol");
        let all = [
            (true, question.trim().to_owned()),
            (false, answer.trim().to_owned()),
            (true, "Sağ ol".to_owned()),
        ];
        assert_eq!(logs.told(), all);
        let page = Archive::page(&logs.0.join(SHORT), &logs.chat(), "", None).unwrap();
        let page: Vec<_> = page.0.into_iter().map(|m| (m.user, m.text)).collect();
        assert_eq!(page, all);
    }
    #[test]
    fn what_agy_wrote_down_when_its_context_was_full_stands_there_as_a_summary() {
        let summary = format!(
            "Amaç: PDF.\n{}Sonraki adım: test.",
            "- Bitti.\n".repeat(900)
        );
        let mut logs = Logs::new("summary");
        logs.asks(0, "PDF aktarımını düzelt");
        logs.add(1, "PLANNER_RESPONSE", "Bakıyorum.");
        let around = format!("{{{{ x }}}}\n<summary>\n{summary}\n</summary>\n<conversation-id>a");
        logs.add(2, "CHECKPOINT", &around);
        logs.add(3, "CHECKPOINT", "Nothing of the kind");
        logs.add(4, "PLANNER_RESPONSE", "Oldu.");
        let told = logs.told();
        let page = Archive::page(&logs.0.join(SHORT), &logs.chat(), "", None).unwrap();
        let page: Vec<_> = page.0.into_iter().map(|m| (m.user, m.text)).collect();
        assert_eq!(page, told);
        let texts: Vec<_> = told.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(
            (texts.len(), texts[1], texts[3]),
            (4, "Bakıyorum.", "Oldu.")
        );
        assert!(told[2].0 && crate::chat::recap(texts[2]));
        // It goes on without what stands around it.
        let to = Connection::Codex;
        let plan = Transfer::preview(to, String::new(), None, 0, told.len(), |i| {
            (told[i].0, texts[i])
        });
        let mut sums = plan.excerpts.iter();
        let sum = sums.find(|e| e.topic == handoff::Topic::Summary).unwrap();
        assert!(!sum.user);
        assert!(sum.text.contains("]\nAmaç: PDF.") && !plan.prefix.contains("conversation"));
        assert!(
            plan.excerpts
                .iter()
                .any(|e| e.text.ends_with("Sonraki adım: test."))
        );
    }
    #[test]
    fn the_first_question_after_a_change_of_the_assistant_is_there() {
        let long = "Eski yanıt. ".repeat(600);
        let rows = [(true, "Eski soru"), (false, long.trim())];
        let agy = Connection::LocalAcp(Profile::Antigravity);
        let plan = Transfer::preview(agy, String::new(), None, 0, 2, |i| rows[i]);
        let mut logs = Logs::new("change");
        logs.asks(0, &format!("{}Şimdi sen devam et", plan.prefix));
        let told = logs.told();
        let (quotes, words) = handoff::unpack(&told[0].1).expect("a whole transfer");
        assert_eq!((quotes.len(), words), (2, "Şimdi sen devam et"));
    }
    #[test]
    fn messages_with_the_same_number_keep_their_own_words() {
        let mut logs = Logs::new("twice");
        // After a step back the user asks nearly the same. A short text can begin a long one.
        let same = "Aynı başlangıç. ".repeat(400);
        let texts = ["Bir", "İki", "Üç"].map(|end| format!("{same}{end}"));
        for text in &texts {
            logs.asks(0, text);
            logs.add(1, "PLANNER_RESPONSE", text);
        }
        logs.add(1, "PLANNER_RESPONSE", "Aynı");
        let words: Vec<_> = logs.told().into_iter().map(|(_, text)| text).collect();
        let [a, b, c] = &texts;
        assert_eq!(words, [a, a, b, b, c, c, "Aynı"]);
    }
    #[test]
    fn the_same_words_said_again_are_there_again() {
        let mut logs = Logs::new("again");
        // The first answer was stopped before it had a word.
        logs.asks(0, "Devam et");
        logs.asks(1, "Devam et");
        logs.add(2, "PLANNER_RESPONSE", "Bekliyorum.");
        logs.add(4, "PLANNER_RESPONSE", "Bekliyorum.");
        let told = logs.told();
        let words: Vec<_> = told.iter().map(|(_, text)| text.as_str()).collect();
        let all = ["Devam et", "Devam et", "Bekliyorum.", "Bekliyorum."];
        assert_eq!(words, all);
        let file = logs.0.join(SHORT);
        let page = Archive::page(&file, &logs.chat(), "", None).unwrap().0;
        assert_eq!(page.iter().map(|m| &*m.text).collect::<Vec<_>>(), all);
        let agy = logs.chat().connection.provider();
        assert_eq!(crate::chat::excerpt(&file, false, agy), told);
    }
    #[test]
    fn a_message_that_cannot_be_told_from_another_stays_cut() {
        let mut logs = Logs::new("alike");
        let same = "Aynı başlangıç. ".repeat(400);
        for end in ["Bir", "İki"] {
            // Both in the same second.
            logs.3 = 0;
            logs.add(1, "PLANNER_RESPONSE", &format!("{same}{end}"));
        }
        let told = logs.told();
        assert!(told[0].1.ends_with("Bir") && told[1].1.ends_with("İki"));
        assert!(told.iter().all(|(_, text)| text.contains(CUT)));
    }
    #[test]
    fn a_message_that_speaks_of_the_mark_is_whole() {
        let mut logs = Logs::new("mark");
        let answer = format!("{}İşaret: <truncated 9 bytes>", "Söz. ".repeat(1500));
        logs.add(1, "PLANNER_RESPONSE", &answer);
        assert_eq!(logs.told()[0].1, answer);
    }
    #[test]
    fn the_terminal_program_reads_long_messages_whole() {
        let long = "Eski yanıt. ".repeat(600);
        let rows = [(true, "Eski soru"), (false, long.trim())];
        let agy = Connection::LocalAcp(Profile::Antigravity);
        let plan = Transfer::preview(agy, String::new(), None, 0, 2, |i| rows[i]);
        let question = format!("{}Şimdi sen devam et", plan.prefix);
        let mut logs = Logs::new("terminal");
        logs.asks(0, &question);
        logs.add(1, "PLANNER_RESPONSE", long.trim());
        let told = crate::chat::excerpt(&logs.0.join(SHORT), false, agy.provider());
        assert_eq!(told, logs.told());
        assert_eq!(told[1], (false, long.trim().to_owned()));
        assert_eq!(handoff::unpack(&told[0].1).unwrap().1, "Şimdi sen devam et");
    }
    #[test]
    fn a_followed_chat_looks_for_a_new_message_where_it_was_added() {
        let mut logs = Logs::new("added");
        let same = "Aynı başlangıç. ".repeat(400);
        // Steps are counted anew when a chat goes back to an earlier message.
        logs.asks(0, &format!("{same}Eski"));
        logs.add(1, "PLANNER_RESPONSE", "Oldu.");
        let mut follow = Follow::open(&logs.0.join(SHORT), &logs.chat()).unwrap();
        for word in ["Yeni", "Daha yeni"] {
            logs.asks(0, &format!("{same}{word}"));
            let Look::News(news) = follow.read().unwrap() else {
                panic!("there is a question")
            };
            let text = story::Part::Text(format!("{same}{word}"));
            assert_eq!(news.fresh.last().unwrap().part, text);
        }
    }
    #[test]
    fn the_page_of_a_sub_agent_has_its_whole_task_and_answer() {
        use crate::archive::aide::{self, Aide};
        let mut logs = Logs::new("aide");
        let (task, answer) = ("Şunu ara. ".repeat(900), "Bulunan. ".repeat(900));
        logs.asks(0, task.trim());
        logs.add(1, "PLANNER_RESPONSE", answer.trim());
        let mut aide = Aide::open(&logs.0.join(SHORT), &logs.chat()).unwrap();
        let aide::Look::News(entries) = aide.read().unwrap() else {
            panic!("there is a task")
        };
        let texts: Vec<_> = entries.into_iter().map(|e| e.part).collect();
        let whole = [task, answer].map(|text| story::Part::Text(text.trim().to_owned()));
        assert_eq!(texts, whole);
    }
    #[test]
    fn a_search_finds_words_behind_the_cut_and_a_running_answer_is_whole() {
        let mut logs = Logs::new("search");
        logs.asks(0, "Anlat");
        let path = logs.0.join(SHORT);
        let mut follow = Follow::open(&path, &logs.chat()).unwrap();
        let _ = follow.read().unwrap();
        let answer = format!("{}liman", "Söz. ".repeat(1500));
        logs.add(1, "PLANNER_RESPONSE", &answer);
        let Look::News(news) = follow.read().unwrap() else {
            panic!("there is an answer")
        };
        assert_eq!(news.fresh.last().unwrap().part, story::Part::Text(answer));
        let last = |bytes: &[u8]| bytes.windows(5).rposition(|word| word == b"liman");
        let mut hits = 0;
        Archive::sift(&path, &logs.chat(), &last, &|| true, &mut |m| {
            hits += usize::from(m.text.ends_with("liman"));
            true
        })
        .unwrap();
        assert_eq!(hits, 1);
    }
}
