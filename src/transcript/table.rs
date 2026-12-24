//! Width-aware Markdown tables. Cells are wrapped before drawing the grid.
use super::{Lines, marks::inline};
use crate::paint::*;

pub(super) type Row = Vec<String>;

#[derive(Clone, Copy, Default)]
pub(super) enum Align {
    #[default]
    Left,
    Center,
    Right,
}

// Optional outer pipes, escaped pipes and backtick spans all occur in logs.
pub(super) fn parse(s: &str) -> Option<Row> {
    let text = s.trim();
    if !text.contains('|') || text.len() > 64 * 1024 {
        return None;
    }
    let mut s = text.strip_prefix('|').unwrap_or(text);
    let mut field = String::new();
    let mut row = Vec::new();
    let mut end_pipe = false;
    while !s.is_empty() {
        end_pipe = false;
        if let Some(rest) = s.strip_prefix('|') {
            row.push(field.trim().to_owned());
            if row.len() > 64 {
                return None;
            }
            field.clear();
            end_pipe = true;
            s = rest;
        } else if let Some(rest) = s.strip_prefix("\\|") {
            field.push('|');
            s = rest;
        } else if let Some(rest) = s.strip_prefix("\\\\") {
            field.push('\\');
            s = rest;
        } else if s.starts_with('`') {
            let n = s.bytes().take_while(|&c| c == b'`').count();
            let end = s[n..].find(&s[..n]).map_or(n, |pos| pos + 2 * n);
            field.push_str(&s[..end]);
            s = &s[end..];
        } else {
            let n = s.find(['|', '\\', '`']).unwrap_or(s.len()).max(1);
            field.push_str(&s[..n]);
            s = &s[n..];
        }
    }
    if !end_pipe {
        row.push(field.trim().to_owned())
    }
    (row.len() >= 2 && row.len() <= 64).then_some(row)
}

pub(super) fn separator(row: &Row) -> Option<Vec<Align>> {
    row.iter()
        .map(|cell| {
            let left = cell.starts_with(':');
            let right = cell.ends_with(':');
            let dashes = cell.strip_prefix(':').unwrap_or(cell);
            let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
            if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

pub(super) struct Table {
    pub head: Row,
    pub alignment: Vec<Align>,
    pub body: Vec<Row>,
}
fn wrap(s: &str, color: &str, n: usize) -> Vec<String> {
    let text = s
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n");
    let mut result = Vec::new();
    for line in text.split('\n') {
        let mut out = Lines::new(n);
        inline(line.trim(), color, &mut out);
        result.extend(out.finish())
    }
    result
}
fn aligned(text: &str, w: usize, align: Align) -> String {
    let space = w.saturating_sub(width(text));
    let before = match align {
        Align::Left => 0,
        Align::Center => space / 2,
        Align::Right => space,
    };
    format!("{}{text}{}", " ".repeat(before), " ".repeat(space - before))
}
fn rule_line(widths: &[usize], left: char, middle: char, right: char) -> String {
    let stroke = widths
        .iter()
        .map(|&w| "─".repeat(w + 2))
        .collect::<Vec<_>>()
        .join(&middle.to_string());
    format!("  {}", style(EDGE, format!("{left}{stroke}{right}")))
}
impl Table {
    fn widths(&self, room: usize) -> Option<Vec<usize>> {
        let available = room.checked_sub(self.head.len() * 3 + 1)?;
        let mut natural = vec![3; self.head.len()];
        let mut sizes = natural.clone();
        for row in std::iter::once(&self.head).chain(self.body.iter()) {
            for (i, value) in row.iter().enumerate() {
                for text in wrap(value, BODY, usize::MAX) {
                    let n = width(&text);
                    natural[i] = natural[i].max(n);
                    let word = text.split_whitespace().map(width).max().unwrap_or(0);
                    sizes[i] = sizes[i].max(n.min(word.clamp(7, 13)));
                }
            }
        }
        let mut left = available.checked_sub(sizes.iter().sum())?;
        // Give slack to the most constrained column. Short columns stop growing
        // at their content width so the description can use the rest.
        while left > 0 {
            let (i, need) = natural
                .iter()
                .zip(&sizes)
                .enumerate()
                .map(|(i, (n, w))| (i, n - w))
                .max_by_key(|p| p.1)?;
            if need == 0 {
                break;
            }
            sizes[i] += 1;
            left -= 1;
        }
        Some(sizes)
    }
    pub fn render(&self, w: usize) -> Vec<String> {
        // Two spaces of indentation and one speaker rail are outside the grid.
        let room = w.saturating_sub(3);
        let Some(sizes) = self.widths(room) else {
            return self.cards(room);
        };
        let mut rows = vec![rule_line(&sizes, '╭', '┬', '╮')];
        let edge = style(EDGE, "│");
        let mut prev_multi = false;
        for (idx, row) in std::iter::once(&self.head)
            .chain(self.body.iter())
            .enumerate()
        {
            let cells: Vec<_> = row
                .iter()
                .zip(&sizes)
                .map(|(value, &size)| wrap(value, if idx == 0 { SKY } else { BODY }, size))
                .collect();
            let height = cells.iter().map(Vec::len).max().unwrap_or(1);
            if idx == 1 || (idx > 1 && (height > 1 || prev_multi)) {
                rows.push(rule_line(&sizes, '├', '┼', '┤'))
            }
            for k in 0..height {
                let mut line = format!("  {edge}");
                for (i, parts) in cells.iter().enumerate() {
                    let text = parts.get(k).map_or("", String::as_str);
                    line.push(' ');
                    line.push_str(&aligned(text, sizes[i], self.alignment[i]));
                    line.push(' ');
                    line.push_str(&edge);
                }
                rows.push(line);
            }
            prev_multi = height > 1;
        }
        rows.push(rule_line(&sizes, '╰', '┴', '╯'));
        rows
    }
    fn cards(&self, room: usize) -> Vec<String> {
        let mut result = Vec::new();
        let labels: Vec<_> = self
            .head
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                if cell.is_empty() {
                    format!("Sütun {}", i + 1)
                } else {
                    wrap(cell, SKY, usize::MAX).join(" ")
                }
            })
            .collect();
        let key_width = labels
            .iter()
            .map(|s| width(s))
            .max()
            .unwrap_or(0)
            .min(room / 3);
        let rail = style(EDGE, "│");
        for i in 0..self.body.len().max(1) {
            let caption = format!("╭─ {} ", i + 1);
            result.push(format!(
                "  {}{}",
                style(LILAC, &caption),
                rule(room.saturating_sub(width(&caption)))
            ));
            for (j, key) in labels.iter().enumerate() {
                let value = self.body.get(i).map_or("", |r| r[j].as_str());
                if width(key) > key_width || room < 17 {
                    for label in wrap(&self.head[j], SKY, room.saturating_sub(2)) {
                        result.push(format!("  {rail} {label}"))
                    }
                    for line in wrap(value, BODY, room.saturating_sub(4)) {
                        result.push(format!("  {rail}   {line}"))
                    }
                } else {
                    let lines = wrap(value, BODY, room.saturating_sub(key_width + 4));
                    for (k, line) in lines.iter().enumerate() {
                        let label = if k == 0 { key.as_str() } else { "" };
                        result.push(format!("  {rail} {}  {line}", pad(label, key_width)))
                    }
                }
            }
        }
        result.push(format!(
            "  {}{}",
            style(EDGE, "╰"),
            rule(room.saturating_sub(1))
        ));
        result
    }
}
