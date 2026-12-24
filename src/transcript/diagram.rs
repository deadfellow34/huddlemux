//! Preserve two-dimensional text diagrams, including alignment across rows.
use crate::paint::*;

#[derive(Default, Clone, Copy)]
struct Column {
    // Every row must agree that this is redundant space or a repeated stroke.
    keep: bool,
    wide_tail: bool,
    cost: usize,
}
fn filler(unit: &str) -> bool {
    matches!(unit, " " | "─" | "━" | "═" | "-" | "=" | "╌" | "┄")
}
fn inspect(lines: &[String], w: usize) -> Vec<Column> {
    let mut cols = vec![Column::default(); w];
    for line in lines {
        let (mut x, mut prev) = (0, "");
        for (unit, n) in units(line) {
            if n == 0 {
                continue;
            }
            let c = &mut cols[x];
            c.keep |= unit != prev || !filler(unit);
            if !filler(unit) || !filler(prev) {
                c.cost += 1
            }
            if n == 2 {
                cols[x + 1].wide_tail = true;
                cols[x + 1].keep = true;
            }
            prev = unit;
            x += n;
        }
    }
    cols
}
fn compress(lines: &mut [String], w: usize, room: usize) -> usize {
    let cols = inspect(lines, w);
    let mut skip = vec![false; w];
    let mut gaps = Vec::new();
    let mut pos = 0;
    while pos < w {
        if cols[pos].keep {
            pos += 1;
            continue;
        }
        let start = pos;
        while pos < w && !cols[pos].keep {
            pos += 1
        }
        // Always retain the first character and another for legibility.
        if pos - start >= 2 {
            gaps.push((pos - start - 1, start))
        }
    }
    gaps.sort_unstable_by(|a, b| b.cmp(a));
    let mut remaining = w;
    for (len, start) in gaps {
        let cut = len.min(remaining - room);
        skip[start..start + cut].fill(true);
        remaining -= cut;
        if remaining == room {
            break;
        }
    }
    if remaining < w {
        for line in lines {
            let mut result = String::new();
            let mut x = 0;
            for (unit, n) in units(line) {
                if n == 0 || !skip[x] {
                    result.push_str(unit)
                }
                x += n;
            }
            *line = result
        }
    }
    remaining
}
pub(super) fn render(lines: &[String], w: usize) -> Vec<String> {
    let room = w.saturating_sub(3).max(2);
    let longest = lines.iter().map(|s| width(s)).max().unwrap_or(0);
    let paint = |s: &str| format!("  {}", style(CODE, s));
    if longest <= room {
        return lines.iter().map(|s| paint(s)).collect();
    }
    let indent = lines
        .iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.len() - s.trim_start_matches(' ').len())
        .min()
        .unwrap_or(0);
    let mut trimmed: Vec<_> = lines
        .iter()
        .map(|s| s.get(indent..).unwrap_or("").trim_end().to_owned())
        .collect();
    let mut size = trimmed.iter().map(|s| width(s)).max().unwrap_or(0);
    if size > room {
        size = compress(&mut trimmed, size, room)
    }
    if size <= room {
        return trimmed.iter().map(|s| paint(s)).collect();
    }

    // Pick shared cut points between nodes, never through a wide glyph.
    let cols = inspect(&trimmed, size);
    let mut bounds = vec![0];
    let mut at = 0;
    while at + room < size {
        let span = size - at;
        let panels = span.div_ceil(room);
        let ideal = at + span.div_ceil(panels);
        let min = (size - (panels - 1) * room).max(at + room / 3);
        let next = (min..=at + room)
            .filter(|&i| !cols[i].wide_tail)
            .min_by_key(|&i| (cols[i].cost, i.abs_diff(ideal)))
            .or_else(|| (at + 1..min).rev().find(|&i| !cols[i].wide_tail));
        at = next.unwrap_or(at + room);
        bounds.push(at);
    }
    bounds.push(size);
    let count = bounds.len() - 1;
    let mut panels = vec![Vec::new(); count];
    for line in &trimmed {
        let (mut x, mut part, mut start) = (0, 0, 0);
        let mut offset = 0;
        for (unit, n) in units(line) {
            if n > 0 && x >= bounds[part + 1] {
                panels[part].push(paint(&line[start..offset]));
                part += 1;
                start = offset;
            }
            offset += unit.len();
            x += n;
        }
        panels[part].push(paint(&line[start..]));
        for p in &mut panels[part + 1..] {
            p.push(String::new())
        }
    }
    let mut result = Vec::new();
    for (i, panel) in panels.into_iter().enumerate() {
        result.push(format!(
            "  {}",
            style(DIM, clip(&format!("↔ Şema  {}/{count}", i + 1), room))
        ));
        result.extend(panel);
    }
    result
}
