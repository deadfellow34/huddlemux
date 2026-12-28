//! What a Codex chat offers after "/": a summary of itself, and its skills. All of it
//! is what the installed Codex says about itself.
use super::{Backend, Pipe, steer::Offers};
use crate::{
    json::{self, Value, quote},
    model::clean,
    picture::{self, Picture},
    stream::{CommandInfo, Event, Sink},
};
use std::{collections::HashSet, path::Path, time::Duration};

const LIST: &str = "skills/list";
/// The same word that Claude Code has for it.
const COMPACT: &str = "compact";
const SUMMARY: &str = "Konuşmayı özetler ve bağlamda yer açar";
/// Nobody waits long for the skills. Without them a chat goes on as well.
const WAIT: Duration = Duration::from_secs(4);
/// Enough to read what has come since the last turn.
const MOMENT: Duration = Duration::from_millis(50);
/// So many skills are known. A window shows no more commands than that.
const COUNT: usize = 255;
const NAME: usize = 80;
const PATH: usize = 4096;

struct Skill {
    name: String,
    path: String,
}
#[derive(Default)]
pub(super) struct Commands {
    skills: Vec<Skill>,
    /// What the window was told last.
    told: Vec<CommandInfo>,
    /// Codex has other skills by now.
    stale: bool,
    /// Its list did not come in time and still can.
    late: bool,
}
/// The first word after the slash, and what stands behind it.
fn split(text: &str) -> Option<(&str, &str)> {
    let line = text.strip_prefix('/')?;
    Some(line.split_at(line.find(char::is_whitespace).unwrap_or(line.len())))
}
/// Whether this is the reply to `skills/list`.
fn lists(v: &Value<'_>) -> bool {
    !v["method"].exists() && v["id"].text() == Pipe::name(LIST)
}
/// The skills in it, with how they are shown.
fn read(v: &Value<'_>) -> (Vec<Skill>, Vec<CommandInfo>) {
    let mut seen = HashSet::from([COMPACT.to_owned()]);
    let rows = v["result"]["data"].items().iter();
    let rows = rows.flat_map(|entry| entry["skills"].items());
    let row = |row: &Value<'_>| {
        let (name, path) = (row["name"].text(), row["path"].text());
        // It is called by one word, and goes back to Codex as it came.
        let fits = !name.is_empty()
            && name.chars().count() <= NAME
            && !name.contains([' ', '/', '\\'])
            && clean(name) == name
            && (1..=PATH).contains(&path.len())
            && !path.contains(char::is_control);
        if !fits || !row["enabled"].yes() || !seen.insert(name.to_owned()) {
            return None;
        }
        let words = [
            &row["interface"]["shortDescription"],
            &row["shortDescription"],
        ];
        let words = words.into_iter().map(Value::text).find(|s| !s.is_empty());
        let words = words.unwrap_or(row["description"].text());
        let (name, path) = (name.to_owned(), path.to_owned());
        let info = CommandInfo::told(&name, words, "");
        Some((Skill { name, path }, info))
    };
    rows.filter_map(row).take(COUNT).unzip()
}
impl Commands {
    /// Asks for the skills and tells the window what the chat offers.
    pub(super) fn load(
        &mut self,
        pipe: &mut Pipe,
        cwd: &Path,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        self.stale = false;
        let Offers {
            compact, skills, ..
        } = pipe.offers;
        if !compact && !skills {
            return Ok(());
        }
        if compact && self.told.is_empty() {
            self.told.push(CommandInfo::told(COMPACT, SUMMARY, ""))
        }
        if skills {
            let params = format!(r#"{{"cwds":[{}]}}"#, quote(&cwd.to_string_lossy()));
            let line = pipe.query_for(LIST, &params, out, WAIT)?;
            self.late = line.is_none();
            if let Some(v) = line.as_deref().and_then(json::parse) {
                self.take(&v)
            }
        }
        out.event(Event::Commands(self.told.clone()));
        Ok(())
    }
    /// Without a list the skills that are known still count.
    fn take(&mut self, reply: &Value<'_>) {
        self.late = false;
        if reply["result"].exists() {
            let (skills, told) = read(reply);
            self.skills = skills;
            self.told.retain(|c| c.name == COMPACT);
            self.told.extend(told)
        }
    }
    /// What Codex says between and during the turns. Without a window it is asked again.
    pub(super) fn see(&mut self, v: &Value<'_>, out: Option<&mut dyn Sink>) {
        match out.filter(|_| lists(v)) {
            Some(out) => {
                self.take(v);
                out.event(Event::Commands(self.told.clone()))
            }
            None => self.stale |= lists(v) || v["method"].text() == "skills/changed",
        }
    }
    /// A message in the blocks of the App Server. A skill that is called by its name
    /// goes along as itself, so that Codex does not have to guess.
    fn input(&self, text: &str, pictures: &[Picture]) -> Result<String, String> {
        let called = split(text).and_then(|(name, rest)| {
            let skill = self.skills.iter().find(|skill| skill.name == name)?;
            Some((skill, rest))
        });
        let Some((skill, rest)) = called else {
            return picture::codex(text, pictures);
        };
        let mut input = picture::codex(&format!("${}{rest}", skill.name), pictures)?;
        input.pop();
        let (name, path) = (quote(&skill.name), quote(&skill.path));
        input += &format!(r#",{{"type":"skill","name":{name},"path":{path}}}]"#);
        Ok(input)
    }
}
impl Backend {
    /// A message, or an order that Codex has a method of its own for.
    pub(super) fn codex_send(
        &mut self,
        text: &str,
        pictures: &[Picture],
        reply: &mut dyn Sink,
    ) -> Result<(), String> {
        if self.pipe.offers.compact
            && let Some((COMPACT, more)) = split(text)
        {
            return self.codex_compact(!more.trim().is_empty() || !pictures.is_empty(), reply);
        }
        let input = self.commands.input(text, pictures)?;
        self.codex_turn(Some(&input), reply)
    }
    /// Skills that came or went since the last message.
    pub(super) fn codex_skills(&mut self, out: &mut dyn Sink) -> Result<(), String> {
        if self.commands.stale {
            return self.commands.load(&mut self.pipe, &self.cwd, out);
        }
        if self.commands.late
            && let Some(line) = self.pipe.reply(out, MOMENT, &lists)?
            && let Some(v) = json::parse(&line)
        {
            self.commands.see(&v, Some(out))
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(skills: &str) -> Vec<u8> {
        format!(
            r#"{{"id":"x","result":{{"data":[{{"cwd":"/p","errors":[],"skills":[{skills}]}}]}}}}"#
        )
        .into_bytes()
    }
    fn skill(name: &str, more: &str) -> String {
        format!(
            r#"{{"name":{},"path":"/s/a/SKILL.md","enabled":true,"scope":"user","description":"Uzun açıklama"{more}}}"#,
            quote(name)
        )
    }

    #[test]
    fn only_skills_that_can_be_called_are_offered() {
        let rows = [
            skill("pdf", r#","interface":{"shortDescription":"PDF okur"}"#),
            skill("tablo", r#","shortDescription":"Tablo yapar""#),
            skill("eklenti:rapor", ""),
            skill("pdf", ""),
            // One of these would call something else.
            skill("compact", ""),
            skill("iki söz", ""),
            skill("gizli\u{202e}", ""),
            skill("../kaç", ""),
            skill(&"u".repeat(81), ""),
            r#"{"name":"kapalı","path":"/s","enabled":false,"description":""}"#.into(),
            r#"{"name":"yolsuz","enabled":true,"description":""}"#.into(),
        ];
        let read = |line: &[u8]| read(&json::parse(line).unwrap_or(Value::Null));
        let (skills, told) = read(&list(&rows.join(",")));
        let told: Vec<_> = told.iter().map(|c| (&*c.name, &*c.description)).collect();
        assert_eq!(
            told,
            [
                ("pdf", "PDF okur"),
                ("tablo", "Tablo yapar"),
                ("eklenti:rapor", "Uzun açıklama")
            ]
        );
        assert_eq!(skills.len(), 3);
        for line in ["", "nonsense", r#"{"id":"x","error":{"code":-32601}}"#] {
            assert!(read(line.as_bytes()).1.is_empty(), "{line}")
        }
        let many: Vec<_> = (0..1000).map(|n| skill(&format!("s{n}"), "")).collect();
        assert_eq!(read(&list(&many.join(","))).1.len(), COUNT);
    }

    #[test]
    fn a_skill_goes_along_as_itself_and_other_lines_as_text() {
        let mut commands = Commands::default();
        commands.take(&json::parse(&list(&skill("pdf", ""))).unwrap());
        let input = |text: &str| commands.input(text, &[]).unwrap();
        assert_eq!(
            input("/pdf rapor.pdf\nözetle"),
            r#"[{"type":"text","text":"$pdf rapor.pdf\nözetle","text_elements":[]},{"type":"skill","name":"pdf","path":"/s/a/SKILL.md"}]"#
        );
        assert!(input("/pdf").contains(r#""text":"$pdf""#));
        for text in ["pdf oku", "/pdfx oku", "/tmp/a.txt oku", " /pdf", "/"] {
            assert_eq!(input(text), picture::codex(text, &[]).unwrap(), "{text}")
        }
        // A later question that fails takes nothing away.
        commands.take(&json::parse(br#"{"id":"x","error":{"code":-32603}}"#).unwrap());
        assert!(
            commands
                .input("/pdf", &[])
                .unwrap()
                .contains(r#""type":"skill""#)
        );
    }
}
