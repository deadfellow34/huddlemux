//! What the Git page does in a repository of another computer. The host works on it beside the
//! other requests and is asked now and then how far it has come.
use super::*;
use huddlemux_core::{
    git::{
        message::{self, Suggestion},
        wire::errand,
        write::{Done, Failure, Step},
    },
    json,
    remote::bridge::{errands::FEATURE, roads},
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

const ODD: &str = "Uzak bilgisayar anlaşılmayan bir yanıt verdi. Yeniden dene.";
const SHUT: &str = "Bağlantı kapalı. Yeniden bağlan, sonra tekrar dene.";
const LOCKED: &str = "Önce mesaj kutusunun üstünden yazmayı aç.";
/// The pauses between two questions about the same work.
const FIRST: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 60 });
const LAST: Duration = Duration::from_millis(400);

/// The way to one repository of another computer.
#[derive(Clone)]
pub(crate) struct Wire {
    pipe: Arc<Pipe>,
    /// Which project it is, and which repository in it.
    about: Value,
}
impl std::fmt::Debug for Wire {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Wire({})", self.about)
    }
}
impl Wire {
    /// The same for this repository below the project, whichever one the page shows now.
    pub(crate) fn to(mut self, nested: &str) -> Self {
        self.about["repo"] = match nested {
            "" => Value::Null,
            name => json!(name),
        };
        self
    }
    fn call(&self, op: &str, action: &str, mut ask: Value) -> Result<Value, String> {
        let Some(fields) = ask.as_object_mut() else {
            return Err(ODD.into());
        };
        for (key, value) in self.about.as_object().into_iter().flatten() {
            fields.entry(key.clone()).or_insert_with(|| value.clone());
        }
        fields.insert("op".into(), json!(op));
        fields.insert("action".into(), json!(action));
        self.pipe.exchange(ask).map(|(_, v)| v)
    }
    /// Begins this over there and waits for its end, which comes as JSON.
    pub(crate) fn run(
        &self,
        ask: Value,
        report: &mut dyn FnMut(Step),
        stop: &AtomicBool,
    ) -> Result<String, Failure> {
        let begun = self.call(FEATURE, "begin", ask)?;
        let key = json!({"run": begun["run"].as_str().ok_or(ODD)?});
        let (mut wait, mut stopped) = (FIRST, false);
        loop {
            thread::sleep(wait);
            wait = (wait * 2).min(LAST);
            if !stopped && stop.load(Ordering::Relaxed) {
                // It ends by itself then, and says how.
                stopped = self.call(FEATURE, "stop", key.clone()).is_ok()
            }
            let told = match self.call(FEATURE, "follow", key.clone()) {
                // The work goes on, only the question found no place in the line.
                Err(why) if crowded(&why) => continue,
                told => told?,
            };
            if told["pending"] == true {
                let step = told["step"].to_string();
                let step = json::parse(step.as_bytes());
                step.and_then(|v| errand::read_step(&v)).map(&mut *report);
                continue;
            }
            if told["done"].is_null() {
                let why = told["failed"].to_string();
                let why = json::parse(why.as_bytes()).ok_or(ODD)?;
                let why = errand::read_failure(&why);
                return Err(match why.message.is_empty() {
                    true => ODD.into(),
                    false => why,
                });
            }
            return Ok(told["done"].to_string());
        }
    }
    /// The same for a question that is answered soon.
    pub(crate) fn ask(&self, ask: Value) -> Result<String, String> {
        let told = self.run(ask, &mut |_| (), &AtomicBool::new(false));
        told.map_err(|why| why.message)
    }
    /// The same for work that ends with a sentence.
    pub(crate) fn work(
        &self,
        ask: Value,
        report: &mut dyn FnMut(Step),
        stop: &AtomicBool,
    ) -> Result<Done, Failure> {
        let told = self.run(ask, report, stop)?;
        let v = json::parse(told.as_bytes()).ok_or(ODD)?;
        Ok(errand::read_done(&v))
    }
    /// An assistant over there writes about these changes.
    pub(crate) fn words(
        &self,
        ask: Value,
        stop: &AtomicBool,
    ) -> Result<Suggestion, message::Failure> {
        let odd = |why: String| message::Failure::from(why);
        let told = self.run(ask, &mut |_| (), stop);
        let told = told.map_err(|why| odd(why.message))?;
        let v = json::parse(told.as_bytes()).ok_or_else(|| odd(ODD.into()))?;
        errand::read_suggestion(&v)
    }
    /// The same by a host that knows no more than plain commits.
    pub(crate) fn plain(&self, mut ask: Value) -> Result<Value, String> {
        for (key, value) in self.about.as_object().into_iter().flatten() {
            ask[key] = value.clone()
        }
        ask["op"] = json!(roads::FEATURE);
        self.pipe.clone().suite_request(ask).map(|(_, told)| told)
    }
    pub(crate) fn commit(&self, ask: Value) -> Result<Done, Failure> {
        let told = self.plain(ask)?;
        let words = told["notice"].as_str().unwrap_or_default();
        Ok(Done::new(clean(words), ""))
    }
}

impl App {
    /// The way to the repository that the chat with this number has open, whatever the host
    /// can do.
    fn wire_of(&self, id: u64) -> Result<(Wire, &Link), String> {
        let t = self.tabs.iter().find(|t| t.id == id).ok_or(SHUT)?;
        let far = t.ssh.as_ref().ok_or(SHUT)?;
        let link = self.ssh.links.get(&far.space).ok_or(SHUT)?;
        if link.pipe.closed() {
            return Err(SHUT.into());
        }
        let provider = t.chat.connection.provider().bin();
        let mut about = json!({"project": link.root, "provider": provider});
        if let Some(name) = t.nested() {
            about["repo"] = json!(name)
        }
        let pipe = link.pipe.clone();
        Ok((Wire { pipe, about }, link))
    }
    /// The same for what the Git page asks. `writes`: it changes something there, or runs a
    /// program that could.
    pub(crate) fn git_wire(&self, id: u64, writes: bool) -> Result<Wire, String> {
        let (wire, link) = self.wire_of(id)?;
        if !link.knows(FEATURE) {
            return Err(link.behind("bunu Git sayfasından yapamıyor"));
        }
        match writes && !link.write {
            true => Err(LOCKED.into()),
            false => Ok(wire),
        }
    }
    /// The way for a plain commit, which an older host can make as well.
    pub(crate) fn old_wire(&self, id: u64) -> Result<Wire, String> {
        let (wire, link) = self.wire_of(id)?;
        if !link.knows(roads::COMMITS) {
            return Err(link.behind("buradan commit edemiyor"));
        }
        match link.write {
            true => Ok(wire),
            false => Err(LOCKED.into()),
        }
    }
    /// A chat of the project that is on this computer works, or a helper of one. All of them
    /// have the same files.
    pub(crate) fn far_busy(&self, id: u64) -> bool {
        let space = |t: &Tab| t.ssh.as_ref().map(|far| far.space.clone());
        let Some(own) = self.tabs.iter().find(|t| t.id == id).and_then(space) else {
            return false;
        };
        let works = |t: &&Tab| t.busy || t.helpers() > 0;
        self.tabs
            .iter()
            .filter(works)
            .any(|t| space(t).as_ref() == Some(&own))
    }
}
