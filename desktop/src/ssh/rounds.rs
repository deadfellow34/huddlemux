//! Work that goes on by itself in a chat of another computer: what is asked of it between
//! the answers, and chats that begin there behind the open one.
use super::*;
use huddlemux_core::{
    actions::{Outcome, Round},
    json,
    remote::bridge::rounds,
};

use std::time::Duration;

type Asked<T> = Result<T, String>;

fn closed() -> String {
    "Bağlantı kapandı.".into()
}
impl App {
    fn link_of(&self, id: u64) -> Option<(&Tab, &Link)> {
        let t = self.tabs.iter().find(|t| t.id == id)?;
        let link = self.ssh.links.get(&t.ssh.as_ref()?.space)?;
        Some((t, link))
    }
    /// Why the open chat cannot go on by itself over there.
    pub(crate) fn no_far_rounds(&self) -> Option<&'static str> {
        let link = self.ssh_link().filter(|l| !l.pipe.closed());
        Some(match link {
            None => "Önce bağlan",
            Some(l) if !l.write => "Önce mesaj kutusunun üstünden yazmayı aç",
            Some(l) if !l.knows(rounds::FEATURE) => {
                "Uzak bilgisayardaki Huddlemux bunu bilmiyor, orada güncelle"
            }
            Some(_) if !self.ssh_writable() => "Sohbet şu an terminalde açık",
            Some(_) => return None,
        })
    }
    /// A question about the rounds of this chat, to be asked away from the window.
    fn round_call(
        &self,
        id: u64,
        mut req: Value,
    ) -> Asked<impl FnOnce() -> Asked<Value> + Send + 'static> {
        let (t, link) = self.link_of(id).ok_or_else(closed)?;
        req["op"] = json!(rounds::FEATURE);
        req["project"] = json!(link.root);
        req["provider"] = json!(t.chat.connection.provider().bin());
        // The host takes the account of this chat for it.
        if req["key"].is_null() {
            req["key"] = json!(t.ssh.as_ref().map_or(0, |s| s.key))
        }
        let pipe = link.pipe.clone();
        Ok(move || pipe.exchange(req).map(|(_, v)| v))
    }
    /// Asks the computer of a chat something about its project.
    pub(crate) fn far_ask(
        &self,
        id: u64,
        mut req: Value,
        done: impl Fn(Asked<Value>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let call = self.link_of(id).ok_or_else(closed).map(|(t, link)| {
            req["project"] = json!(link.root);
            req["provider"] = json!(t.chat.connection.provider().bin());
            let pipe = link.pipe.clone();
            // A commit or another branch waits there for the hooks of the project.
            move || pipe.suite_request(req).map(|(_, v)| v)
        });
        blocking(move || call?(), done)
    }
    pub(crate) fn round_look(
        &self,
        id: u64,
        ask: Value,
        done: impl Fn(Asked<Round>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let call = self.round_call(id, ask);
        blocking(
            move || {
                let v = call?()?;
                match v["job"].as_u64() {
                    Some(job) => Ok(Round::Begun(job as usize, number(&v, "seal"))),
                    None if v["same"] == true => Ok(Round::Same),
                    None => Err("Görev başlatılamadı.".into()),
                }
            },
            done,
        )
    }
    /// Asks after a while how the job stands. None while it runs.
    pub(crate) fn far_outcome(
        &self,
        id: u64,
        job: usize,
        done: impl Fn(Asked<Option<Outcome>>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let call = self.round_call(id, json!({"action":"end","job":job}));
        blocking(
            move || {
                std::thread::sleep(Duration::from_millis(if cfg!(test) { 20 } else { 1500 }));
                let told = call?()?.to_string();
                let v = json::parse(told.as_bytes()).ok_or("Görevin sonucu okunamadı.")?;
                Ok(rounds::read(job, &v))
            },
            done,
        )
    }
    /// Asks an assistant over there that only reads, and waits for what it says. `knows` it
    /// gets a copy of the whole chat.
    pub(crate) fn far_errand(
        &self,
        id: u64,
        (to, prompt, knows): (huddlemux_core::model::Provider, String, bool),
        done: impl Fn(Asked<String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let key = self
            .link_of(id)
            .and_then(|(t, _)| Some(t.ssh.as_ref()?.key));
        let ask = json!({"action":"ask","to":to.bin(),"prompt":prompt,"knows":knows,"key":key});
        let begin = self.round_call(id, ask);
        let look = self.link_of(id).map(|(t, link)| {
            let own = json!({"op":rounds::FEATURE,"project":link.root,"provider":t.chat.connection.provider().bin(),"action":"end"});
            (link.pipe.clone(), own)
        });
        blocking(
            move || {
                let job = begin?()?["job"].as_u64().ok_or("Görev başlatılamadı.")?;
                let (pipe, mut ask) = look.ok_or_else(closed)?;
                ask["job"] = json!(job);
                loop {
                    std::thread::sleep(Duration::from_millis(1500));
                    let (_, told) = pipe.exchange(ask.clone())?;
                    let told = told.to_string();
                    let v = json::parse(told.as_bytes()).ok_or("Görevin sonucu okunamadı.")?;
                    if let Some(end) = rounds::read(job as usize, &v) {
                        return crate::errand::said(end);
                    }
                }
            },
            done,
        )
    }
    /// Puts a message into clear words over there. It ends with the sender of `stop`.
    pub(crate) fn far_tidy(
        &self,
        id: u64,
        text: String,
        stop: std::sync::mpsc::Receiver<()>,
        done: impl Fn(Asked<String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let call = self.link_of(id).ok_or_else(closed).map(|(t, link)| {
            let key = t.ssh.as_ref().map(|s| s.key);
            let provider = t.chat.connection.provider().bin();
            let ask = json!({"op":huddlemux_core::tidy::FEATURE,"project":link.root,"provider":provider,"key":key,"text":text});
            (link.pipe.clone(), ask)
        });
        let work = move || {
            let (pipe, ask) = call?;
            let (_, told) = pipe.checked(ask, &stop)?;
            let text = told["text"].as_str().filter(|text| !text.trim().is_empty());
            text.map(str::to_owned)
                .ok_or_else(|| "Mesaj toparlanamadı. Tekrar dene.".into())
        };
        blocking(work, done)
    }
    pub(crate) fn far_errands(&self) -> bool {
        self.no_far_run().is_none() && self.ssh_link().is_some_and(|l| l.knows(rounds::ASKS))
    }
    /// Why no command can be run over there.
    pub(crate) fn no_far_run(&self) -> Option<&'static str> {
        self.no_far_rounds().filter(|_| {
            // A chat that is open in a terminal does not matter to a command.
            let link = self.ssh_link().filter(|l| !l.pipe.closed());
            !link.is_some_and(|l| l.write && l.knows(rounds::FEATURE))
        })
    }
    pub(crate) fn far_stop(&self, id: u64, job: usize) -> Task<Msg> {
        match self.round_call(id, json!({"action":"stop","job":job})) {
            // Whoever stops it does not wait for the answer.
            Ok(call) => blocking(move || drop(call()), |()| Msg::Tick),
            Err(_) => Task::none(),
        }
    }
    /// The panel with the tasks learns of a new one.
    pub(crate) fn far_tasks(&self, id: u64) -> Task<Msg> {
        self.link_of(id).map_or_else(Task::none, |(t, _)| {
            self.ssh_request(id, Op::RefreshJobs, events::refresh(t))
        })
    }
    /// The project of the open chat over there: how it is known here, its folder, and the
    /// name of the computer.
    pub(crate) fn far_place(&self) -> Option<(String, String, String)> {
        let space = self.current().ssh.as_ref()?.space.clone();
        let link = self.ssh_link()?;
        let name = match link.profile.name.trim() {
            "" => link.profile.host.clone(),
            name => name.to_owned(),
        };
        Some((space, link.place(), name))
    }
    /// The projects over there in which this window may write now.
    pub(crate) fn far_open(&self) -> Vec<String> {
        let open = self.ssh.links.iter();
        let open = open.filter(|(_, l)| l.write && !l.pipe.closed());
        open.map(|(space, _)| space.clone()).collect()
    }
    /// The connected projects, and whether a chat of them does what `works` says.
    pub(crate) fn far_spaces(&self, works: impl Fn(&Tab) -> bool) -> Vec<(String, bool)> {
        let open = self.ssh.links.iter().filter(|(_, l)| !l.pipe.closed());
        let of = |t: &Tab, space: &str| t.ssh.as_ref().is_some_and(|s| s.space == space);
        let works = |space: &str| self.tabs.iter().any(|t| of(t, space) && works(t));
        open.map(|(space, _)| (space.clone(), works(space)))
            .collect()
    }
    /// What the project has used today at the prices of the API.
    pub(crate) fn far_cost(
        &self,
        space: String,
        done: impl Fn(Option<f64>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let Some(link) = self.ssh.links.get(&space) else {
            return Task::none();
        };
        let ask = json!({"op":"usage","project":link.root,"days":1,"model":"","refresh":false});
        let pipe = link.pipe.clone();
        blocking(
            move || {
                let (_, v) = pipe.exchange(ask).ok()?;
                let told = huddlemux_core::allowance::Dashboard::decode(v.to_string().as_bytes());
                told.map(|told| told.cost)
            },
            done,
        )
    }
    /// A new chat over there, behind the open one.
    pub(crate) fn far_chat(&mut self, space: &str, conn: Connection) -> u64 {
        let open = self.current().id;
        let id = self.ssh_tab(space, conn, None);
        if let Some(i) = self.tabs.iter().position(|t| t.id == open) {
            self.active = i
        }
        id
    }
}
