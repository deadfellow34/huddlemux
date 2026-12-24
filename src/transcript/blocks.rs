//! Shared streaming/layout state for replayed and live assistant messages.
use super::{
    Markdown,
    code::Fence,
    continued, marks,
    table::{self, Align, Table},
};

const MAX_ROWS: usize = 96;
const MAX_BYTES: usize = 64 * 1024;
/// So long a paragraph waits for the end of a mark.
const MAX_WORDS: usize = 4 * 1024;

enum Pending {
    Candidate(String, table::Row),
    Table(Table),
    Drawing(Vec<String>),
    /// Lines with a mark that may be closed in the next one.
    Words(String),
}
#[derive(Default)]
pub(super) struct Renderer {
    prose: Markdown,
    pending: Option<Pending>,
    bytes: usize,
    // Avoid re-laying out an unchanged block on every spinner tick.
    cached: Option<(usize, Vec<String>)>,
}

fn drawing(line: &str) -> bool {
    let s = line.trim_start();
    s.starts_with([
        '┌', '└', '┏', '┗', '╭', '╰', '╔', '╚', '├', '┣', '╠', '│', '┃', '║', '┬', '┴', '┼',
    ]) || s.starts_with("+--")
        || s.starts_with("+==")
        || s.contains("──")
        || s.contains("━━")
        || s.contains("══")
        || s.contains("-->")
        || matches!(s.trim(), "▲" | "▼" | "↓" | "↑" | "|" | "v")
}

