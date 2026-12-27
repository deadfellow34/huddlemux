//! The end of a stored chat as the highest level showed it while it ran.
use super::{
    depth::Aside,
    page::{self, Part},
};
use crate::paint::*;
use huddlemux_core::archive::story;

/// Messages of the user that are shown, with all that came after them.
const TURNS: usize = 2;
/// Thoughts and steps of them. A long turn has hundreds.
const ASIDES: usize = 40;

fn aside(part: &story::Part) -> Option<Aside> {
    Some(match part {
        story::Part::Text(_) | story::Part::Stopped => return None,
        story::Part::Thought(text) => Aside::thought(text),
        story::Part::Remark(text) => Aside::remark(text),
        story::Part::Plan(rows) => Aside::remark(super::current(rows)),
        story::Part::Step(tool) => Aside::step(tool, tool.duration),
    })
}
/// What is written of these entries, under the name of the assistant.
fn parts(entries: &[story::Entry], name: &str) -> Vec<Part> {
    let users = entries.iter().enumerate().filter(|(_, e)| e.user);
    let first = users.rev().nth(TURNS - 1).map_or(0, |(i, _)| i);
    let entries = &entries[first..];
    let asides = entries.iter().filter(|e| aside(&e.part).is_some()).count();
    let mut left = asides.saturating_sub(ASIDES);
    let mut out = Vec::new();
    if left > 0 {
        let note = format!("  … Bu mesajların önceki {left} adımı gösterilmedi");
        out.push(Part::Rows(vec![String::new(), style(DIM, note)]))
    }
    let mut named = false;
    for e in entries {
        let aside = aside(&e.part);
        if aside.is_some() && left > 0 {
            left -= 1;
            continue;
        }
        if !e.user && !std::mem::replace(&mut named, true) {
            out.push(Part::Label(name.into()))
        }
        out.push(match (&e.part, aside) {
            (_, Some(aside)) => Part::Aside(aside),
            (story::Part::Stopped, _) => Part::Rows(vec![style(DIM, "Yanıt durduruldu.")]),
            (story::Part::Text(text), _) if e.user => {
                named = false;
                Part::User(text.trim_matches('\n').into())
            }
            (story::Part::Text(text), _) => {
                // An empty line keeps the next step apart.
                let lines = safe(text.trim_matches('\n')) + "\n\n";
                Part::Answer(lines.lines().map(String::from).collect())
            }
            _ => continue,
        })
    }
    out
}
/// Writes the last messages of a chat with their thoughts and steps. False when the log
/// has none.
pub fn retold(entries: &[story::Entry], name: &str) -> bool {
    let parts = parts(entries, name);
    let told = !parts.is_empty();
    parts.into_iter().for_each(page::write);
    page::complete();
    told
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::stream::Tool;

    fn entry(user: bool, part: story::Part) -> story::Entry {
        story::Entry {
            user,
            part,
            at: None,
            pictures: 0,
            sent: vec![],
            mark: None,
        }
    }
    fn step(n: usize) -> story::Entry {
        let tool = Tool {
            kind: "Bash".into(),
            status: "Tamamlandı".into(),
            input: format!("komut{n}"),
            output: format!("sonuç{n}\u{1b}[2J"),
            ..Tool::default()
        };
        entry(false, story::Part::Step(Box::new(tool)))
    }
    fn text(user: bool, text: &str) -> story::Entry {
        entry(user, story::Part::Text(text.into()))
    }
    fn rows(entries: &[story::Entry]) -> Vec<String> {
        let parts = parts(entries, "Claude");
        let rows = parts.iter().flat_map(|part| page::shown(part, 60));
        rows.filter(|row| !row.trim_matches(['│', ' ']).is_empty())
            .collect()
    }

    #[test]
    fn the_last_two_messages_come_with_their_steps() {
        let entries = [
            text(true, "eski"),
            step(0),
            text(true, "bir"),
            entry(false, story::Part::Thought("Bakayım.".into())),
            step(1),
            text(false, "Yanıt **bir**\n"),
            step(2),
            text(true, "iki"),
            entry(
                false,
                story::Part::Plan(vec!["Tamamlandı · Oku".into(), "Sürüyor · Yaz".into()]),
            ),
        ];
        let rows = rows(&entries);
        let rows: Vec<_> = rows
            .iter()
            .map(|r| r.trim_end_matches('─').trim_end())
            .collect();
        assert_eq!(
            rows,
            [
                "  SEN",
                "┃ bir",
                "  HUDDLEMUX  Claude",
                "│  ∴ Bakayım.",
                "│  ✓ Bash",
                "│    komut1",
                "│      sonuç1[2J",
                "│  Yanıt bir",
                "│  ✓ Bash",
                "│    komut2",
                "│      sonuç2[2J",
                "  SEN",
                "┃ iki",
                "  HUDDLEMUX  Claude",
                "│  › Sürüyor · Yaz"
            ]
        );
    }
    #[test]
    fn a_long_turn_keeps_its_last_steps_and_says_how_many_are_missing() {
        let mut entries = vec![text(true, "soru")];
        entries.extend((0..100).map(step));
        entries.push(text(false, "bitti"));
        let rows = rows(&entries).join("\n");
        assert!(rows.contains("önceki 60 adımı gösterilmedi"));
        assert!(!rows.contains("komut59\n") && rows.contains("komut60\n"));
        assert!(rows.contains("soru") && rows.ends_with("bitti"));
        assert!(super::parts(&[], "Claude").is_empty());
    }
}
