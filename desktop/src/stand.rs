//! How a chat stands, the same for the list, the small window, the icons outside the window
//! and the list of those that wait for the user. An answer that is there is not the end:
//! sub-agents and workflows can go on after it, and then the chat still works.
use crate::{
    app::Tab,
    sidebar::{LAMP, Standing},
    theme::Ink,
};
use huddlemux_core::{model::Provider, stands::Mood, time};

/// From what needs the user most to what needs nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Stand {
    /// It stands still until the user says something.
    Waits,
    Failed,
    /// Its answer is there, and nothing more goes on.
    Ready,
    Runs,
}
/// Sub-agents at work and for how many seconds the first of them has been.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Crew {
    pub agents: usize,
    pub seconds: u64,
}
impl Crew {
    /// "10 ajan çalışıyor · 7dk"
    pub fn words(self) -> String {
        let n = self.agents;
        match self.seconds {
            0..60 => format!("{n} ajan çalışıyor"),
            secs => {
                let age = time::age(secs as i64);
                format!("{n} ajan çalışıyor · {age}")
            }
        }
    }
    pub fn standing(self, provider: Provider, c: Ink) -> Standing {
        Standing::new(LAMP, self.words(), c.provider(provider))
    }
}
/// What an assistant wants, as another program calls it.
pub(crate) fn want(mood: Mood) -> Option<crate::permit::Want> {
    use crate::permit::Want;
    match mood {
        Mood::Permission => Some(Want::Permission),
        Mood::Question => Some(Want::Answer),
        Mood::Plan => Some(Want::Plan),
        Mood::Runs | Mood::Failed | Mood::Idle => None,
    }
}

impl Tab {
    /// The sub-agents that work for this chat, whoever has begun them. Those of an assistant
    /// that is gone do not.
    pub(crate) fn crew_at_work(&self) -> Crew {
        let gone = self.ssh.as_ref().is_some_and(|s| s.lost && !s.runs_on());
        let runs = !gone && (self.ssh.is_some() || self.worker.is_some());
        let turns = self
            .own_chain()
            .filter(|a| runs || !gone && self.shows_crew(a.id));
        let live = turns.flat_map(|a| a.agents.iter().filter(|row| row.status.live()));
        live.fold(Crew::default(), |crew, row| Crew {
            agents: crew.agents + 1,
            seconds: crew.seconds.max(row.millis() / 1000),
        })
    }
    /// A workflow of the assistant goes on. A server that was left running is no work.
    fn flows(&self) -> bool {
        let lost = self.ssh.as_ref().is_some_and(|s| s.lost);
        !lost && self.chores().iter().any(|c| c.workflow)
    }
    /// Something goes on in the chat after its answer that comes to an end by itself.
    pub(crate) fn goes_on_after(&self) -> bool {
        self.crew_at_work().agents > 0 || self.flows()
    }
    /// The words for that.
    pub(crate) fn after_words(&self) -> Option<String> {
        let crew = self.crew_at_work();
        match crew.agents {
            0 => self.flows().then(|| "İş akışı çalışıyor".into()),
            _ => Some(crew.words()),
        }
    }
    /// An answer is written, or something goes on after it.
    pub(crate) fn at_work(&self) -> bool {
        self.busy || self.runs_there() || self.makes() || self.goes_on_after()
    }
    /// None for a chat with nothing to say.
    pub(crate) fn how(&self) -> Option<Stand> {
        let answers = self.busy || self.runs_there() || self.makes();
        Some(match () {
            _ if self.wants().is_some() => Stand::Waits,
            _ if answers => Stand::Runs,
            _ if self.overdue() || self.proposed().is_some() => Stand::Waits,
            _ if self.unread => Stand::Failed,
            _ if self.goes_on_after() => Stand::Runs,
            _ if self.fresh => Stand::Ready,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use huddlemux_core::{agents::Agent, chores::Chore};

    pub(crate) fn agent(number: u64, ms: u64) -> Agent {
        let text = format!(
            r#"{{"number":{number},"role":"","title":"a","model":"","status":"Çalışıyor","tokens":1,"tools":1,"ms":{ms},"history":[]}}"#
        );
        Agent::decode(&huddlemux_core::json::parse(text.as_bytes()).unwrap()).unwrap()
    }
    /// A chat of another computer whose answer has just ended, with these sub-agents.
    fn after(agents: Vec<Agent>) -> App {
        let (mut a, _) = App::new();
        a.far("Ofis", "/proje".into());
        let t = a.tab();
        t.turn = 1;
        t.begin_attempt("Bak".into(), None);
        t.docs
            .last_mut()
            .unwrap()
            .attempt
            .as_mut()
            .unwrap()
            .finish(false, false, false);
        t.response = None;
        t.docs.last_mut().unwrap().agents(agents);
        t.fresh = true;
        a
    }

    #[test]
    fn a_chat_works_as_long_as_its_sub_agents_do() {
        let mut a = after((1..=10).map(|n| agent(n, n * 42_000)).collect());
        let c = a.ink();
        let t = a.current();
        assert_eq!((t.how(), t.busy), (Some(Stand::Runs), false));
        assert_eq!(t.standing(c).unwrap().words, "10 ajan çalışıyor · 7dk");
        // With the last of them the answer is ready.
        a.tab().docs.last_mut().unwrap().agents(Vec::new());
        let t = a.current();
        assert_eq!(t.how(), Some(Stand::Ready));
        assert_eq!(t.standing(c).unwrap().words, "Yanıt hazır");
    }
    #[test]
    fn a_lost_connection_takes_its_sub_agents_with_it() {
        let mut a = after(vec![agent(1, 0)]);
        assert_eq!(a.current().after_words().unwrap(), "1 ajan çalışıyor");
        a.tab().ssh.as_mut().unwrap().lost = true;
        assert_eq!(a.current().how(), Some(Stand::Ready));
        // One that runs without a connection goes on.
        a.tab().ssh.as_mut().unwrap().runs_alone();
        assert_eq!(a.current().how(), Some(Stand::Runs));
    }
    #[test]
    fn a_server_that_was_left_running_is_no_work_and_a_workflow_is() {
        let (mut a, _) = App::new();
        a.tab().worker = Some(crate::worker::Handle::idle().0);
        a.tab().fresh = true;
        let chore = |workflow| Chore {
            id: "b1".into(),
            title: "Sunucu".into(),
            command: String::new(),
            log: Default::default(),
            since: std::time::Instant::now(),
            ends: true,
            workflow,
        };
        a.tab().left_running(vec![chore(false)]);
        assert_eq!(a.current().how(), Some(Stand::Ready));
        assert!(a.current().works(), "closing it would still stop it");
        a.tab().left_running(vec![chore(true)]);
        assert_eq!(a.current().how(), Some(Stand::Runs));
        assert_eq!(a.current().after_words().unwrap(), "İş akışı çalışıyor");
    }
}
