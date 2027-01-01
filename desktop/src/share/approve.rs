//! Requests of an assistant that are answered on another device. A device with this right
//! sees all of a request, and its answer counts for exactly that one, once. Everything is
//! looked at twice: when the order comes, and again when the window carries it out, because
//! the request, the device or its right may be gone by then.
use super::*;
use crate::permit::{Want, subject};
use huddlemux_core::{
    remote::{
        Page,
        permit::{Offer, Place, Refusal},
        record,
    },
    stream::Ask,
    time,
};

/// Lines of the log that the page of the share shows.
const TOLD: usize = 20;

/// The request that waits first, for the devices that may see it.
pub(super) struct Permit {
    pub(super) key: u64,
    /// Its name for a device that may only let documents be read.
    pub(super) external: String,
    pub(super) read: Option<String>,
    want: Want,
    ask: Ask,
    offer: Offer,
}
/// An answer that was found good and waits for the window.
#[derive(Debug)]
pub(super) struct Given {
    key: u64,
    name: String,
    answer: Answer,
}
/// A line of the log, with its time.
pub(super) struct Told {
    pub(super) at: i64,
    pub(super) words: String,
}

impl Permit {
    pub(super) fn new(t: &Tab, r: &Request, computer: &str) -> Option<Self> {
        let place = Place {
            computer,
            chat: &t.title,
            folder: &t.chat.cwd.display().to_string(),
            words: t.chat.connection == Connection::Claude,
            outside: r.outside,
        };
        Some(Self {
            key: r.key,
            external: random_code().ok()?,
            read: safe_read(t, r),
            want: Want::of(&r.ask),
            ask: r.ask.clone(),
            offer: Offer::new(&r.ask, &place).ok()?,
        })
    }
    /// It was shown for so long that it needs a new name.
    pub(super) fn old(&self) -> bool {
        !self.offer.fresh()
    }
    /// What this device sees of it. The whole request holds commands and paths as they are,
    /// so only a device that may answer it gets that.
    pub(super) fn page(&self, rights: Rights, device: &str) -> Value {
        if rights.approve {
            json!({"id":self.offer.name(device),"body":self.offer.body()})
        } else if rights.decide && self.want == Want::Permission {
            json!({"id":self.external,"read":self.read})
        } else {
            Value::Null
        }
    }
    /// What an order for it becomes, or why it is refused.
    pub(super) fn order(
        &self,
        rights: Rights,
        device: &str,
        name: &str,
        data: &Value,
    ) -> Result<Act, Page> {
        if rights.approve && data.get("digest").is_some() {
            let data = data.to_string();
            let answer = self.offer.answer(&self.ask, device, name, data.as_bytes());
            return match answer {
                Ok(answer) => Ok(Act::Approve(Given {
                    key: self.key,
                    name: name.into(),
                    answer,
                })),
                Err(Refusal::Stale) => Err(Page::Conflict),
                Err(Refusal::Wrong) => Err(Page::Denied),
            };
        }
        if !rights.decide {
            return Err(Page::Denied);
        }
        if self.want != Want::Permission || self.external != name {
            return Err(Page::Conflict);
        }
        match data["allow"].as_bool() {
            Some(yes) if !yes || self.read.is_some() => Ok(Act::Answer(self.key, yes)),
            _ => Err(Page::Denied),
        }
    }
    /// Whether the answer is still one to the request that waits in the tab now.
    fn fits(&self, given: &Given, device: &str, t: &Tab) -> bool {
        let waits = |r: &&Request| r.key == given.key && r.turn == t.turn;
        self.key == given.key
            && self.offer.fresh()
            && self.offer.name(device) == given.name
            && t.pending
                .iter()
                .find(waits)
                .is_some_and(|r| r.ask == self.ask)
    }
}
fn safe_read(t: &Tab, r: &Request) -> Option<String> {
    // All commands, writes, external paths and agent-defined actions stay local.
    if t.ssh.is_some()
        || !t.chat.connection.subscription()
        || t.chat.connection.provider().bin() != "claude"
        || !r.ask.permission()
        || r.ask.action != "Read"
    {
        return None;
    }
    let args: Value = serde_json::from_str(&r.ask.detail).ok()?;
    let file = args["file_path"].as_str()?;
    matches!(
        file,
        "README.md" | "Cargo.toml" | "CHANGELOG.md" | "LICENSE"
    )
    .then(|| file.into())
}

