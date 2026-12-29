//! Requests for a permission that come between two turns. A sub-agent works on after the
//! answer has ended, and asks the user as it does during one. No end of a turn follows such a
//! request, so `listen` is over as soon as it is answered and nothing else was said.
use super::*;
use crate::refusal::{self, Why};

/// So long a request waits for somebody who listens. Its sub-agent stands still meanwhile.
const HEARD: Duration = Duration::from_secs(120);
/// Nobody reads a longer list.
const TOLD: usize = 32;

pub(super) struct Helpers {
    /// Since when a request waits. Its line is the next one of the pipe.
    pub since: Instant,
    /// It is one of those that Huddlemux runs (`hired`), and there is no line.
    pub hired: bool,
    /// What was refused because nobody listened. Whoever listens next is told.
    refused: Vec<Tool>,
    /// The steps of the sub-agents of Codex, for what their requests refer to.
    pub crew: codex_work::Crew,
}
impl Default for Helpers {
    fn default() -> Self {
        Self {
            since: Instant::now(),
            hired: false,
            refused: Vec::new(),
            crew: Default::default(),
        }
    }
}

impl Helpers {
    pub(super) fn refuse(&mut self, step: Tool) {
        if self.refused.len() < TOLD {
            self.refused.push(step)
        }
    }
    /// What a line of Codex says about the sub-agents while no turn of the chat reads it.
    /// True when that is new.
    pub(super) fn codex(&mut self, id: &str, v: &Value<'_>, crew: &mut Roster) -> bool {
        let (method, p) = (v["method"].text(), &v["params"]);
        let new = crew.codex_turn(id, v);
        if crew.contains(p["threadId"].text()) {
            self.crew.see(method, p)
        }
        let item = &p["item"];
        match method {
            "thread/tokenUsage/updated" => crew.codex_usage(id, p) || new,
            "item/started" | "item/completed" => {
                let by = matches!(
                    item["type"].text(),
                    "collabAgentToolCall" | "subAgentActivity"
                ) && crew.contains(p["threadId"].text());
                let to = item["receiverThreadIds"].items();
                let about = by
                    || crew.contains(item["agentThreadId"].text())
                    || to.iter().any(|thread| crew.contains(thread.text()));
                if about {
                    crew.codex(id, p)
                }
                about || new
            }
            _ => new,
        }
    }
}

/// A request of a sub-agent as a step. Its own steps are not among those of the chat.
fn step(provider: Provider, request: &Value<'_>, why: Why) -> Tool {
    match provider {
        Provider::Claude => claude_steps::turned_down(&request["request"], why),
        _ => codex_work::refused(request, why).unwrap_or_else(|| Tool {
            id: request["id"].encode(),
            kind: "permissions".into(),
            status: "Reddedildi".into(),
            reason: why.into(),
            ..Default::default()
        }),
    }
}

impl Backend {
    /// Whether the user may answer a request that comes now.
    pub(super) fn may_ask(&self, request: &Value<'_>, crew: &Roster) -> bool {
        let theirs = match self.provider {
            Provider::Claude => !request["request"]["agent_id"].text().is_empty(),
            _ => {
                let thread = request["params"]["threadId"].text();
                crew.contains(thread) && self.helpers.crew.asks(request)
            }
        };
        theirs && self.hears()
    }
    /// The request waits for `listen`.
    pub(super) fn waits(&mut self, line: Vec<u8>) {
        self.pipe.give_back(line);
        (self.own, self.helpers.since) = (Own::Asks, Instant::now())
    }
    /// Says no, so that nobody waits for ever, and keeps that for whoever listens next.
    pub(super) fn turn_down(&mut self, request: &Value<'_>) {
        let _ = match self.provider {
            Provider::Claude => claude_ask::control(&mut self.pipe, request, None).map(drop),
            _ => codex_ask::control(&mut self.pipe, request, None, None).map(drop),
        };
        let asked = match self.provider {
            Provider::Claude => request["request"]["subtype"].text() == "can_use_tool",
            _ => true,
        };
        if asked && !self.background {
            let step = step(self.provider, request, refusal::UNHEARD);
            self.helpers.refuse(step)
        }
    }
    /// Nobody has come to answer.
    pub(super) fn unanswered(&mut self) {
        self.own = Own::None;
        if std::mem::take(&mut self.helpers.hired) {
            self.turn_down_hands()
        } else if let Ok(Ok(line)) = self.pipe.fresh(Duration::ZERO)
            && let Some(request) = json::parse(&line)
        {
            self.turn_down(&request)
        }
    }
    pub(super) fn lonely(&self) -> bool {
        self.own == Own::Asks && self.helpers.since.elapsed() >= HEARD
    }
    /// What was refused while nobody listened.
    pub(super) fn tell_refused(&mut self, reply: &mut (dyn Sink + '_)) {
        for step in std::mem::take(&mut self.helpers.refused) {
            reply.event(Event::Tool(step))
        }
    }
    /// Shows the requests that wait, one after the other, and sends the answers. A stop ends
    /// this like any turn.
    pub(super) fn hear_requests(&mut self, reply: &mut (dyn Sink + '_)) -> Result<(), String> {
        while self.own == Own::Asks {
            self.own = Own::None;
            if std::mem::take(&mut self.helpers.hired) {
                let rights = &self.rights;
                self.pipe.between(|pipe| pipe.hear_hands(rights, reply))
            } else {
                self.hear_line(reply)?
            }
            if reply.cancelled() {
                return Err(STOPPED.into());
            }
            // The next one can be there already, or the assistant has begun to speak.
            let mut crew = std::mem::take(&mut reply.state().progress.agents);
            let changed = self.idle(&mut crew);
            reply.state().progress.agents = crew;
            if changed {
                reply.agents()
            }
        }
        Ok(())
    }
    fn hear_line(&mut self, reply: &mut (dyn Sink + '_)) -> Result<(), String> {
        let Ok(Ok(line)) = self.pipe.fresh(Duration::ZERO) else {
            return Err(ENDED.into());
        };
        let request = json::parse(&line).ok_or("İstek okunamadı.")?;
        self.hear_request(&request, reply)
    }
    pub(super) fn hear_request(
        &mut self,
        request: &Value<'_>,
        reply: &mut (dyn Sink + '_),
    ) -> Result<(), String> {
        let refused = if self.provider == Provider::Claude {
            self.rights.planned(request, reply);
            let ask = |pipe: &mut Pipe| claude_ask::answer(pipe, request, Some(&mut *reply));
            let (line, end) = self.pipe.between(ask);
            if let End::Edits = end {
                let id = self.id.as_deref();
                self.rights.allowed(&mut self.lock, id, reply)
            }
            self.pipe.send(&line)?;
            match end {
                End::Refused(why) => Some(why),
                _ => None,
            }
        } else {
            let patch = self.helpers.crew.patch(&request["params"]);
            let ask = |pipe: &mut Pipe| codex_ask::control(pipe, request, Some(&mut *reply), patch);
            self.pipe.between(ask)?
        };
        if let Some(why) = refused {
            reply.event(Event::Tool(step(self.provider, request, why)))
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests;
