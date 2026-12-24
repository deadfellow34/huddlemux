//! Full-screen local reports. Keep input escapes and pasted text out of actions.
use crate::{
    editor,
    paint::*,
    terminal::{self, Screen},
};
use std::io::{self, Read};

#[derive(Default)]
pub struct Keys {
    paste: bool,
}
impl Keys {
    pub fn next(&mut self, input: &mut impl Read) -> io::Result<u8> {
        let mut b = [0];
        if input.read(&mut b)? == 0 {
            return Ok(0);
        }
        let k = if b[0] == 27 {
            match editor::escape(input)?.as_str() {
                "[200~" => {
                    self.paste = true;
                    0
                }
                "[201~" => {
                    self.paste = false;
                    0
                }
                "" => b'q',
                "[A" | "OA" => b'k',
                "[B" | "OB" => b'j',
                "[D" | "OD" => b'h',
                "[C" | "OC" => b'l',
                "[5~" => b'K',
                "[6~" => b'J',
                "[H" | "OH" => b'g',
                "[F" | "OF" => b'G',
                _ => 0,
            }
        } else {
            b[0]
        };
        Ok(if self.paste { 0 } else { k })
    }
}
fn portion(s: &str, left: usize, w: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    for (unit, n) in units(s) {
        col += n;
        if col > left + w {
            break;
        }
        if col > left {
            out.push_str(unit)
        }
    }
    out
}
pub fn show(title: &str, text: &str) -> Result<(), String> {
    let content = safe(text).replace('\t', "    ");
    if content.trim().is_empty() {
        return crate::output("Gösterilecek değişiklik yok.");
    }
    if !enabled() {
        return crate::output(content.trim_end_matches('\n'));
    }
    display(title, &content).map_err(|e| e.to_string())
}
fn display(title: &str, text: &str) -> io::Result<()> {
    let mut screen = Screen::open()?;
    let mut input = terminal::input(false);
    let mut keys = Keys::default();
    let mut blocks = Vec::new();
    let mut count = 0;
    let lines = text
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let color = if line.starts_with("diff --git ") {
                count = 0;
                SKY
            } else if line.starts_with("@@ ") {
                count += 1;
                blocks.push((i, count));
                LILAC
            } else if line.starts_with('+') {
                GREEN
            } else if line.starts_with('-') {
                ROSE
            } else {
                BODY
            };
            (line, color)
        })
        .collect::<Vec<_>>();
    let (mut top, mut left, mut dirty, mut size) = (0usize, 0usize, true, (0, 0));
    loop {
        let dim = terminal::size();
        let (w, h) = (dim.0.saturating_sub(1), dim.1.saturating_sub(4).max(1));
        let max = lines.len().saturating_sub(h);
        top = top.min(max);
        if dirty || size != dim {
            size = dim;
            let heading = format!(
                " {title}   ·   {}–{} / {}    ↔ {left}",
                top + 1,
                (top + h).min(lines.len()),
                lines.len()
            );
            let mut rows = vec![style(SKY, clip(&heading, w)), rule(w)];
            for (i, &(line, color)) in lines.iter().enumerate().skip(top).take(h) {
                let mark = if let Ok(j) = blocks.binary_search_by_key(&i, |x| x.0) {
                    format!("#{} ", blocks[j].1)
                } else {
                    String::new()
                };
                rows.push(style(
                    color,
                    clip(&format!("{mark}{}", portion(line, left, w)), w),
                ));
            }
            rows.resize(h + 2, String::new());
            rows.push(style(
                DIM,
                clip(" ↑↓ kaydır  ←→ yatay  n/p blok  PgUp/PgDn  q dön", w),
            ));
            rows.truncate(dim.1);
            screen.paint(&rows)?;
        }
        let key = keys.next(&mut input)?;
        dirty = match key {
            b'q' | 3 | 4 => return Ok(()),
            b'k' => {
                top = top.saturating_sub(1);
                true
            }
            b'j' => {
                top = (top + 1).min(max);
                true
            }
            b'K' => {
                top = top.saturating_sub(h);
                true
            }
            b'J' | b' ' => {
                top = (top + h).min(max);
                true
            }
            b'g' => {
                top = 0;
                left = 0;
                true
            }
            b'G' => {
                top = max;
                true
            }
            b'h' => {
                left = left.saturating_sub(8);
                true
            }
            b'l' => {
                left = (left + 8).min(text.len());
                true
            }
            b'n' | b'p' => {
                let hit = if key == b'n' {
                    blocks.iter().find(|e| e.0 > top)
                } else {
                    blocks.iter().rev().find(|e| e.0 < top)
                };
                if let Some(&(i, _)) = hit {
                    top = i;
                    left = 0;
                }
                true
            }
            _ => false,
        }
    }
}