/// Whether a device may still do this. Its right may have been taken since it asked.
pub(super) fn may(rights: Rights, act: &Act) -> bool {
    match act {
        Act::Send(..) | Act::New(_) => rights.write,
        Act::Stop => rights.cancel,
        Act::Answer(..) => rights.decide,
        Act::Approve(_) => rights.approve,
    }
}
/// A yes to reading a document, or a no, of a device that may do no more than that.
pub(super) fn decide(tab: &mut Tab, key: u64, yes: bool) -> bool {
    let waits = |p: &Request| {
        let known = p.key == key && p.turn == tab.turn && p.ask.permission();
        known && (!yes || safe_read(tab, p).is_some())
    };
    let (Some(i), Some(w)) = (tab.pending.iter().position(waits), &tab.worker) else {
        return false;
    };
    let answer = if yes { Answer::Allow } else { Answer::Deny };
    let ok = w.answer(&tab.pending[i], answer);
    if ok {
        tab.pending.remove(i);
    }
    ok
}
/// What was said about a request, as the chat and the log tell it.
fn said(answer: &Answer) -> &'static str {
    match answer {
        Answer::Allow | Answer::Session => "Telefondan izin verildi",
        Answer::Deny | Answer::DenyWith(_) => "Telefondan reddedildi",
        Answer::Choices(_) => "Telefondan yanıtlandı",
    }
}
/// What it was about, in one line.
fn about(r: &Request) -> String {
    let first = r.ask.questions.first();
    let asked = first.map(|q| if q.text.is_empty() { &q.title } else { &q.text });
    let named = asked.map(|text| crate::view::cut(text, 160).to_string());
    let named = named.or_else(|| r.ask.plan.then(|| "Plan".to_owned()));
    let named = named.or_else(|| subject(r));
    named.unwrap_or_else(|| huddlemux_core::stream::visible(&r.ask.action))
}
/// Hands an answer to the assistant that waits for it. None when it does not fit any more or
/// nobody took it; then the request goes on waiting. The words are for the log.
pub(super) fn carry(
    app: &mut App,
    idx: usize,
    permit: Option<&Permit>,
    given: Given,
    device: (&str, &str),
) -> Option<(iced::Task<crate::app::Msg>, String)> {
    let t = &app.tabs[idx];
    let (device, kind) = device;
    if !permit?.fits(&given, device, t) {
        return None;
    }
    let (id, turn) = (t.id, t.turn);
    let r = t.pending.iter().find(|r| r.key == given.key)?;
    let (what, words) = (about(r), said(&given.answer));
    let line = format!("{words} · {kind} · “{}” sohbeti · {what}", t.title);
    let task = app.respond(id, turn, given.key, given.answer);
    let t = &mut app.tabs[idx];
    if t.pending.iter().any(|r| r.key == given.key) {
        return None;
    }
    if let Some(d) = t.reply() {
        d.replied(&what, &format!("{words} · {kind}"))
    }
    Some((task, line))
}
impl State {
    /// Keeps a line in view on the page of the share, and in the file of all shares.
    pub(super) fn tell(&mut self, words: String) {
        // Somebody can look over the shoulder of whoever has this page open.
        let words = huddlemux_core::secrets::mask(&words).into_owned();
        // The answer was given. That it could not be written down is told and changes nothing.
        let failed = if cfg!(test) {
            None
        } else {
            record::add(&words).err()
        };
        for words in std::iter::once(words).chain(failed) {
            if self.told.len() == TOLD {
                self.told.pop_front();
            }
            self.told.push_back(Told {
                at: time::now(),
                words,
            })
        }
    }
}

#[cfg(test)]
mod tests;
