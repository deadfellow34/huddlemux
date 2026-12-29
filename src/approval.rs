//! One-turn subscription permissions. A draft is never an approval response.
use crate::{
    editor,
    json::{self, Value},
    paint::*,
    terminal,
};
use std::io::{self, IsTerminal, Read, Write};

fn literal(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_control()
            || matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}')
        {
            out.extend(c.escape_default());
        } else {
            out.push(c)
        }
    }
    out
}

fn lines(text: &str, out: &mut Vec<(String, &'static str)>) {
    for line in text.split('\n') {
        let color = if line.starts_with('+') {
            GREEN
        } else if line.starts_with('-') {
            ROSE
        } else {
            CODE
        };
        out.push((literal(line), color));
    }
}

fn fields(data: &Value<'_>, out: &mut Vec<(String, &'static str)>) {
    match data {
        Value::Object(entries) if !entries.is_empty() => {
            for (name, value) in entries {
                let label = match name.as_ref() {
                    "command" => "Komut",
                    "cwd" => "Dizin",
                    "path" | "file_path" => "Dosya",
                    "reason" => "Gerekçe",
                    "description" => "Açıklama",
                    "old_string" => "Önce",
                    "new_string" => "Sonra",
                    "diff" => "Değişiklik",
                    _ => name.as_ref(),
                };
                out.push((literal(label), SKY));
                if name == "diff" && !value.text().is_empty() {
                    lines(value.text(), out)
                } else {
                    out.push((literal(&value.encode()), BODY))
                }
            }
        }
        Value::Array(entries) if !entries.is_empty() => {
            for entry in entries {
                fields(entry, out)
            }
        }
        other => out.push((literal(&other.encode()), BODY)),
    }
}

/// The rows of the prompt, or None when there is nothing to show. ACP agents
/// describe a step in lines of text, the other providers as JSON.
fn rows(detail: &str) -> Option<Vec<(String, &'static str)>> {
    let mut items = Vec::new();
    match json::parse(detail.as_bytes()) {
        Some(data) if data.exists() => fields(&data, &mut items),
        None if !detail.trim().is_empty() => lines(detail.trim_end(), &mut items),
        _ => return None,
    }
    Some(items)
}

