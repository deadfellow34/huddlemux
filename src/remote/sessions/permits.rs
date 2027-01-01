//! What an assistant of the terminal share asks for, on the page. Without `--approve` every
//! new request is refused, as before. With it a request of a turn that a page has begun waits
//! for the answer of a page. All pages have the same code, so all of them are asked. The first
//! answer counts, and each page answers under a name of its own for what it has drawn.
use super::*;
use crate::{
    json::{Value, quote},
    remote::{
        permit::{Offer, Place, Refusal},
        record,
    },
    rules::{Rules, Verdict},
    stream::{ROOM, visible},
};
use std::path::Path;

/// So long a request waits. The assistant hears a no then.
const WAIT: Duration = Duration::from_secs(30 * 60);
/// So many wait in one turn at once. The page shows the first.
const MOST: usize = 8;
const OFF: &str =
    "Bu paylaşımda izin verilemiyor. Bilgisayarında --write --approve ile yeniden başlat.";
const CHANGED: &str = "Bu istek değişti, yanıtlandı ya da süresi doldu. Son duruma bak.";
const WRONG: &str = "Bu isteğe böyle yanıt verilemez. İsteği sonuna kadar okuyup yeniden dene.";

pub(super) struct Waiting {
    key: u64,
    ask: Ask,
    offer: Offer,
    place: (String, String),
    words: bool,
    until: Instant,
    answer: Option<Answer>,
}
impl Waiting {
    fn new(key: u64, ask: Ask, chat: &str, dir: &str, words: bool) -> Result<Self, String> {
        let place = (chat.to_owned(), dir.to_owned());
        Ok(Self {
            offer: offer(&ask, &place, words)?,
            key,
            ask,
            place,
            words,
            until: Instant::now() + WAIT,
            answer: None,
        })
    }
    fn open(&self) -> bool {
        self.answer.is_none() && Instant::now() < self.until
    }
}
fn offer(ask: &Ask, (chat, folder): &(String, String), words: bool) -> Result<Offer, String> {
    let computer = record::computer();
    let outside = outside(ask, Path::new(folder));
    let place = Place {
        computer: &computer,
        chat,
        folder,
        words,
        outside,
    };
    Offer::new(ask, &place)
}
/// A page names itself with this. It says nothing about who holds it.
fn page(v: &Value<'_>) -> Result<String, String> {
    let who = v["who"].text();
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    let good = (16..=64).contains(&who.len()) && who.bytes().all(known);
    good.then(|| who.to_owned()).ok_or(BAD.into())
}
/// Whether a folder or a file that it names lies outside of the project, by the names. None:
/// it names none. What a command does itself nobody can tell from here.
fn outside(ask: &Ask, project: &Path) -> Option<bool> {
    let v = crate::json::parse(ask.detail.as_bytes())?;
    let named = PLACES.iter().map(|key| v[*key].text());
    let out = |place: &str| {
        let place = Path::new(place);
        let up = |part| matches!(part, std::path::Component::ParentDir);
        place.components().any(up) || place.is_absolute() && !place.starts_with(project)
    };
    named
        .filter(|place| !place.is_empty())
        .map(out)
        .reduce(|a, b| a || b)
}
const PLACES: &[&str] = &[
    "cwd",
    "workdir",
    "Cwd",
    "file_path",
    "filePath",
    "path",
    "Path",
];
/// The first text of this name. An assistant of ACP packs its fields once more.
fn named(v: &Value<'_>, name: &str, deep: usize) -> Option<String> {
    let text = v[name].text();
    if !text.trim().is_empty() {
        return Some(text.to_owned());
    }
    match v {
        Value::Object(all) if deep > 0 => all.iter().find_map(|(_, v)| named(v, name, deep - 1)),
        _ => None,
    }
}
/// What it was about, in one line. Something behind it says that there was more.
fn about(ask: &Ask) -> String {
    let v = crate::json::parse(ask.detail.as_bytes());
    let v = v.as_ref().unwrap_or(&Value::Null);
    let asked = ask.questions.first().map(|q| match q.text.as_str() {
        "" => q.title.clone(),
        text => text.to_owned(),
    });
    let keys = ["command", "file_path", "path", "url"];
    let first = asked.or_else(|| keys.iter().find_map(|key| named(v, key, 2)));
    let whole = first.unwrap_or_else(|| ask.action.clone());
    let whole = whole.trim();
    // Hidden first: a password that is cut in half would not be known as one.
    let line = visible(&crate::secrets::mask(
        whole.lines().next().unwrap_or_default(),
    ));
    let short: String = line.chars().take(200).collect();
    let more = whole.lines().count() > 1 || short.len() < line.len();
    short + if more { " …" } else { "" }
}
fn said(answer: &Answer) -> &'static str {
    match answer {
        Answer::Allow | Answer::Session => "Telefondan izin verildi",
        Answer::Deny | Answer::DenyWith(_) => "Telefondan reddedildi",
        Answer::Choices(_) => "Telefondan yanıtlandı",
    }
}
/// How a chat stands, for a page that looks elsewhere.
fn stand(turn: &Turn) -> Option<(String, &'static str)> {
    let p = turn.output.lock().ok()?;
    let first = p.permits.iter().find(|w| w.open());
    Some(match first {
        Some(w) if !w.ask.questions.is_empty() => (w.key.to_string(), "Sana soruyor"),
        Some(w) if w.ask.plan => (w.key.to_string(), "Plan onayı bekliyor"),
        Some(w) => (w.key.to_string(), "İzin bekliyor"),
        None if !p.done => (String::new(), ""),
        None if p.failed => ("end".into(), "Yanıt tamamlanamadı"),
        // Whoever has stopped it knows that.
        None if turn.cancel.load(Ordering::Acquire) => (String::new(), ""),
        // It is ready when the assistant has spoken of what it waits for.
        None if p.later => ("later".into(), ""),
        None => ("end".into(), "Yanıt hazır"),
    })
}

