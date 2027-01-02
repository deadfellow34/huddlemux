//! What a sub-agent on the other computer did. The program there reads its log and is
//! asked for the news while the sheet is open. It is told the number of the row, and for one
//! of an earlier turn the alias that came with the row.
use super::*;
use crate::aide::{EARLIER, Seen, Source};
use huddlemux_core::remote::bridge::aide::FEATURE;
use std::time::Duration;

const PULSE: Duration = Duration::from_millis(900);

/// How far the other computer was asked for a sheet.
#[derive(Default)]
pub(crate) struct Asked {
    /// The turn in which a question went out that is not answered yet.
    waits: Option<u64>,
    at: Option<Instant>,
    /// The first answer has come. The next ones tell only what is new.
    begun: bool,
    /// What comes next does not go on with what came before.
    anew: bool,
    /// Nothing more is to come of one that has ended.
    over: bool,
    /// The question on its way asks for less than is to be seen now. Its answer counts for
    /// nothing.
    late: bool,
    /// The last question said an alias. That is another reader over there.
    earlier: bool,
}
impl Asked {
    /// More of each step is to be seen now, so it is told from the beginning. What stands
    /// there stays until then.
    pub(super) fn again(&mut self) {
        self.late = self.waits.is_some();
        if std::mem::take(&mut self.begun) {
            (self.anew, self.over, self.at) = (true, false, None)
        }
    }
    /// A second goes by.
    #[cfg(test)]
    pub(super) fn rested(&mut self) {
        self.at = None
    }
    /// A question of this turn has no answer yet.
    #[cfg(test)]
    pub(super) fn sent_in(&mut self, turn: u64) {
        self.waits = Some(turn)
    }
}

/// The news of an answer, with times of the clock of this computer.
fn seen(v: &Value, anew: bool) -> Seen {
    if v["none"] == true {
        return Seen::Nothing;
    }
    Seen::News {
        anew,
        entries: steps::entries(v).unwrap_or_default(),
        cut: v["cut"] == true,
        sealed: v["sealed"] == true,
    }
}

impl Tab {
    /// The other computer still knows the sub-agents of this turn.
    pub(crate) fn tells_aides(&self, turn: u64) -> bool {
        self.shows_crew(turn) || self.turn == turn
    }
}
impl App {
    /// The next question for the sheet in view. It waits while anything else is asked of
    /// that computer.
    pub(super) fn aide_due(&mut self) -> Option<(u64, Op, Value)> {
        let t = &mut self.tabs[self.active];
        let s = t.ssh.as_ref()?;
        let link = self.ssh.links.get(&s.space)?;
        let idle = Arc::strong_count(&link.pipe) == 1 && !link.pipe.closed();
        if !idle || !link.knows(FEATURE) || s.key == 0 || s.starting || s.lost || t.loading {
            return None;
        }
        let (id, turn) = (t.id, t.turn);
        let shown = t.aides.open.as_ref()?.turn;
        let (there, tells) = (t.shows_crew(shown), t.tells_aides(shown));
        let sheet = t.aides.open.as_mut()?;
        let task = sheet.assignment().is_none() && !sheet.recorded_assignment();
        // An older host gives no alias, and would take the number for one of the last turn.
        let alias = sheet.row.alias().filter(|_| !tells);
        let tells = tells || alias.is_some();
        if !tells && sheet.source == Source::Waits {
            sheet.source = Source::None(EARLIER)
        }
        let live = sheet.row.status.live();
        let far = &mut sheet.far;
        far.over &= !live;
        let rested = far.at.is_none_or(|at| at.elapsed() >= PULSE);
        let open = tells && !matches!(sheet.source, Source::None(_));
        if !open || far.over || far.waits == Some(turn) || !rested {
            return None;
        }
        (far.waits, far.at) = (Some(turn), Some(Instant::now()));
        if std::mem::replace(&mut far.earlier, alias.is_some()) != alias.is_some() {
            // The other reader may stand at another place, so it begins at the start.
            far.anew |= std::mem::take(&mut far.begun)
        }
        let mut ask = json!({"op":FEATURE,"agent":sheet.row.number,"there":there,"first":!far.begun,"task":task});
        if let Some(alias) = alias {
            ask["alias"] = alias.into()
        }
        Some((id, Op::Aide(sheet.serial()), ask))
    }
    pub(super) fn aide_told(&mut self, id: u64, serial: u64, answer: Result<Value, String>) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let sheet = t.aides.open.as_mut().filter(|s| s.serial() == serial);
        let Some(sheet) = sheet else { return };
        let live = sheet.row.status.live();
        let far = &mut sheet.far;
        let asked = far.waits.take();
        let late = std::mem::take(&mut far.late);
        let Ok(v) = answer else {
            if asked != Some(t.turn) && sheet.row.alias().is_some() {
                // Another turn has begun meanwhile. In that one it is asked for by its alias.
                return;
            }
            // A new message has begun meanwhile, or the connection is gone.
            far.over = true;
            sheet.hear(&Seen::Nothing, &t.chat);
            return;
        };
        // Older hosts can omit the row. If present, it must identify this
        // sheet before either an instruction or a page of steps is accepted.
        let number = &v["agent"]["number"];
        if !number.is_null() && number.as_u64() != Some(sheet.row.number) {
            return;
        }
        if v["anew"] == true {
            (far.begun, far.anew, far.at) = (false, true, None);
            sheet.remote_task = None;
            sheet.task_open = false;
            return;
        }
        if late {
            far.at = None;
            return;
        }
        if sheet.remote_task.is_none()
            && v["agent"]["number"].as_u64() == Some(sheet.row.number)
            && let Some(text) = v["task"].as_str()
        {
            sheet.remote_task = huddlemux_core::agents::assignment_text(text);
        }
        far.begun = v["none"] != true;
        let news = seen(&v, far.begun && std::mem::take(&mut far.anew));
        match v["more"] == true {
            true => far.at = None,
            false => far.over = !live,
        }
        sheet.hear(&news, &t.chat)
    }
}

#[cfg(test)]
mod tests;
