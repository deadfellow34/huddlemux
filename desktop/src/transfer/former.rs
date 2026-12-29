//! What the answers of an assistant knew that the chat has left. When another one goes on,
//! only their words stay in the list, but the panel beside the chat is about all of it.
use crate::{app::Tab, details::Touched};
use huddlemux_core::{agents::Agent, connection::Connection};

/// So many sub-agents are kept of one assistant.
const AGENTS: usize = 200;

pub(crate) struct Former {
    pub(crate) conn: Connection,
    /// The oldest first.
    pub(crate) agents: Vec<Agent>,
    /// With paths below the folder of the chat, the latest first.
    pub(crate) files: Vec<Touched>,
}
impl Tab {
    /// Called before the messages are made a transcript. `dir` is the folder of the chat.
    pub(super) fn remembers(&mut self, dir: &str) {
        let conn = self.chat.connection;
        let known = self.former.iter().position(|f| f.conn == conn);
        let mut one = match known {
            Some(at) => self.former.remove(at),
            None => Former {
                conn,
                agents: Vec::new(),
                files: Vec::new(),
            },
        };
        let answers = self.docs.iter().filter_map(|d| d.attempt.as_ref());
        for agent in answers.flat_map(|a| &a.agents) {
            // One that went on after its answer stands in both.
            let same = |old: &&mut Agent| !agent.id().is_empty() && old.id() == agent.id();
            match one.agents.iter_mut().find(same) {
                Some(old) => *old = agent.clone(),
                None => one.agents.push(agent.clone()),
            }
        }
        let over = one.agents.len().saturating_sub(AGENTS);
        one.agents.drain(..over);
        let files = crate::details::touched_in(&self.docs, dir);
        one.files = crate::details::merged_files(files, std::mem::take(&mut one.files));
        if !one.agents.is_empty() || !one.files.is_empty() {
            self.former.push(one)
        }
    }
}