impl Turn {
    /// The request in front, as this page may answer it.
    pub(super) fn permit(&self, v: &Value<'_>) -> Result<String, String> {
        if !self.asks {
            return Ok(String::new());
        }
        let who = page(v)?;
        let mut p = self.output.lock().map_err(|_| STALE)?;
        let Some(w) = p.permits.iter_mut().find(|w| w.open()) else {
            return Ok(r#","permit":null"#.into());
        };
        if !w.offer.fresh() {
            w.offer = offer(&w.ask, &w.place, w.words)?
        }
        let (id, body) = (w.offer.name(&who), w.offer.body());
        // The page has it already.
        if v["shown"].text() == id {
            return Ok(format!(r#","permit":{{"id":"{id}"}}"#));
        }
        Ok(format!(
            r#","permit":{{"id":"{id}","body":{}}}"#,
            quote(body)
        ))
    }
    fn decide(&self, v: &Value<'_>, data: &[u8]) -> Result<String, String> {
        let who = page(v)?;
        let mut p = self.output.lock().map_err(|_| STALE)?;
        if p.done || self.cancel.load(Ordering::Acquire) {
            return Err(CHANGED.into());
        }
        let w = p.permits.iter_mut().find(|w| w.open()).ok_or(CHANGED)?;
        let answer = w.offer.answer(&w.ask, &who, v["permit"].text(), data);
        let answer = answer.map_err(|why| match why {
            Refusal::Stale => CHANGED,
            Refusal::Wrong => WRONG,
        })?;
        let line = format!("{}: {}", said(&answer), about(&w.ask));
        w.answer = Some(answer);
        p.steps.remark(&line);
        // What comes next is said by the assistant again.
        p.steps.remark("");
        Ok(line)
    }
}
impl Board {
    /// The pages may answer requests of the turns that they have begun.
    pub fn approving(mut self, on: bool) -> Self {
        self.approve = on && self.write;
        self
    }
    /// The answer of a page to a request.
    pub(super) fn decide(
        &self,
        key: u64,
        revision: u64,
        v: &Value<'_>,
        data: &[u8],
    ) -> Result<(), String> {
        if !self.approve || !self.write {
            return Err(OFF.into());
        }
        let turn = {
            let state = self.state.lock().map_err(|_| GONE)?;
            let slot = state.slots.get(&key).ok_or(GONE)?;
            if slot.revision != revision || !self.allowed(&slot.chat) {
                return Err(CHANGED.into());
            }
            slot.turn.clone().ok_or(CHANGED)?
        };
        let line = format!("{} · “{}” sohbeti", turn.decide(v, data)?, turn.title);
        // The answer was given. That it could not be written down is told and changes nothing.
        let failed = if cfg!(test) {
            None
        } else {
            record::add(&line).err()
        };
        if let Ok(mut told) = self.told.lock() {
            told.push(line);
            told.extend(failed)
        }
        Ok(())
    }
    /// How the chats stand that work here, for the notes of a page that is not in view.
    pub(super) fn stands(&self) -> Result<String, String> {
        let state = self.state.lock().map_err(|_| GONE)?;
        let all = state.slots.iter().filter_map(|(key, slot)| {
            let (id, kind) = stand(slot.turn.as_ref()?)?;
            let id = format!("{}.{id}", slot.revision);
            Some(format!("[{key},{},{}]", quote(&id), quote(kind)))
        });
        let all: Vec<_> = all.collect();
        Ok(format!(r#","stands":[{}]"#, all.join(",")))
    }
}
/// The part of `Sink` that asks, for a turn whose pages may answer.
impl RemoteSink<'_> {
    pub(super) fn asks(&mut self, key: u64, ask: &Ask) -> Option<Answer> {
        if !self.turn.asks {
            return Some(self.refused());
        }
        if ask.permission() && !ask.detail.is_empty() {
            match Rules::verdict(&self.dir, self.hud.connection, ask) {
                Verdict::Deny => return Some(Answer::Deny),
                Verdict::Allow => return Some(Answer::Allow),
                Verdict::Ask => {}
            }
        }
        let connection = self.hud.connection;
        let (chat, dir) = (&self.turn.title, clean(&self.dir.to_string_lossy()));
        let words = connection == crate::connection::Connection::Claude;
        let shown = ask.fits().then(|| ask.clone());
        let waiting = shown.and_then(|ask| Waiting::new(key, ask, chat, &dir, words).ok());
        let (Some(waiting), false) = (waiting, self.cancelled()) else {
            return Some(self.refused());
        };
        let full = {
            let mut p = self.turn.output.lock().expect("output");
            let full = p.permits.len() >= MOST || p.permits.iter().any(|w| w.key == key);
            if !full {
                p.permits.push(waiting)
            }
            full
        };
        full.then(|| self.refused())
    }
    fn refused(&mut self) -> Answer {
        self.turn.output.lock().expect("output").denied = true;
        Answer::Deny
    }
    /// Bytes of a permission that a page can show.
    pub(super) fn space(&self) -> usize {
        if self.turn.asks {
            ROOM
        } else {
            crate::stream::CARD
        }
    }
    pub(super) fn answered(&mut self) -> Option<(u64, Answer)> {
        let mut p = self.turn.output.lock().ok()?;
        let i = p.permits.iter().position(|w| !w.open())?;
        let w = p.permits.remove(i);
        Some((w.key, w.answer.unwrap_or_default()))
    }
    pub(super) fn taken_back(&mut self, key: u64) {
        if let Ok(mut p) = self.turn.output.lock() {
            p.permits.retain(|w| w.key != key)
        }
    }
    /// For an assistant that does nothing else until it has its answer.
    pub(super) fn asks_and_waits(&mut self, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        if let Some(answer) = self.asks(0, ask) {
            return answer;
        }
        while !self.cancelled() && alive() {
            if let Some((0, answer)) = self.answered() {
                let counts = alive() && !self.cancelled();
                return if counts { answer } else { Answer::Deny };
            }
            thread::sleep(Duration::from_millis(25))
        }
        self.taken_back(0);
        Answer::Deny
    }
}
#[cfg(test)]
mod tests;
