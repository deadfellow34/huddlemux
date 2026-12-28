use crate::{
    paint::*,
    progress::{Detail, HISTORY, Progress},
};
pub trait ProgressView {
    fn rows(&self, w: usize, expanded: bool) -> Vec<String> {
        self.rows_of(w, expanded, &[])
    }
    /// The same with the text of running commands, by the names of their steps.
    fn rows_of(&self, w: usize, expanded: bool, asked: &[(String, String)]) -> Vec<String>;
}
impl ProgressView for Progress {
    fn rows_of(&self, w: usize, expanded: bool, asked: &[(String, String)]) -> Vec<String> {
        let mut rows = Vec::new();
        if self.level == Detail::Low {
            return rows;
        }
        for (title, summary) in [("Özet  ", &self.summary), ("İşlem ", &self.note)] {
            if summary.trim().is_empty() {
                continue;
            }
            let mut chunks = Vec::new();
            let mut line = String::new();
            let mut len = 0;
            let room = w.saturating_sub(10).max(4);
            for word in summary.split_whitespace() {
                if len != 0 {
                    if len + 1 + width(word) > room {
                        chunks.push(std::mem::take(&mut line));
                        len = 0;
                    } else {
                        line.push(' ');
                        len += 1
                    }
                }
                for c in word.chars() {
                    if len + cells(c) > room {
                        chunks.push(std::mem::take(&mut line));
                        len = 0;
                    }
                    line.push(c);
                    len += cells(c);
                }
            }
            chunks.push(line);
            let limit = if expanded {
                usize::MAX
            } else if self.level >= Detail::High {
                3
            } else {
                1
            };
            for (i, s) in chunks
                .iter()
                .skip(chunks.len().saturating_sub(limit))
                .enumerate()
            {
                rows.push(format!(
                    "  {} {}",
                    style(SKY, if i == 0 { title } else { "      " }),
                    style(DIM, s)
                ))
            }
        }
        let n = if expanded {
            HISTORY
        } else if self.level >= Detail::High {
            2
        } else {
            0
        };
        for s in self
            .finished
            .iter()
            .skip(self.finished.len().saturating_sub(n))
        {
            rows.push(format!(
                "  {}",
                style(if s.starts_with('×') { ROSE } else { DIM }, s)
            ))
        }
        let most = if expanded { usize::MAX } else { 2 };
        rows.extend(running(self, w, most, |_| true, asked));
        rows.into_iter().map(|s| clip(&s, w)).collect()
    }
}
/// The newest steps that still run, of those that `shown` takes by their name.
/// `asked` has the text of commands, by the names of their steps.
pub fn running(
    p: &Progress,
    w: usize,
    most: usize,
    shown: impl Fn(&str) -> bool,
    asked: &[(String, String)],
) -> Vec<String> {
    let active = p.active.iter().filter(|(id, _)| shown(id));
    let mut active = active.collect::<Vec<_>>();
    active.sort_by_key(|(_, t)| t.started);
    active.drain(..active.len().saturating_sub(most));
    let row = |(id, t): &(&String, &crate::progress::Tool)| {
        let text = asked.iter().find(|(of, _)| of == *id).map(|(_, text)| text);
        const RUNS: &str = " · Çalışıyor";
        let room = w.saturating_sub(4 + width(RUNS)).max(4);
        let what = clip(text.unwrap_or(&t.name), room);
        style(SKY, clip(&format!("  › {what}{RUNS}"), w))
    };
    active.iter().map(row).collect()
}

