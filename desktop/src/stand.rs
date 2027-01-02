//! How a chat stands, the same for the list, the small window, the icons outside the window
//! and the list of those that wait for the user. An answer that is there is not the end:
//! sub-agents, workflows and commands can go on after it, and then the chat still works.
use crate::{
    app::Tab,
    chores::many,
    sidebar::{LAMP, Standing},
    theme::Ink,
};
use huddlemux_core::{chores::Chore, model::Provider, stands::Mood, time};
use std::time::Duration;

/// A command that runs for longer may have no end at all.
const HOURS: Duration = Duration::from_secs(3 * 60 * 60);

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
    /// Those of them that a command has started. The assistant does not wait for these.
    pub apart: usize,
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

/// `n` commands go on. `fresh`: beside an answer that nobody has read.
pub(crate) fn job_words(n: usize, fresh: bool) -> Option<String> {
    (n > 0).then(|| match fresh {
        true => format!("Yanıt hazır · {n} komut"),
        false => many(n),
    })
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
            apart: crew.apart + usize::from(row.outside),
        })
    }
    /// What the assistant has left running and what comes to an end by itself, such as a build
    /// or a test. A server does not: it is known by the page that it shows. What is only
    /// planned for later does not run yet.
    fn jobs(&self) -> impl Iterator<Item = &Chore> {
        let lost = self.ssh.as_ref().is_some_and(|s| s.lost);
        let all = if lost { &[] } else { self.chores() };
        let runs = |c: &&Chore| !c.planned && self.page_of(c).is_none();
        all.iter().filter(runs)
    }
    fn flows(&self) -> bool {
        self.jobs().any(|c| c.workflow)
    }
    /// Sub-agents or a workflow go on, and the answer is only ready with the last of them.
    pub(crate) fn goes_on_after(&self) -> bool {
        let crew = self.crew_at_work();
        crew.agents > crew.apart || self.flows()
    }
    /// What its commands have started goes on, beside an answer that can be read already.
    pub(crate) fn runs_apart(&self) -> bool {
        self.crew_at_work().apart > 0
    }
    /// The words for that.
    pub(crate) fn after_words(&self) -> Option<String> {
        let crew = self.crew_at_work();
        match crew.agents {
            0 => self.flows().then(|| "İş akışı çalışıyor".into()),
            _ => Some(crew.words()),
        }
    }
    /// Commands go on beside an answer that can be read already. A server may be among them
    /// that nobody has recognised, so they hold no news back.
    pub(crate) fn runs_jobs(&self) -> bool {
        self.jobs().next().is_some() || self.runs_apart()
    }
    /// An answer that nobody has read, and beside it only what its commands have started.
    pub(crate) fn ready_words(&self) -> Option<String> {
        let n = self.crew_at_work().apart;
        let ready = self.fresh && n > 0 && !self.goes_on_after();
        ready.then(|| format!("Yanıt hazır · {n} ajan"))
    }
    /// One of them began not long ago, so it is likely to have an end. Nobody can tell that of
    /// one that has run for hours.
    pub(crate) fn soon_done(&self) -> bool {
        self.jobs().any(|c| c.since.elapsed() < HOURS)
    }
    /// What the list says about them.
    pub(crate) fn job_words(&self) -> Option<String> {
        job_words(self.jobs().count(), self.fresh)
    }
    /// An answer is written, or something goes on after it.
    pub(crate) fn at_work(&self) -> bool {
        self.busy || self.runs_there() || self.makes() || self.goes_on_after() || self.runs_jobs()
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
            _ if self.runs_jobs() => Stand::Runs,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use huddlemux_core::agents::Agent;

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
    fn what_a_command_has_started_keeps_no_answer_back() {
        let apart = |number| {
            let mut row = agent(number, 0);
            row.outside = true;
            row
        };
        let mut a = after(vec![apart(1), apart(2)]);
        let c = a.ink();
        let t = a.current();
        // The assistant does not wait for them, so the answer is no secret.
        assert_eq!(t.how(), Some(Stand::Ready));
        assert_eq!(t.standing(c).unwrap().words, "Yanıt hazır · 2 ajan");
        assert!(t.at_work() && t.lined() && !t.goes_on_after());
        // Nothing of it ends with the chat.
        assert!(t.helpers() == 0 && !t.live_helpers() && !t.works());
        a.tab().fresh = false;
        let t = a.current();
        assert_eq!(t.how(), Some(Stand::Runs));
        assert_eq!(t.standing(c).unwrap().words, "2 ajan çalışıyor");
        // One of its own is waited for.
        a.tab().fresh = true;
        let rows = vec![apart(1), agent(2, 0)];
        a.tab().docs.last_mut().unwrap().agents(rows);
        let t = a.current();
        assert_eq!((t.how(), t.helpers()), (Some(Stand::Runs), 1));
        assert!(t.live_helpers());
    }
    #[test]
    fn only_the_folders_where_something_works_are_kept_from_git() {
        let (mut a, _) = App::new();
        let t = a.tab();
        t.worker = Some(crate::worker::Handle::idle().0);
        t.chat.cwd = "/proje".into();
        t.turn = 1;
        t.begin_attempt("Başlat".into(), None);
        let turn = |a: &mut App, rows: Vec<Agent>| {
            let doc = a.tab().docs.last_mut().unwrap();
            doc.attempt.as_mut().unwrap().finish(false, false, false);
            doc.agents(rows)
        };
        let mut row = agent(1, 0);
        (row.outside, row.place) = (true, Some("/ajanlar/harita".into()));
        turn(&mut a, vec![row.clone()]);
        let works = |a: &App, dir: &str| a.at_work(std::path::Path::new(dir));
        assert!(works(&a, "/ajanlar") && !works(&a, "/proje"));
        let busy = |a: &App, dir: &str| a.copy_at_work(std::path::Path::new(dir));
        assert!(busy(&a, "/ajanlar/harita") && !busy(&a, "/proje"));
        row.place = None;
        turn(&mut a, vec![row.clone(), agent(2, 0)]);
        assert!(works(&a, "/proje"));
        // The next message finds what goes on again, so it is not lost here.
        a.tab().worker = None;
        a.tab().crew_leaves();
        let left = &a.current().docs.last().unwrap().attempt;
        let left = &left.as_ref().unwrap().agents;
        assert_eq!((left.len(), left[0].number), (1, 2));
        assert_eq!(left[0].status, huddlemux_core::agents::Status::Lost);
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
    fn commands_and_workflows_go_on_after_the_answer_and_a_server_is_no_work() {
        let (mut a, _) = App::new();
        a.tab().worker = Some(crate::worker::Handle::idle().0);
        a.tab().fresh = true;
        let chore = |id: &str, workflow| Chore {
            id: id.into(),
            title: "Komut".into(),
            command: String::new(),
            log: Default::default(),
            since: std::time::Instant::now(),
            ends: true,
            workflow,
            planned: false,
        };
        let words = |a: &App| a.current().standing(a.ink()).unwrap().words;
        a.tab()
            .left_running(vec![chore("b1", false), chore("b2", false)]);
        // The answer is no secret meanwhile.
        assert_eq!(a.current().how(), Some(Stand::Ready));
        assert_eq!(words(&a), "Yanıt hazır · 2 komut");
        assert!(a.current().at_work(), "it stands among the active ones");
        // With the last of them it leaves that place, and the list has to notice.
        let key = a.standing_key();
        a.tab().left_running(Vec::new());
        assert_eq!(a.current().how(), Some(Stand::Ready));
        assert!(a.standing_key() != key && !a.current().at_work());
        a.tab()
            .left_running(vec![chore("b1", false), chore("b2", false)]);
        a.tab().fresh = false;
        assert_eq!(a.current().how(), Some(Stand::Runs));
        assert!(!a.current().lined(), "the line of the commands says it");
        assert_eq!(words(&a), "2 komut arkada çalışıyor");
        // One of them turns out to be a server.
        let page = |a: &mut App, id: &str| {
            a.tab()
                .shows_page(id.into(), "http://localhost:5173/".into())
        };
        page(&mut a, "b1");
        assert_eq!(words(&a), "1 komut arkada çalışıyor");
        a.tab().left_running(vec![chore("b1", false)]);
        assert_eq!(a.current().how(), None);
        assert!(!a.current().at_work());
        assert!(a.current().works(), "closing it would still stop it");
        a.tab().left_running(vec![chore("b3", true)]);
        assert_eq!(a.current().how(), Some(Stand::Runs));
        assert_eq!(a.current().after_words().unwrap(), "İş akışı çalışıyor");
        // What Claude Code has planned for later is no work now.
        a.tab().left_running(vec![Chore {
            planned: true,
            ..chore("ScheduleWakeup", false)
        }]);
        assert_eq!(a.current().how(), None);
        assert!(!a.current().at_work() && !a.current().soon_done());
        // One without an end is still at work, but it is no reason to stay awake for ever.
        let long = std::time::Instant::now().checked_sub(HOURS);
        let since = long.unwrap();
        a.tab().left_running(vec![Chore {
            since,
            ..chore("b4", false)
        }]);
        assert!(a.current().at_work() && !a.current().soon_done());
        a.tab().left_running(vec![chore("b5", false)]);
        assert!(a.current().soon_done());
    }
}
