//! Commands that the assistant runs in the background, in the terminal: a line over the
//! message box, a part of the panel behind Ctrl+B, and `/shells`.
use crate::{paint::*, progress_view, time};
use huddlemux_core::{
    agents::{self, Agent},
    chores::{Chore, Shown},
};

const KEPT: &str = "Sohbet kapanınca durur";
const USAGE: &str = "/shells listeler, /shells N gösterir, /shells stop N durdurur.";
const SILENT: &str = "Henüz bir şey yazmadı.";
/// Lines of an output below the row of its command, and in answer to `/shells N`.
const BELOW: usize = 6;
const LAST: usize = 40;

fn age(chore: &Chore) -> String {
    time::elapsed(chore.since.elapsed().as_secs())
}
/// What still works beside the chat, in one line. Empty when nothing does.
pub fn beside(crew: &[Agent], left: &Shown, w: usize) -> String {
    let mut parts = Vec::new();
    if !crew.is_empty() {
        parts.push(agents::count(crew))
    }
    match left.rows() {
        [] if crew.is_empty() => return String::new(),
        [] => {}
        [(_, only)] if crew.is_empty() => {
            // The keys and the time are worth more than the end of a long command.
            let rest = format!("  ·  {} · Ctrl+B", age(only));
            let room = w.saturating_sub(width(&rest) + 13).max(8);
            let line = format!("  ● Arkada · {}{rest}", clip(&only.title, room));
            return style(SKY, clip(&line, w));
        }
        rows => parts.push(format!("{} komut arkada çalışıyor", rows.len())),
    }
    let mark = if left.rows().is_empty() { "" } else { "● " };
    style(
        SKY,
        clip(&format!("  {mark}{} · Ctrl+B", parts.join(" · ")), w),
    )
}
/// Where the panel begins: the main agent, or the first command when there are only those.
pub fn first(crew: usize) -> usize {
    usize::from(crew == 0)
}
/// The command at this place of the panel. The main agent and its sub-agents come first.
pub fn at(crew: usize, left: &Shown, place: usize) -> Option<&Chore> {
    let row = left.rows().get(place.checked_sub(crew + 1)?)?;
    Some(&row.1)
}
/// How the command can be ended, or why not by itself.
fn fate(chore: &Chore, left: &Shown) -> &'static str {
    match () {
        _ if left.ends(&chore.id) => "Durduruluyor",
        _ if chore.ends => "Ctrl+X durdur",
        _ => KEPT,
    }
}
/// The panel: the sub-agents, and below them the commands.
pub fn panel(
    crew: &[Agent],
    left: &Shown,
    (w, h): (usize, usize),
    place: usize,
    details: bool,
) -> Vec<String> {
    if left.rows().is_empty() {
        return progress_view::agents(crew, w, h, Some(place), details);
    }
    let place = place.min(crew.len() + left.rows().len());
    let mut below = vec![style(BOLD, clip("   Arkada çalışan komutlar", w))];
    // From where to where the chosen command goes.
    let (mut from, mut seen) = (0, 0);
    for (i, (_, chore)) in left.rows().iter().enumerate() {
        let here = place == crew.len() + 1 + i;
        let right = age(chore);
        let room = w.saturating_sub(width(&right) + 10).max(5);
        let mark = if here { "›" } else { " " };
        let line = clip(
            &format!(" {mark} ● {}  {right}", clip(&chore.title, room)),
            w,
        );
        below.push(if here { style(MINT, line) } else { line });
        if !here {
            continue;
        }
        from = below.len() - 1;
        if details {
            below.extend(wrapped(written(chore), w));
            below.extend(
                printed(chore, BELOW).map(|row| style(DIM, clip(&format!("     {row}"), w))),
            )
        }
        below.push(style(DIM, clip(&format!("     {}", fate(chore, left)), w)));
        seen = below.len()
    }
    // What is chosen stays in sight, and so does a part of the other list.
    let above = if crew.is_empty() {
        0
    } else if seen == 0 {
        h.saturating_sub(below.len().min(3)).max(h.div_ceil(2))
    } else {
        h.saturating_sub(below.len()).max(2.min(h / 3))
    };
    let mut rows = if above == 0 {
        Vec::new()
    } else {
        // The mark can be at a command.
        let chosen = (seen == 0).then_some(place);
        progress_view::agents(crew, w, above, chosen, details)
    };
    let room = h.saturating_sub(rows.len());
    let skip = seen.saturating_sub(room).min(from);
    rows.extend(below.into_iter().skip(skip).take(room));
    rows
}
/// All of a command, or what is known of it.
fn written(chore: &Chore) -> &str {
    match chore.command.is_empty() {
        true => &chore.title,
        false => &chore.command,
    }
}
/// The last lines that it has printed. None for one whose output nobody tells.
fn printed(chore: &Chore, lines: usize) -> impl Iterator<Item = String> {
    let told = chore.log.read().map(|told| match told.text.is_empty() {
        true => vec![SILENT.to_owned()],
        false => told.last(lines).map(str::to_owned).collect(),
    });
    told.unwrap_or_default().into_iter()
}
/// A whole command below its row, at most four lines of it.
fn wrapped(text: &str, w: usize) -> Vec<String> {
    let room = w.saturating_sub(6).max(8);
    let signs: Vec<char> = text.replace(['\n', '\t'], " ").chars().collect();
    let rows = signs.chunks(room).take(4);
    rows.map(|row| clip(&format!("     {}", row.iter().collect::<String>()), w))
        .collect()
}
/// `/shells` and `/shells stop N`: what is to be shown. `end` asks the assistant.
pub fn command(
    line: &str,
    left: &mut Shown,
    end: impl FnOnce(&str) -> Result<(), String>,
) -> Result<Vec<String>, String> {
    let words: Vec<_> = line.split_whitespace().skip(1).collect();
    match words.as_slice() {
        [] => Ok(list(left)),
        [number] if number.trim_start_matches('#').parse::<u32>().is_ok() => {
            Ok(shown(numbered(left, number)?))
        }
        ["stop", number] => {
            let chore = numbered(left, number)?;
            if !chore.ends {
                return Err(format!("Bu komut tek başına durdurulamıyor. {KEPT}."));
            }
            let chore = chore.clone();
            end(&chore.id)?;
            left.end(&chore.id);
            Ok(vec![format!("  Durduruluyor · {}", chore.title)])
        }
        _ => Err(USAGE.into()),
    }
}
fn numbered<'a>(left: &'a Shown, number: &str) -> Result<&'a Chore, String> {
    let number = number.trim_start_matches('#').parse::<u32>().ok();
    let row = left.rows().iter().find(|(n, _)| Some(*n) == number);
    let row = row.ok_or("Bu numarayla çalışan bir komut yok. /shells ile bak.")?;
    Ok(&row.1)
}
/// One command as a whole, and what it has printed last.
fn shown(chore: &Chore) -> Vec<String> {
    let mut lines = vec![format!("  {}  ·  {}", chore.title, age(chore))];
    if !chore.command.is_empty() {
        lines.extend(chore.command.lines().map(|row| format!("    {row}")))
    }
    let mut printed = printed(chore, LAST).peekable();
    if printed.peek().is_some() {
        lines.push("  Son çıktı".into());
        lines.extend(printed.map(|row| format!("    {row}")))
    }
    lines
}
fn list(left: &Shown) -> Vec<String> {
    if left.rows().is_empty() {
        return vec!["  Asistanın arkada çalıştırdığı komut yok.".into()];
    }
    let mut lines = vec!["  Asistanın arkada çalıştırdığı komutlar".to_owned()];
    for (number, chore) in left.rows() {
        let fate = match () {
            _ if left.ends(&chore.id) => "Durduruluyor".into(),
            _ if chore.ends => format!("/shells stop {number}"),
            _ => KEPT.into(),
        };
        lines.push(format!("  #{number}  {}", chore.title));
        lines.push(format!("      {}  ·  {fate}", age(chore)))
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn left(rows: &[(&str, bool)]) -> Shown {
        let since = Instant::now()
            .checked_sub(Duration::from_secs(720))
            .unwrap();
        let chore = |(title, ends): &(&str, bool)| Chore {
            since,
            ends: *ends,
            ..Chore::new(format!("id-{title}"), *title)
        };
        let mut left = Shown::default();
        left.tell(&rows.iter().map(chore).collect::<Vec<_>>());
        left
    }
    fn crew(n: usize) -> Vec<Agent> {
        let mut roster = agents::Roster::default();
        for i in 0..n {
            let line = format!(
                r#"{{"type":"system","subtype":"task_started","task_id":"t{i}","tool_use_id":"u{i}","task_type":"local_agent","description":"Ajan {i}"}}"#
            );
            roster.claude(&crate::json::parse(line.as_bytes()).unwrap());
        }
        assert_eq!(roster.rows.len(), n);
        roster.rows
    }

    #[test]
    fn a_line_says_what_runs_in_the_background() {
        assert_eq!(beside(&[], &Shown::default(), 80), "");
        let one = beside(&[], &left(&[("npm run dev", true)]), 80);
        for part in ["npm run dev", "12dk", "Ctrl+B"] {
            assert!(one.contains(part), "{one}")
        }
        let two = left(&[("npm run dev", true), ("cargo watch", true)]);
        assert!(beside(&[], &two, 80).contains("2 komut arkada çalışıyor"));
        let both = beside(&crew(1), &two, 80);
        assert!(both.contains(&agents::count(&crew(1))) && both.contains("2 komut arkada"));
        // Only sub-agents: the line of before.
        let agents = beside(&crew(1), &Shown::default(), 80);
        assert!(agents.contains("Ctrl+B") && !agents.contains("komut"));
        let long = left(&[(&"uzun ".repeat(60), true)]);
        for w in [20, 42, 80, 200] {
            let line = beside(&[], &long, w);
            assert!(width(&line) <= w, "{line}");
            assert!(w < 42 || line.contains("Ctrl+B"), "{line}")
        }
    }
    #[test]
    fn the_panel_shows_commands_below_the_agents_and_marks_one_row() {
        let commands = left(&[("npm run dev", true), ("agy bekler", false)]);
        for n in [0, 3] {
            let crew = crew(n);
            for place in first(n)..=n + 2 {
                for (w, h) in [(100, 20), (42, 6), (30, 3)] {
                    let rows = panel(&crew, &commands, (w, h), place, true);
                    let text = rows.join("\n");
                    assert!(rows.len() <= h, "{h}: {text}");
                    assert!(rows.iter().all(|r| width(r) <= w), "{text}");
                    assert_eq!(text.matches('›').count(), 1, "{n} {place} {h}: {text}");
                }
            }
        }
        let text = |place| panel(&[], &commands, (80, 20), place, false).join("\n");
        assert!(text(1).contains("Ctrl+X durdur"));
        assert!(text(2).contains(KEPT) && !text(2).contains("Ctrl+X"));
        // Without commands it is the panel of before.
        assert_eq!(
            panel(&crew(2), &Shown::default(), (80, 9), 1, true),
            progress_view::agents(&crew(2), 80, 9, Some(1), true)
        );
    }
    #[test]
    fn a_place_of_the_panel_is_an_agent_or_a_command() {
        let commands = left(&[("a", true), ("b", true)]);
        let title = |crew, place| at(crew, &commands, place).map(|c| c.title.as_str());
        assert_eq!(
            (title(0, 0), title(0, 1), title(0, 2)),
            (None, Some("a"), Some("b"))
        );
        assert_eq!(
            (title(2, 2), title(2, 3), title(2, 5)),
            (None, Some("a"), None)
        );
    }
    #[test]
    fn a_command_is_shown_as_a_whole_with_what_it_has_printed_last() {
        let file = std::env::temp_dir().join(format!("ortak-shells-{}", std::process::id()));
        let rows: String = (1..=50).map(|i| format!("satır {i}\n")).collect();
        std::fs::write(&file, rows).unwrap();
        let mut commands = Shown::default();
        commands.tell(&[
            Chore {
                command: "cd web\nnpm run dev".into(),
                log: huddlemux_core::chores::Log::File(file.clone()),
                ..Chore::new("a", "Sunucu")
            },
            Chore::new("b", "agy bekler"),
        ]);
        let none = |_: &str| -> Result<(), String> { panic!("nothing is ended") };
        let all = command("/shells 1", &mut commands, none).unwrap();
        assert!(all[0].contains("Sunucu") && all.contains(&"    npm run dev".into()));
        assert_eq!(all.last().unwrap(), "    satır 50");
        assert!(!all.contains(&"    satır 10".into()), "only the end of it");
        let other = command("/shells #2", &mut commands, none).unwrap();
        assert_eq!(other.len(), 1, "nobody tells more of it");
        assert!(command("/shells 7", &mut commands, none).is_err());
        let text = |details| panel(&[], &commands, (80, 20), 1, details).join("\n");
        let whole = text(true);
        assert!(whole.contains("cd web npm run dev") && whole.contains("satır 50"));
        assert!(!text(false).contains("satır 50"));
        std::fs::write(&file, "").unwrap();
        assert!(text(true).contains(SILENT));
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn a_command_is_ended_by_the_number_of_its_row() {
        let mut commands = left(&[("npm run dev", true), ("agy bekler", false)]);
        let none = |_: &str| -> Result<(), String> { panic!("nothing is ended") };
        let shown = command("/shells", &mut commands, none).unwrap().join("\n");
        assert!(shown.contains("#1  npm run dev") && shown.contains("/shells stop 1"));
        assert!(shown.contains("#2  agy bekler") && !shown.contains("/shells stop 2"));
        for (line, why) in [
            ("/shells stop 3", "numarayla"),
            ("/shells stop x", "numarayla"),
            ("/shells stop 2", "tek başına"),
            ("/shells stop", "/shells stop N"),
            ("/shells sil", "/shells stop N"),
        ] {
            let e = command(line, &mut commands, none).unwrap_err();
            assert!(e.contains(why), "{line}: {e}")
        }
        let mut asked = String::new();
        let end = |id: &str| {
            asked = id.into();
            Ok(())
        };
        command("/shells stop #1", &mut commands, end).unwrap();
        assert_eq!(asked, "id-npm run dev");
        let shown = command("/shells", &mut commands, none).unwrap().join("\n");
        assert!(shown.contains("Durduruluyor") && !shown.contains("/shells stop 1"));
        // Nobody was asked, so nothing is being ended.
        let mut commands = left(&[("npm run dev", true)]);
        let fails = |_: &str| Err("Bağlantı yok.".to_owned());
        assert!(command("/shells stop 1", &mut commands, fails).is_err());
        assert!(!commands.ends("id-npm run dev"));
        let empty = command("/shells", &mut Shown::default(), none).unwrap();
        assert!(empty[0].contains("yok"));
    }
}