pub fn agents(
    items: &[huddlemux_core::agents::Agent],
    w: usize,
    h: usize,
    chosen: Option<usize>,
    details: bool,
) -> Vec<String> {
    let mut lines = vec![];
    let selected = chosen.unwrap_or(0).min(items.len());
    let more = if details && selected != 0 { 3 } else { 0 };
    let capacity = h.saturating_sub(more).max(1);
    let start = (selected + 1).saturating_sub(capacity);
    for idx in start..(start + capacity).min(items.len() + 1) {
        let here = chosen.is_some() && idx == selected;
        let mark = if here { "›" } else { " " };
        let title = if idx == 0 {
            "Ana ajan".into()
        } else {
            let a = &items[idx - 1];
            let mut right = a.status.label().to_owned();
            if w >= 80 {
                right.push_str(&format!(" · {} sn", a.millis() / 1000));
                if let Some(tokens) = a.tokens {
                    right.push_str(&format!(" · {tokens} token"))
                }
            }
            let title = if w >= 80 {
                format!("{} · {}", a.role, a.title)
            } else {
                a.title.clone()
            };
            let left = clip(&title, w.saturating_sub(width(&right) + 10).max(5));
            format!(
                "{} {left}  {right}",
                if idx == items.len() { "└" } else { "├" }
            )
        };
        let line = clip(&format!(" {mark} {title}"), w);
        lines.push(if here { style(MINT, line) } else { line });
        if idx == selected && more > 0 {
            let a = &items[idx - 1];
            let mut meta = format!("    {} · {} sn", a.role, a.millis() / 1000);
            if let Some(tokens) = a.tokens {
                meta.push_str(&format!(" · {tokens} token"))
            }
            if !a.model.is_empty() {
                meta.push_str(&format!(" · {}", a.model))
            }
            lines.push(clip(&meta, w));
            if let Some(note) = a.history.back() {
                lines.push(clip(&format!("    {note}"), w))
            }
            lines.push(clip(
                &format!(
                    "    {} · son güncelleme {} sn önce",
                    a.status.label(),
                    a.updated.elapsed().as_secs()
                ),
                w,
            ))
        }
    }
    lines.truncate(h);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;
    #[test]
    fn only_display_summaries_and_tool_metadata_reach_rows() {
        let mut p = Progress::new(Detail::High);
        for (method, event) in [
            ("item/reasoning/textDelta", r#"{"delta":"RAW"}"#),
            (
                "item/completed",
                r#"{"item":{"type":"reasoning","content":["RAW"],"summary":["Public summary"]}}"#,
            ),
            (
                "item/started",
                r#"{"item":{"type":"commandExecution","id":"cmd","command":"cargo test RAW"}}"#,
            ),
            (
                "item/commandExecution/outputDelta",
                r#"{"itemId":"cmd","delta":"RAW"}"#,
            ),
            (
                "item/completed",
                r#"{"item":{"id":"cmd","exitCode":7,"durationMs":90}}"#,
            ),
        ] {
            p.codex(method, &parse(event.as_bytes()).unwrap())
        }
        assert_eq!(p.summary, "Public summary");
        let out = p.rows(100, true).join("\n");
        for needle in ["Public summary", "cargo", "90 ms", "çıkış 7", "3 B"] {
            assert!(out.contains(needle), "{out}")
        }
        assert_eq!((p.failed, p.tools), (1, 1));
        assert!(!out.contains("RAW"))
    }
    #[test]
    fn a_running_command_can_say_what_it_is() {
        let mut p = Progress::new(Detail::Medium);
        p.start("a", "Bash");
        p.start("b", "Read");
        let asked = [("a".to_owned(), format!("npm run {}", "x".repeat(90)))];
        let rows = p.rows_of(60, false, &asked);
        assert!(
            rows[0].contains("npm run x") && rows[1].contains("Read"),
            "{rows:?}"
        );
        assert!(
            rows.iter()
                .all(|r| width(r) <= 60 && r.contains("Çalışıyor"))
        );
        // Elsewhere only the name is told.
        assert!(!p.rows(60, false).join("").contains("npm"));
        p.level = Detail::Low;
        assert!(p.rows_of(60, false, &asked).is_empty());
    }
    #[test]
    fn claude_stream_and_final_events_count_tools_once() {
        let mut p = Progress::new(Detail::High);
        for msg in [
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"RAW"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"c","name":"Read"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"c","name":"Read","input":{"file_path":"RAW"}}]}}"#,
            r#"{"type":"tool_progress","tool_use_id":"c","tool_name":"Read"}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"c","content":"RAW"}]}}"#,
            r#"{"type":"tool_use_summary","summary":"Read project files"}"#,
        ] {
            p.claude(&parse(msg.as_bytes()).unwrap())
        }
        assert_eq!((p.tools, p.failed, p.finished.len()), (1, 0, 1));
        let out = p.rows(80, true).join("\n");
        assert!(out.contains("Read project files") && !out.contains("RAW"));
    }
    #[test]
    fn levels_bound_transient_display_state() {
        let mut p = Progress::new(Detail::Low);
        p.summary_text("disabled");
        assert!(p.summary.is_empty() && p.rows(80, true).is_empty());
        p.level = Detail::Medium;
        p.summary_text(&"ağaç 🌿\u{202e}\x1b ".repeat(3000));
        assert!(
            p.summary.len() <= crate::progress::LIMIT + 3
                && !p.summary.contains(['\u{202e}', '\x1b'])
        );
        assert_eq!(p.rows(60, false).len(), 1);
        p.level = Detail::High;
        for i in 0..1000 {
            let id = i.to_string();
            p.start(&id, "Read");
            p.done(&id, false, None, None);
        }
        assert_eq!(p.finished.len(), HISTORY);
        assert_eq!(p.rows(60, false).len(), 5);
        assert!(p.rows(42, true).iter().all(|s| width(s) <= 42));
    }
}