fn wrap(fields: &[(String, &'static str)], w: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for (text, color) in fields {
        let mut line = String::new();
        let mut used = 0;
        for (unit, n) in units(text) {
            if used + n > w {
                rows.push(format!("  {}", style(color, &line)));
                line.clear();
                used = 0;
            }
            line.push_str(unit);
            used += n;
        }
        rows.push(format!("  {}", style(color, line)));
    }
    rows
}

pub(crate) struct PasteMode;
impl PasteMode {
    pub(crate) fn begin() -> io::Result<Self> {
        io::stdout().write_all(b"\x1b[?2004h")?;
        Ok(Self)
    }
}
impl Drop for PasteMode {
    fn drop(&mut self) {
        let _ = io::stdout()
            .write_all(b"\x1b[?2004l")
            .and_then(|_| io::stdout().flush());
    }
}

pub fn ask(action: &str, detail: &str) -> bool {
    if !enabled() || !io::stderr().is_terminal() || detail.len() > 8192 || action.trim().is_empty()
    {
        return false;
    }
    let Some(items) = rows(detail) else {
        return false;
    };
    let title = (style(GOLD, "İzin isteği"), literal(action));
    let result = prompt(title, &items, "Bir kez izin ver").unwrap_or(false);
    print(&[if result {
        style(MINT, "  ✓  Bu işleme izin verildi")
    } else {
        style(GOLD, "  ×  İzin verilmedi")
    }]);
    result
}

/// A plan that waits for a go-ahead, all of it.
pub fn plan(text: &str) -> bool {
    if !enabled() || !io::stderr().is_terminal() || text.trim().is_empty() {
        return false;
    }
    let mut items = Vec::new();
    lines(text.trim_end(), &mut items);
    let title = (style(GOLD, "Plan hazır"), String::new());
    let result = prompt(title, &items, "Planı uygula").unwrap_or(false);
    print(&[match result {
        true => style(MINT, "  ✓  Plan onaylandı"),
        false => style(GOLD, "  ×  Plan onaylanmadı"),
    }]);
    result
}

fn prompt(
    (kind, action): (String, String),
    items: &[(String, &'static str)],
    yes: &str,
) -> io::Result<bool> {
    let _raw = terminal::Guard::open()?;
    #[cfg(windows)]
    terminal::discard_pending()?;
    let _paste_mode = PasteMode::begin()?;
    let mut block = Block::default();
    let mut input = terminal::input(false);
    let (mut size, mut rows) = ((0, 0), Vec::new());
    let (mut offset, mut allow, mut paste, mut dirty) = (0usize, false, false, true);
    loop {
        let current = terminal::size();
        if current.0 < 25 || current.1 < 8 {
            return Ok(false);
        }
        if current != size {
            size = current;
            rows = wrap(items, size.0 - 3);
            dirty = true;
        }
        let page = size.1 - 6;
        let last = rows.len().saturating_sub(page);
        offset = offset.min(last);
        if dirty {
            let count = if last > 0 {
                format!(
                    "   {}–{}/{}",
                    offset + 1,
                    (offset + page).min(rows.len()),
                    rows.len()
                )
            } else {
                String::new()
            };
            let mut view = vec![
                format!(" {kind}  {}{}", style(BOLD, &action), style(DIM, count)),
                rule(size.0 - 1),
            ];
            view.extend(rows.iter().skip(offset).take(page).cloned());
            view.push(rule(size.0 - 1));
            let option = |yes: bool, text: &str| {
                if allow == yes {
                    style(ACTIVE, format!("❯ {text} "))
                } else {
                    style(DIM, format!("  {text} "))
                }
            };
            view.push(format!(
                " {} {}",
                option(false, "Reddet"),
                option(true, yes)
            ));
            let help = if last > 0 {
                " ↑↓ kaydır  ←→ seç  Enter onayla  Esc reddet"
            } else {
                " ←→ seç  Enter onayla  Esc reddet"
            };
            view.push(style(DIM, help));
            block.draw(view, 0, 0, false)?;
            dirty = false;
        }
        let mut byte = [0];
        if input.read(&mut byte)? == 0 {
            continue;
        }
        dirty = true;
        match byte[0] {
            27 => match editor::escape(&mut input)?.as_str() {
                "[200~" => {
                    paste = true;
                    allow = false
                }
                "[201~" => paste = false,
                _ if paste => {}
                "" => return Ok(false),
                "[C" | "OC" => allow = true,
                "[D" | "OD" => allow = false,
                "[A" => offset = offset.saturating_sub(1),
                "[B" => offset = (offset + 1).min(last),
                "[5~" => offset = offset.saturating_sub(page),
                "[6~" => offset = (offset + page).min(last),
                _ => allow = false,
            },
            _ if paste => {}
            13 | 10 => return Ok(allow),
            3 | 4 => return Ok(false),
            _ => allow = false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn details_preserve_command_spacing_and_escape_controls() {
        let mut items = Vec::new();
        fields(
            &json::parse(br#"{"command":"echo   42\n\u001b[2J","reason":"ok\u202e"}"#).unwrap(),
            &mut items,
        );
        let rows = wrap(&items, 18);
        assert!(
            rows.iter()
                .all(|r| width(r) <= 20 && !r.contains(['\x1b', '\u{202e}']))
        );
        assert!(rows.join("").contains("echo   42"));
        assert!(rows.join("").contains("Komut"));
    }

    #[test]
    fn what_comes_with_a_change_is_shown_below_it() {
        let detail = r#"[{"path":"a","diff":"+b"},{"environmentId":"uzak"}]"#;
        let shown = rows(detail).unwrap();
        let lines: Vec<_> = shown.iter().map(|(line, _)| line.as_str()).collect();
        assert_eq!(
            lines,
            [
                "Dosya",
                "\"a\"",
                "Değişiklik",
                "+b",
                "environmentId",
                "\"uzak\""
            ]
        );
    }

    #[test]
    fn a_step_of_an_acp_agent_is_shown_as_its_text() {
        let text = "Dosyayı düzenle\n--- a\n-eski\u{202e}\n+yeni\n {\"path\":\"a\"}\n\n";
        let shown = rows(text).unwrap();
        let lines: Vec<_> = shown.iter().map(|(line, _)| line.as_str()).collect();
        assert_eq!(
            lines,
            [
                "Dosyayı düzenle",
                "--- a",
                "-eski\\u{202e}",
                "+yeni",
                " {\"path\":\"a\"}"
            ]
        );
        assert_eq!((shown[2].1, shown[3].1), (ROSE, GREEN));
        // JSON keeps its labelled rows, and nothing at all is no request.
        assert_eq!(rows(r#"{"command":"ls"}"#).unwrap()[0].0, "Komut");
        assert_eq!(rows("{}").unwrap()[0].0, "{}");
        for empty in ["", " \n", "null"] {
            assert!(rows(empty).is_none());
        }
    }
}
