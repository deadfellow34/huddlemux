use crate::{
    chat::Chat,
    editor,
    paint::*,
    terminal::{self, Screen},
    transcript,
};
use huddlemux_core::{
    archive::{Archive, fold},
    chat::recap,
};
use std::{
    io::{self, Read},
    path::Path,
};
trait Render {
    fn render(&self, w: usize) -> Vec<String>;
}
impl Render for Archive {
    fn render(&self, w: usize) -> Vec<String> {
        match self.entries.get(self.current) {
            Some(m) => transcript::reader_rows(m.user && !recap(&m.text), &m.text, w),
            None => {
                let mut rows = vec!["  Bu bölümde eşleşen mesaj yok.".into()];
                if self.window + 1 < self.ends.len() {
                    rows.push("  ← ile daha eski kayıtlara bak.".into())
                }
                rows
            }
        }
    }
}

fn frame(data: &Archive, lines: &[String], w: usize, h: usize, scroll: usize) -> Vec<String> {
    let speaker = match data.entries.get(data.current) {
        Some(m) if recap(&m.text) => style(DIM, " ÖZET "),
        Some(m) if m.user => style(SEN, " SEN "),
        Some(_) => style(BOT, " HUDDLEMUX "),
        None => style(DIM, " Geçmiş "),
    };
    let query = if data.query.is_empty() {
        String::new()
    } else {
        format!(" · {}", data.query)
    };
    let index = if data.entries.is_empty() {
        0
    } else {
        data.current + 1
    };
    let provider = if w >= 58 {
        format!(" {}  · ", style(SKY, data.provider.to_string()))
    } else {
        String::new()
    };
    let left = if data.window + 1 < data.ends.len() {
        "‹"
    } else {
        ""
    };
    let right = if data.window > 0 { "›" } else { "" };
    let label = format!(
        " {speaker} {provider} {left}{index}/{}{right}{}",
        data.entries.len(),
        style(GOLD, query)
    );
    let range = format!(
        "  {}–{} / {} ",
        scroll + 1,
        (scroll + h).min(lines.len()),
        lines.len()
    );
    let mut out = vec![
        format!(
            "{}{}",
            pad(&label, w.saturating_sub(width(&range))),
            style(DIM, range)
        ),
        rule(w),
    ];
    out.extend(lines.iter().skip(scroll).take(h).map(|s| clip(s, w)));
    out.resize(h + 2, String::new());
    out.push(rule(w));
    let keys = if w >= 70 {
        " ←→ mesaj   ↑↓ satır   PgUp/PgDn sayfa   Home/End   Esc dön"
    } else {
        " ←→ mesaj  ↑↓ kaydır  q dön"
    };
    out.push(style(DIM, clip(keys, w)));
    out
}

fn browse(mut data: Archive) -> io::Result<()> {
    let mut screen = Screen::open()?;
    data.begin()?;
    let mut input = terminal::input(false);
    let (mut size, mut lines, mut offset) = ((0, 0), Vec::new(), 0usize);
    let (mut dirty, mut layout, mut paste) = (true, true, false);
    loop {
        let next = terminal::size();
        let (w, h) = (
            next.0.saturating_sub(1).max(1),
            next.1.saturating_sub(5).max(1),
        );
        if layout || next.0 != size.0 {
            let old_len = lines.len();
            lines = data.render(w);
            let mut hit = None;
            if !data.query.is_empty() {
                for (i, row) in lines.iter_mut().enumerate() {
                    // Match rendered words, excluding only our own color escapes.
                    let plain: String = units(row)
                        .filter(|(u, _)| !u.starts_with('\x1b'))
                        .map(|(u, _)| u)
                        .collect();
                    if fold(&plain).contains(&data.query) {
                        hit.get_or_insert(i);
                        *row = format!(
                            "{}{}",
                            style(GOLD, "❯"),
                            style(BOLD, plain.trim_start_matches(['│', '┃']))
                        );
                    }
                }
            }
            offset = if layout || old_len == 0 {
                hit.unwrap_or(0usize).saturating_sub(2)
            } else {
                offset.saturating_mul(lines.len()) / old_len
            };
            layout = false;
            dirty = true;
        }
        let max = lines.len().saturating_sub(h);
        offset = offset.min(max);
        if dirty || next != size {
            let mut view = frame(&data, &lines, w, h, offset);
            view.truncate(next.1);
            screen.paint(&view)?;
            dirty = false;
            size = next;
        }
        let mut buf = [0];
        if input.read(&mut buf)? == 0 {
            continue;
        }
        let k = if buf[0] == 27 {
            match editor::escape(&mut input)?.as_str() {
                "[200~" => {
                    paste = true;
                    continue;
                }
                "[201~" => {
                    paste = false;
                    continue;
                }
                "" => b'q',
                "[A" | "OA" => b'k',
                "[B" | "OB" => b'j',
                "[D" | "OD" => b'p',
                "[C" | "OC" => b'n',
                "[5~" => b'K',
                "[6~" => b'J',
                "[H" | "OH" => b'g',
                "[F" | "OF" => b'G',
                _ => continue,
            }
        } else {
            buf[0]
        };
        if paste {
            continue;
        }
        dirty = true;
        match k {
            b'q' | 3 | 4 | 15 => return Ok(()),
            b'j' => offset = (offset + 1).min(max),
            b'k' => offset = offset.saturating_sub(1),
            b'J' | b' ' => offset = (offset + h.saturating_sub(1).max(1)).min(max),
            b'K' => offset = offset.saturating_sub(h.saturating_sub(1).max(1)),
            b'g' => offset = 0,
            b'G' => offset = max,
            b'p' | b'n' => layout = data.step(k == b'p')?,
            _ => dirty = false,
        }
    }
}
pub fn open(path: &Path, chat: &Chat, query: &str) -> Result<(), String> {
    let mut data = Archive::new(path, chat, query).map_err(|e| format!("Geçmiş açılamadı. {e}"))?;
    if enabled() {
        return browse(data).map_err(|e| format!("Geçmiş okunamadı. {e}"));
    }
    data.begin().map_err(|e| e.to_string())?;
    for m in &data.entries {
        let speaker = match m.user {
            true if recap(&m.text) => "ÖZET",
            true => "SEN",
            false => "HUDDLEMUX",
        };
        crate::output(&format!("{speaker}  {}", m.text))?;
    }
    Ok(())
}
