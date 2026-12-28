//! What runs beside an answer, as a window hears of it and ends it: the sub-agents and the
//! commands that the assistant went on without. Only the window of the user asks here. A phone
//! and the disk never get the words of a command.
use super::*;
use crate::chores::Chore;

/// In the hello of a host that tells of the commands and takes the name of one with
/// `END_AGENT`.
pub const FEATURE: &str = "chores-v1";

/// The window gets a name that says nothing. The own one stays on this computer.
fn name(chore: &Chore) -> String {
    format!("{:016x}", crate::cache::hash(&chore.id))
}
/// A field for a poll. The words go to a window that wants to see what is in the steps.
pub(super) fn field(rows: &[Chore], steps: Option<Steps>) -> String {
    let words = steps.is_some_and(|steps| steps != Steps::Names);
    let row = |c: &Chore| {
        format!(
            r#"{{"id":"{}","title":{},"age":{},"ends":{}}}"#,
            name(c),
            quote(if words { &c.title } else { "" }),
            c.since.elapsed().as_secs(),
            c.ends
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
    /// How this computer names what the window wants to end. None when it cannot be ended.
    fn named(&self, v: &Value<'_>) -> Option<String> {
        if v["chore"].exists() {
            let mut rows = self.left.iter().filter(|c| c.ends);
            let row = rows.find(|c| name(c) == v["chore"].text())?;
            return Some(row.id.clone());
        }
        let number = v["agent"].number()?;
        let row = self.agents.iter().find(|a| a.number == number)?;
        let live = row.status.live() && !row.id().is_empty();
        live.then(|| row.id().to_owned())
    }
}
impl Slot {
    /// The chat went on with something else, and what still works does so for that.
    #[cfg(unix)]
    pub(in crate::remote::bridge) fn goes_on_elsewhere(&mut self) {
        if let Ok(mut s) = self.progress.lock() {
            s.beside = Beside::Nothing;
            s.left.clear();
            s.agents.iter_mut().for_each(crate::agents::Agent::lost)
        }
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
