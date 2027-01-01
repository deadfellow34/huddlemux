//! What runs beside an answer, as a window hears of it and ends it: the sub-agents and the
//! commands that the assistant went on without. Only the window of the user asks here. A phone
//! and the disk never get the words of a command.
use super::*;
use crate::chores::{Chore, alias, log, pages};

/// In the hello of a host that tells of the commands and takes the name of one with
/// `END_AGENT`.
pub const FEATURE: &str = "chores-v1";
/// The question for all of one command and for what it has printed.
pub const LOG: &str = "chore-log-v1";
/// More than that is not sent. A frame has to hold it.
const PRINTED: usize = 24 * 1024;
/// Commands whose last words can still be read after their end.
const ENDED: usize = 8;

/// The window gets a name that says nothing. The own one stays on this computer.
fn name(chore: &Chore) -> String {
    alias(&chore.id)
}
/// A field for a poll. The words go to a window that wants to see what is in the steps.
pub(super) fn field(rows: &[Chore], pages: &pages::Pages, steps: Option<Steps>) -> String {
    let words = steps.is_some_and(|steps| steps != Steps::Names);
    let row = |c: &Chore| {
        // The address can hold a word that opens the page, so it goes the way of the words.
        let page = pages.of(&c.id).filter(|_| words);
        let page = page.map_or_else(String::new, |url| format!(r#","page":{}"#, quote(url)));
        let later = if c.planned { r#","planned":true"# } else { "" };
        format!(
            r#"{{"id":"{}","title":{},"age":{},"ends":{},"workflow":{}{later}{page}}}"#,
            name(c),
            quote(if words { &c.title } else { "" }),
            c.since.elapsed().as_secs(),
            c.ends,
            c.workflow
        )
    };
    match rows {
        [] => String::new(),
        rows => {
            let rows: Vec<_> = rows.iter().take(crate::chores::MAX).map(row).collect();
            format!(r#""chores":[{}],"#, rows.join(","))
        }
    }
}
impl State {
    /// These run now.
    pub(super) fn leaves(&mut self, rows: Vec<Chore>) {
        let old = std::mem::replace(&mut self.left, rows);
        for row in old.into_iter().filter(|row| row.log != log::Log::None) {
            if self.left.iter().any(|c| c.id == row.id) {
                continue;
            }
            if self.ended.len() >= ENDED {
                self.ended.pop_front();
            }
            self.ended.push_back(row)
        }
    }
    /// How this computer names what the window wants to end. None when it cannot be ended.
    fn named(&self, v: &Value<'_>) -> Option<String> {
        if v["chore"].exists() {
            let mut rows = self.left.iter().filter(|c| c.ends);
            let row = rows.find(|c| name(c) == v["chore"].text())?;
            return Some(row.id.clone());
        }
        let number = v["agent"].number()?;
        let row = self.agents.iter().find(|a| a.number == number)?;
        let live = row.status.live() && !row.handle().is_empty() && row.flow().is_empty();
        live.then(|| row.handle().to_owned())
    }
}
impl Slot {
    /// Looks which pages the servers in the background have named meanwhile.
    pub(super) fn look_for_pages(&self) {
        let due = self.progress.lock().map(|mut s| {
            let s = &mut *s;
            s.pages.due(&s.left)
        });
        let due = due.unwrap_or_default();
        if due.is_empty() {
            return;
        }
        // Nobody waits for the disk behind the lock.
        let read = |(id, log): (String, _)| (id, pages::named(&log));
        let found: Vec<_> = due.into_iter().map(read).collect();
        if let Ok(mut s) = self.progress.lock() {
            for (id, page) in found {
                s.pages.found(&id, page);
            }
        }
    }
    /// The chat went on with something else, and what still works does so for that.
    #[cfg(unix)]
    pub(in crate::remote::bridge) fn goes_on_elsewhere(&mut self) {
        if let Ok(mut s) = self.progress.lock() {
            s.beside = Beside::Nothing;
            s.left.clear();
            s.servers.clear();
            s.agents.iter_mut().for_each(crate::agents::Agent::lost)
        }
    }
    /// All of one command and the end of what it has printed. The window asks for it when the
    /// user looks at that command.
    pub(in crate::remote::bridge) fn tell_chore(&self, v: &Value<'_>) -> Result<String, String> {
        let asked = v["chore"].text();
        let state = self.progress.lock().map_err(|_| STALE)?;
        let mut rows = state.left.iter().chain(state.ended.iter().rev());
        let row = rows.find(|c| name(c) == asked);
        let row = row.ok_or(STALE)?.clone();
        drop(state);
        let Some(told) = row.log.read() else {
            return Ok(format!(r#"{{"command":{}}}"#, quote(&row.command)));
        };
        let text = log::end(&told.text, PRINTED);
        Ok(format!(
            r#"{{"command":{},"printed":{},"cut":{}}}"#,
            quote(&row.command),
            quote(text),
            told.cut || text.len() < told.text.len()
        ))
    }
    /// Ends one sub-agent or one command, during an answer or after it. The rest goes on.
    pub(in crate::remote::bridge) fn end(&mut self, v: &Value<'_>) -> Result<String, String> {
        let mut s = self.progress.lock().map_err(|_| STALE)?;
        let id = s.named(v).ok_or(STALE)?;
        if !(s.active || s.beside != Beside::Nothing) || s.ends.len() >= crate::agents::MAX {
            return Err(STALE.into());
        }
        if !s.ends.contains(&id) {
            s.ends.push_back(id)
        }
        Ok("{}".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        chores::Log,
        json::{Value, parse},
        model::Provider,
    };

    #[test]
    fn a_window_hears_which_page_a_server_shows() {
        let file = std::env::temp_dir().join(format!("ortak-page-{}", std::process::id()));
        std::fs::write(&file, "Local: http://localhost:5173/?t=x\n").unwrap();
        let (mut slot, _out) = super::super::ready(Provider::Claude);
        slot.progress.lock().unwrap().left = vec![Chore {
            log: Log::File(file.clone()),
            ..Chore::new("b1", "npm run dev")
        }];
        let told = slot.poll(0, Some((0, Steps::Short))).unwrap();
        let page = r#""page":"http://localhost:5173/?t=x""#;
        assert!(told.contains(page), "{told}");
        // Whoever gets no words of the steps gets none of this either.
        let told = slot.poll(0, Some((0, Steps::Names))).unwrap();
        assert!(!told.contains("5173") && told.contains(r#""chores":["#));
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn a_window_gets_a_whole_command_and_its_output_only_when_it_asks() {
        let file = std::env::temp_dir().join(format!("ortak-left-{}", std::process::id()));
        let rows: String = (0..6000).map(|i| format!("satır {i}\n")).collect();
        std::fs::write(&file, rows).unwrap();
        let (slot, _out) = super::super::ready(Provider::Claude);
        slot.progress.lock().unwrap().left = vec![
            Chore {
                command: "TOKEN=x npm run dev".into(),
                log: Log::File(file.clone()),
                ..Chore::new("b1", "Sunucu")
            },
            Chore::new("b2", "agy bekler"),
        ];
        let list = |steps: Steps| {
            let s = slot.progress.lock().unwrap();
            field(&s.left, &s.pages, Some(steps))
        };
        let short = list(Steps::Short);
        assert!(short.contains("Sunucu") && !short.contains("TOKEN") && !short.contains("satır"));
        let ask = |id: &str| {
            let line = format!(r#"{{"op":"{LOG}","chore":"{id}"}}"#);
            slot.tell_chore(&parse(line.as_bytes()).unwrap())
        };
        let all = ask(&alias("b1")).unwrap();
        let v = parse(all.as_bytes()).unwrap();
        assert_eq!(v["command"].text(), "TOKEN=x npm run dev");
        assert!(v["printed"].text().ends_with("satır 5999") && v["cut"].yes());
        assert!(all.len() < 2 * PRINTED);
        let other = ask(&alias("b2")).unwrap();
        let v = parse(other.as_bytes()).unwrap();
        assert!(matches!(v["printed"], Value::Null));
        // Its last words are often the ones that matter.
        slot.progress.lock().unwrap().leaves(Vec::new());
        assert!(ask(&alias("b1")).unwrap().contains("satır 5999"));
        assert!(ask(&alias("b2")).is_err(), "there is nothing to read of it");
        for id in ["b1", "", "0000000000000000"] {
            assert!(ask(id).is_err(), "{id}")
        }
        std::fs::remove_file(file).unwrap();
    }
}