impl Renderer {
    pub fn in_code(&self) -> bool {
        self.prose.fence.is_some()
    }
    fn layout(&self, w: usize) -> Vec<String> {
        match self.pending.as_ref() {
            Some(Pending::Table(t)) => t.render(w),
            Some(Pending::Candidate(s, _)) => self.prose.clone().line(s, w),
            Some(Pending::Drawing(lines)) => super::diagram::render(lines, w),
            Some(Pending::Words(s)) => self.prose.clone().line(s, w),
            None => Vec::new(),
        }
    }
    pub fn end(&mut self, w: usize) -> Vec<String> {
        let result = match (self.cached.take(), &self.pending) {
            // Not a copy: the prose remembers its list.
            (_, Some(Pending::Words(s))) => self.prose.line(s, w),
            (Some((size, rows)), _) if size == w => rows,
            _ => self.layout(w),
        };
        self.pending = None;
        self.bytes = 0;
        result
    }
    pub fn preview(&mut self, s: &str, w: usize, max: usize) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(Pending::Words(before)) = &self.pending {
            if let Some(more) = continued(before, s).filter(|_| !self.other(s)) {
                return self.arriving(&format!("{before}\n{more}"), w);
            }
            out = self.arriving(before, w)
        } else if self.pending.is_some() {
            if self.cached.as_ref().is_none_or(|(size, _)| *size != w) {
                self.cached = Some((w, self.layout(w)));
            }
            if let Some((_, rows)) = &self.cached {
                out.extend_from_slice(&rows[rows.len().saturating_sub(max)..]);
            }
            // Never paint half a table row or a half-parsed delimiter.
            if !matches!(self.pending, Some(Pending::Candidate(..)))
                || s.contains('|')
                || s.trim_start().starts_with(['-', ':'])
            {
                return out;
            }
        }
        if !s.is_empty() && (self.in_code() || !s.trim_start().starts_with('|')) {
            out.extend(self.arriving(s, w))
        }
        out
    }
    fn arriving(&self, s: &str, w: usize) -> Vec<String> {
        let mut prose = self.prose.clone();
        if self.in_code() || Fence::open(s).is_some() {
            return prose.line(s, w);
        }
        prose.line(&marks::closed(s), w)
    }
    /// A line that is laid out together with its neighbours.
    fn other(&self, s: &str) -> bool {
        s.contains('|') || self.art(s)
    }
    fn art(&self, s: &str) -> bool {
        self.prose.fence.as_ref().is_none_or(Fence::draws) && drawing(s)
    }
    fn words(&mut self, s: &str, w: usize) -> Vec<String> {
        if self.prose.goes_on(s) {
            self.pending = Some(Pending::Words(s.into()));
            return Vec::new();
        }
        self.prose.line(s, w)
    }
    pub fn line(&mut self, s: &str, w: usize) -> Vec<String> {
        // Plain paragraphs are by far the most frequent input. Avoid allocating
        // a second copy for the block detector when no layout is pending.
        if self.pending.is_none() && !self.other(s) {
            return self.words(s, w);
        }
        let other = self.other(s);
        if let Some(Pending::Words(text)) = &mut self.pending {
            if let Some(more) = continued(text, s).filter(|_| !other) {
                text.push('\n');
                text.push_str(more);
                if text.len() < MAX_WORDS && marks::unclosed(text).is_some() {
                    return Vec::new();
                }
                return self.end(w);
            }
            let mut ready = self.end(w);
            ready.extend(self.line(s, w));
            return ready;
        }
        let text = s.replace('\t', "    ");
        let s = text.as_str();
        let mut ready = Vec::new();
        let mut parsed = if self.in_code() {
            None
        } else {
            table::parse(s)
        };
        let art = self.art(s);
        if let Some(pending) = &mut self.pending {
            match pending {
                Pending::Candidate(raw, head) => {
                    if let Some(row) = &parsed
                        && row.len() == head.len()
                    {
                        let align = table::separator(row);
                        let outer = |s: &str| s.trim().starts_with('|') && s.trim().ends_with('|');
                        if align.is_some() || (outer(raw) && outer(s)) {
                            let body = if align.is_none() {
                                vec![row.clone()]
                            } else {
                                Vec::new()
                            };
                            let alignment = align.unwrap_or_else(|| vec![Align::Left; head.len()]);
                            self.pending = Some(Pending::Table(Table {
                                head: std::mem::take(head),
                                alignment,
                                body,
                            }));
                            self.bytes += s.len();
                            self.cached = None;
                            return ready;
                        }
                    }
                }
                Pending::Table(t) => {
                    if let Some(row) = &mut parsed
                        && row.len() <= t.head.len()
                        && table::separator(row).is_none()
                    {
                        if t.body.len() >= MAX_ROWS || self.bytes + s.len() > MAX_BYTES {
                            ready = t.render(w);
                            t.body.clear();
                            self.bytes = 0;
                        }
                        row.resize(t.head.len(), String::new());
                        t.body.push(std::mem::take(row));
                        self.bytes += s.len();
                        self.cached = None;
                        return ready;
                    }
                }
                Pending::Drawing(lines) => {
                    let continued = art
                        || s.trim_start().starts_with('|')
                        || (s.starts_with(' ')
                            && !s.trim().is_empty()
                            && !s.trim_start().starts_with("```")
                            && !s.trim_start().starts_with("~~~"));
                    if continued && lines.len() < MAX_ROWS && self.bytes + s.len() <= MAX_BYTES {
                        self.bytes += s.len();
                        lines.push(text);
                        self.cached = None;
                        return ready;
                    }
                }
                Pending::Words(_) => (),
            }
            ready = self.end(w);
        }
        if art && s.len() <= 8192 && !s.trim_start().starts_with('|') {
            self.bytes = s.len();
            self.pending = Some(Pending::Drawing(vec![text]));
        } else if let Some(row) = parsed {
            self.bytes = s.len();
            self.pending = Some(Pending::Candidate(text, row))
        } else {
            ready.extend(self.words(s, w));
        }
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::width;

    fn render(src: &str, w: usize) -> Vec<String> {
        let mut md = Renderer::default();
        let mut out = Vec::new();
        for line in src.lines() {
            out.extend(md.line(line, w))
        }
        out.extend(md.end(w));
        out
    }

    const TABLE: &str = "| Model | Haftalık | Sonuç | Durum |\n|:---|---:|:---|:---:|\n| **Codex** | 5 | `a|b` ve x\\|y | ✅ |\n| Sonnet | 125 | Uzun açıklama<br>İkinci satır ve 界 | ✓ |";
    #[test]
    fn grid_borders_are_aligned_and_values_never_overlap() {
        for w in 20..132 {
            let out = render(TABLE, w);
            assert!(out.iter().all(|s| width(s) < w), "{w} {out:?}");
            let txt = out.join("\n");
            assert!(!txt.contains("---") && !txt.contains("**") && !txt.contains("<br>"));
            for key in ["Codex", "Sonnet", "5", "125", "a|b", "x|y", "界", "✅"] {
                assert!(txt.contains(key), "{key} {w} {txt}")
            }
            if txt.contains('┬') {
                assert!(out.iter().all(|s| width(s) == width(&out[0])), "{out:?}");
                let column = |s: &str, needle: &str| width(&s[..s.find(needle).unwrap()]);
                let end = |needle: &str| {
                    column(out.iter().find(|s| s.contains(needle)).unwrap(), needle) + width(needle)
                };
                assert_eq!(end("5"), end("125"));
            } else {
                assert_eq!(txt.matches("Model").count(), 2, "{txt}");
            }
        }
    }
    #[test]
    fn final_block_and_resize_match_completed_history() {
        let mut md = Renderer::default();
        for s in TABLE.lines() {
            assert!(md.line(s, 99).is_empty());
        }
        let a = md.preview("| Tas", 99, 64);
        let b = md.preview("", 31, 64);
        assert_eq!(a, render(TABLE, 99));
        assert_eq!(b, render(TABLE, 31));
        assert_eq!(md.end(31), b);
        assert!(md.end(99).is_empty())
    }
    #[test]
    fn code_literals_and_ordinary_pipes_stay_intact() {
        let code = "```rust\n| model | value |\n| --- | --- |\n```\ncat file | head";
        let text = render(code, 80).join("\n");
        assert!(text.contains("| --- | --- |") && text.contains("cat file | head"));
        assert!(!text.contains("┬"));
        let text = render("Model | Sonuç\n:--- | ---:\nİlk | 33\n\nBitti", 55).join("\n");
        assert!(text.contains("┬") && text.ends_with("Bitti"));
    }
    #[test]
    fn ragged_rows_stay_inside_the_grid_and_a_single_pipe_is_prose() {
        let rows = render(
            "| A | B | C |\n|---|---|---|\n| 1 | 2 |\n| 3 | 4 | 5 |\n",
            55,
        );
        assert!(rows.iter().all(|s| width(s) == width(&rows[0])));
        assert!(rows.iter().any(|s| s.contains("│ 2   │     │")));
        assert_eq!(render("cat a | grep b", 55), ["  cat a | grep b"]);
    }
    #[test]
    fn long_tables_repeat_headers_without_dropping_or_repeating_data() {
        let mut src = String::from("| # | Değer |\n| --- | --- |\n");
        for i in 0..253 {
            src.push_str(&format!("| {i} | cell-{i:03} |\n"))
        }
        let body = render(&src, 77).join("\n");
        assert_eq!(body.matches("Değer").count(), 3);
        for i in 0..253 {
            assert_eq!(body.matches(&format!("cell-{i:03}")).count(), 1)
        }
    }
    #[test]
    fn a_mark_goes_on_in_the_next_line() {
        let text = "Bu **kalın\nsöz** bitti\n> *eğik\n> söz*\n- a **b\n- c** d\n**açık\n\nson";
        let rows = render(text, 60);
        let want = [
            "  Bu kalın",
            "  söz bitti",
            "  ▏  eğik",
            "  ▏  söz",
            "  •  a **b",
            "  •  c** d",
            "  **açık",
            "  ",
            "  son",
        ];
        assert_eq!(rows, want);
        let mut md = Renderer::default();
        assert!(md.line("Bu **kalın", 60).is_empty());
        assert_eq!(md.preview("", 60, 9), ["  Bu kalın"]);
        assert_eq!(md.preview("söz ve", 60, 9), ["  Bu kalın", "  söz ve"]);
        assert_eq!(md.preview("- söz", 60, 9), ["  Bu kalın", "  •  söz"]);
        assert_eq!(md.line("söz** *a*", 60), ["  Bu kalın", "  söz a"]);
        assert!(md.end(60).is_empty());
    }
    #[test]
    fn a_difference_with_drawn_lines_stays_a_block() {
        let rows = render("```diff\n+-- yeni\n-->\n```\n```\n├── src\n```", 60);
        assert_eq!(rows[1..3], ["  │  +-- yeni", "  │  -->"]);
        assert_eq!(rows[5], "  ├── src");
    }
    #[test]
    fn diagrams_shrink_gaps_then_split_between_nodes() {
        let art = "  ┌──────────┐       ┌────────────┐\n  │  Ortak   │──────►│ Sağlayıcı  │\n  └──────────┘       └────────────┘";
        for w in 21..70 {
            let lines = render(art, w);
            let body = lines.join("\n");
            assert!(lines.iter().all(|s| width(s) < w), "{w} {lines:?}");
            assert!(
                body.contains("Ortak") && body.contains("Sağlayıcı"),
                "{w} {body}"
            );
            if w >= 32 {
                assert_eq!(lines.len(), 3);
                assert_eq!(width(&lines[0]), width(&lines[1]));
                assert_eq!(width(&lines[1]), width(&lines[2]));
            }
        }
    }
}
