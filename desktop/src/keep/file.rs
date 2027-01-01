//! What is kept between two runs, as one JSON file with a version and bounds.
use super::over::Rights;
use crate::{along::Along, apart::Place, pictures::Selection};
use huddlemux_core::{
    accounts::Account,
    chat::validate,
    connection::Connection,
    context_size::Size,
    hands::By,
    json::{self, Value, quote},
    model::title,
    picture,
};
use std::{cmp::Reverse, path::PathBuf};

const VERSION: u64 = 1;
/// A longer message could not be sent either.
pub(super) const TEXT: usize = crate::composer::MOST;
/// As many as a queue takes.
pub(super) const WAITING: usize = 16;
pub(super) const CHATS: usize = 300;
/// The whole file.
pub(super) const BYTES: usize = 2 * 1024 * 1024;
/// Longest name of a chat, a computer or a picture.
const NAME: usize = 4096;

/// The size of the window while it is not maximised, in units of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
    /// The size of the screen it stood on, where the system tells it.
    pub screen: Option<(f32, f32)>,
}
/// Whether something on a screen can be so wide or high.
pub(super) fn real(side: f32) -> bool {
    (100. ..=20_000.).contains(&side)
}
/// A message that waits, and the files that go with it.
#[derive(Clone, Debug, Default, Hash, PartialEq)]
pub(crate) struct Waiting {
    pub text: String,
    pub pictures: Vec<Selection>,
}
/// The part of the box already restored by earlier clicks. Keep only the
/// boundary and a fingerprint of its exact words and file selections.
#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub(super) struct Prefix {
    pub bytes: usize,
    pub files: usize,
    stamp: u64,
}
impl Prefix {
    pub fn new(text: &str, pictures: &[Selection]) -> Self {
        Self {
            bytes: text.len(),
            files: pictures.len(),
            stamp: super::number((text, pictures)),
        }
    }
    pub fn matches(self, text: &str, pictures: &[Selection]) -> bool {
        let Some((head, rest)) = text.split_at_checked(self.bytes) else {
            return false;
        };
        !head.trim().is_empty()
            && head.trim_end() == head
            && (rest.is_empty() || rest.starts_with("\n\n"))
            && pictures
                .get(..self.files)
                .is_some_and(|files| self == Self::new(head, files))
    }
    fn encode(self) -> String {
        format!(
            r#","restored":[{},{},{}]"#,
            self.bytes, self.files, self.stamp
        )
    }
    fn decode(value: &Value<'_>) -> Option<Self> {
        let [bytes, files, stamp] = value.items() else {
            return None;
        };
        Some(Self {
            bytes: bytes.number()?,
            files: files.number()?,
            stamp: stamp.number()?,
        })
    }
}
/// The host owns the text of an SSH row. These local files may only return
/// to the same row. Keep them separate from messages to enqueue.
#[derive(Clone, Debug, Hash, PartialEq)]
pub(crate) struct Attached {
    pub id: u64,
    pub turn: u64,
    pub file_revision: u64,
    /// Only set after this desktop has actually submitted the files.
    pub delivery: String,
    pub message: Waiting,
    /// A separate, uncommitted editor. It has its own attachment limit.
    pub edit: Option<Waiting>,
}
impl Attached {
    fn encode(&self) -> String {
        format!(
            r#"{{"id":{},"turn":{},"file_revision":{},"delivery":{},"message":{},"edit":{}}}"#,
            self.id,
            self.turn,
            self.file_revision,
            quote(&self.delivery),
            self.message.encode(),
            self.edit
                .as_ref()
                .map_or_else(|| "null".into(), Waiting::encode)
        )
    }
    fn decode(v: &Value<'_>, staged: bool) -> Option<Self> {
        let message = Waiting::decode(&v["message"]);
        let id = v["id"].number()?;
        let edit = v["edit"]["text"]
            .exists()
            .then(|| Waiting::decode(&v["edit"]));
        if id == 0
            || (!staged && message.pictures.is_empty() && edit.is_none())
            || message.pictures.len() != v["message"]["pictures"].items().len()
            || edit
                .as_ref()
                .is_some_and(|e| e.pictures.len() != v["edit"]["pictures"].items().len())
        {
            return None;
        }
        let ticket = v["delivery"].text();
        Some(Self {
            id,
            turn: v["turn"].number()?,
            file_revision: v["file_revision"].number().unwrap_or(0),
            delivery: if ticket.len() == 32 {
                ticket.to_owned()
            } else {
                String::new()
            },
            message,
            edit,
        })
    }
}
/// What the user wrote in a chat and nobody else has.
#[derive(Clone, Debug, Default, Hash, PartialEq)]
pub(crate) struct Words {
    /// The message box.
    pub text: String,
    /// The pictures in it. They are not copied, only named.
    pub pictures: Vec<Selection>,
    /// What goes with it besides: notes on lines.
    pub along: Along,
    /// Manual recovery cards, separate from the draft and automatic queue.
    pub held: Vec<Waiting>,
    pub(super) restored: Option<Prefix>,
    /// Messages that wait, in their order.
    pub queue: Vec<Waiting>,
    pub remote: Vec<Attached>,
    /// The complete, paused SSH queue is still held here during handoff.
    pub staged: bool,
    /// The box held more than is kept.
    pub cut: bool,
    /// The file had no room for all of them.
    pub short: bool,
    /// The first of them was sent already, but no answer came.
    pub sent: bool,
    /// They were to go with excerpts of another chat, which are not kept.
    pub carried: bool,
    /// They were for the next assistant of the chat, which had heard nothing yet.
    pub unchanged: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub connection: Connection,
    pub account: Account,
    /// None for a chat that was never sent.
    pub id: Option<String>,
    pub dir: PathBuf,
    /// The computer and the project of a chat that runs elsewhere.
    pub space: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub agent_limit: Option<std::num::NonZeroU8>,
    /// Who does its sub-agents, where that is not what the settings say.
    pub hands: Option<By>,
    /// Only for a chat that was never sent. The others have a file of their own for it.
    pub context_size: Option<Size>,
    pub title: String,
    /// The user gave the title.
    pub named: bool,
    pub words: Words,
    /// It will begin in a copy of its project.
    pub place: Option<Place>,
    /// Comes back by itself. The others only give their words back.
    pub open: bool,
    pub active: bool,
    /// When the chat was used or its words changed last, in seconds since 1970.
    pub at: i64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Kept {
    /// When it was written.
    pub at: i64,
    pub frame: Option<Frame>,
    /// Open chats stand in their order.
    pub chats: Vec<Entry>,
    /// Only for a chat that goes to a window of its own.
    pub rights: Option<Rights>,
}
/// Why nothing in a file can be used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Fault {
    Damaged,
    /// A newer Ortak wrote it.
    Newer,
}

#[cfg(any(test, feature = "visual-test"))]
impl From<&str> for Waiting {
    fn from(text: &str) -> Self {
        Self {
            text: text.into(),
            pictures: Vec::new(),
        }
    }
}
impl Waiting {
    fn encode(&self) -> String {
        let (text, pictures) = (quote(&self.text), files(&self.pictures));
        format!(r#"{{"text":{text},"pictures":{pictures}}}"#)
    }
    fn decode(v: &Value<'_>) -> Self {
        Self {
            text: v["text"].text().to_owned(),
            pictures: paths(v),
        }
    }
}
// Keep the original paths array readable by older clients. An optional
// parallel array identifies the selected versions without probing the disk.
fn files(paths: &[Selection]) -> String {
    let names = paths.iter().map(|s| quote(&s.path.to_string_lossy()));
    let mut out = format!("[{}]", names.collect::<Vec<_>>().join(","));
    if paths.iter().any(|s| s.version.is_some()) {
        let stamps = paths
            .iter()
            .map(|s| quote(s.version.as_deref().unwrap_or("")));
        out.push_str(&format!(
            r#","versions":[{}]"#,
            stamps.collect::<Vec<_>>().join(",")
        ));
    }
    out
}
fn paths(v: &Value<'_>) -> Vec<Selection> {
    let versions = v["versions"].items();
    v["pictures"]
        .items()
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let path = PathBuf::from(item.text());
            if !path.is_absolute() || path.as_os_str().len() > NAME {
                return None;
            }
            let version = versions
                .get(i)
                .map(Value::text)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(160).collect());
            Some(Selection { path, version })
        })
        .take(picture::MOST)
        .collect()
}
impl Words {
    pub fn is_empty(&self) -> bool {
        let box_ = self.text.trim().is_empty() && self.pictures.is_empty();
        box_ && self.along.is_empty()
            && self.held.is_empty()
            && self.queue.is_empty()
            && self.remote.is_empty()
    }
    /// Keeps the bounds. The beginning of a text says more than its end.
    pub fn bounded(mut self) -> Self {
        // What stands beside the text may be too long to be sent. That is the user's to
        // shorten, so it is kept as long as the file has room.
        self.cut |= self.text.len() > TEXT;
        let queue = self.queue.into_iter();
        let sound = |m: &Waiting| !m.text.trim().is_empty() && m.text.len() <= TEXT;
        // Recovery cards count toward the file budget, independently of
        // the follow-up queue's row limit.
        self.held.retain(sound);
        self.pictures.truncate(picture::MOST);
        self.text = head(self.text);
        self.restored = self
            .restored
            .filter(|p| !self.held.is_empty() && p.matches(&self.text, &self.pictures));
        self.remote.retain(|a| sound(&a.message));
        for a in &mut self.remote {
            if let Some(edit) = &mut a.edit {
                self.cut |= edit.text.len() > TEXT;
                edit.text = head(std::mem::take(&mut edit.text));
            }
        }
        self.short |= self.remote.len() > WAITING;
        self.remote.truncate(WAITING);
        Self {
            queue: queue.filter(sound).take(WAITING).collect(),
            ..self
        }
    }
    /// As much of them as there is room for: the message box, then the message
    /// that got no answer, then the newest of those that wait, then what stands beside
    /// the box.
    fn within(&self, mut left: usize) -> Self {
        let mut fits = |size: usize| {
            let fits = size <= left;
            left -= if fits { size } else { 0 };
            fits
        };
        let mut text = self.text.as_str();
        while !fits(quote(text).len()) && !text.is_empty() {
            text = &text[..text.floor_char_boundary(text.len() / 2)]
        }
        let pictures = fits(files(&self.pictures).len());
        let held: Vec<_> = self
            .held
            .iter()
            .take_while(|m| fits(m.encode().len() + 1))
            .cloned()
            .collect();
        let first = usize::from(self.sent && !self.queue.is_empty());
        let order = (0..first).chain((first..self.queue.len()).rev());
        let mut kept: Vec<usize> = order
            .take_while(|&i| fits(self.queue[i].encode().len() + 1))
            .collect();
        kept.sort();
        let remote = self
            .remote
            .iter()
            .take_while(|a| fits(a.encode().len() + 1))
            .cloned()
            .collect();
        let along = fits(self.along.encode().len());
        let restored = self.restored.filter(|p| {
            !held.is_empty()
                && (pictures || p.files == 0)
                && p.matches(text, &self.pictures)
                && fits(p.encode().len())
        });
        Self {
            text: text.to_owned(),
            pictures: self.pictures.iter().filter(|_| pictures).cloned().collect(),
            along: if along {
                self.along.clone()
            } else {
                Along::default()
            },
            sent: self.sent && (first == 0 || kept.first() == Some(&0)),
            held,
            restored,
            queue: kept.into_iter().map(|i| self.queue[i].clone()).collect(),
            remote,
            short: true,
            ..*self
        }
    }
    /// Both of them, `self` first. Nothing stands there twice.
    pub fn join(self, other: Self) -> Self {
        let mut text = match (self.text.trim(), other.text.trim()) {
            (a, b) if a.contains(b) => self.text,
            (a, b) if b.contains(a) => other.text,
            _ => format!("{}\n\n{}", self.text.trim_end(), other.text),
        };
        let mut pictures = self.pictures;
        let mut queue = self.queue;
        let mut held = self.held;
        for message in other.held {
            if !held.contains(&message) {
                held.push(message);
            }
        }
        let mut remote = self.remote;
        for item in other.remote {
            if !remote.contains(&item) {
                remote.push(item);
            }
        }
        for message in other.queue {
            if !queue.contains(&message) {
                queue.push(message)
            }
        }
        // What no queue takes is still there in the box.
        let mut more = other.pictures;
        for message in queue.split_off(queue.len().min(WAITING)) {
            let gap = if text.trim().is_empty() { "" } else { "\n\n" };
            text = format!("{}{gap}{}", text.trim_end(), message.text);
            more.extend(message.pictures)
        }
        for picture in more {
            if !pictures.contains(&picture) {
                pictures.push(picture)
            }
        }
        Self {
            text,
            pictures,
            along: self.along.join(other.along),
            held,
            restored: self.restored.or(other.restored),
            queue,
            remote,
            cut: self.cut || other.cut,
            short: self.short || other.short,
            sent: self.sent || other.sent,
            carried: self.carried || other.carried,
            unchanged: self.unchanged || other.unchanged,
            staged: self.staged || other.staged,
        }
        .bounded()
    }
}
/// As much of a text as is kept, without half a letter.
fn head(mut text: String) -> String {
    if text.len() > TEXT {
        let end = (0..=TEXT).rev().find(|&i| text.is_char_boundary(i));
        text.truncate(end.unwrap_or(0))
    }
    text
}

impl Entry {
    pub(super) fn has_saved_content(&self) -> bool {
        !self.words.is_empty() || self.id.is_some() && self.chooses_agents()
    }
    /// It has its own say about its sub-agents.
    pub(super) fn chooses_agents(&self) -> bool {
        self.agent_limit.is_some() || self.hands.is_some()
    }
    /// Two names for one chat. A chat that was never sent is only itself.
    pub fn same_chat(&self, other: &Self) -> bool {
        self.id.is_some()
            && self.id == other.id
            && self.connection == other.connection
            && self.space == other.space
    }
    /// Nothing would be new in `other`, which was never sent either.
    fn repeats(&self, other: &Self) -> bool {
        let same = Self {
            open: other.open,
            active: other.active,
            at: other.at,
            ..self.clone()
        };
        self.id.is_none() && same == *other
    }
    /// The chat without any of its words.
    fn bare(&self) -> Self {
        Self {
            connection: self.connection,
            account: self.account,
            id: self.id.clone(),
            dir: self.dir.clone(),
            space: self.space.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            title: self.title.clone(),
            words: Words {
                short: true,
                ..Words::default()
            },
            ..*self
        }
    }
    /// The chat in so many bytes. None when nothing of it could come back.
    fn shortened(&self, room: usize) -> Option<Row> {
        let bare = self.bare();
        let left = room.checked_sub(bare.encode().len())?;
        let words = self.words.within(left);
        let entry = Self { words, ..bare };
        let row = entry.encode();
        (entry.open || entry.has_saved_content()).then_some((Some(entry), row))
    }
    fn encode(&self) -> String {
        let maybe = |s: &Option<String>| quote(s.as_deref().unwrap_or_default());
        let words = &self.words;
        let queue = words.queue.iter().map(Waiting::encode);
        // Keep the original single card readable by earlier versions.
        let mut held = words.held.iter().map(Waiting::encode);
        let first = held.next().unwrap_or_else(|| "null".into());
        let restored = words.restored.map_or_else(String::new, Prefix::encode);
        let limit = self
            .agent_limit
            .map_or_else(String::new, |n| format!(r#","agent_limit":{n}"#));
        let hands = self
            .hands
            .map_or_else(String::new, |by| format!(r#","hands":"{}""#, by.name()));
        let size = self.context_size.filter(|_| self.id.is_none());
        let size = size.map_or_else(String::new, |size| {
            format!(r#","context_size":{}"#, quote(&size.word()))
        });
        let account = match self.account.usual() {
            true => String::new(),
            false => format!(r#","account":"{}""#, self.account),
        };
        format!(
            r#"{{"connection":{},"id":{},"dir":{},"space":{},"model":{},"effort":{}{limit}{hands}{size}{account},"title":{},"named":{},"place":{},"open":{},"active":{},"at":{},"cut":{},"short":{},"sent":{},"carried":{},"unchanged":{},"staged":{},"held":{first},"more_held":[{}]{restored},"queue":[{}],"remote":[{}],"pictures":{},"along":{},"text":{}}}"#,
            quote(&self.connection.command()),
            maybe(&self.id),
            quote(&self.dir.to_string_lossy()),
            maybe(&self.space),
            maybe(&self.model),
            maybe(&self.effort),
            quote(&self.title),
            self.named,
            quote(self.place.map_or("", Place::word)),
            self.open,
            self.active,
            self.at,
            words.cut,
            words.short,
            words.sent,
            words.carried,
            words.unchanged,
            words.staged,
            held.collect::<Vec<_>>().join(","),
            queue.collect::<Vec<_>>().join(","),
            words
                .remote
                .iter()
                .map(Attached::encode)
                .collect::<Vec<_>>()
                .join(","),
            files(&words.pictures),
            words.along.encode(),
            quote(&words.text),
        )
    }
    /// None when it does not name a chat that this Ortak knows.
    fn decode(v: &Value<'_>) -> Option<Self> {
        let (verb, name) = v["connection"].text().split_once(' ')?;
        let word = |key: &str| Some(v[key].text().to_owned()).filter(|s| !s.is_empty());
        let choice = |key: &str| word(key).filter(|s| validate(s).is_ok());
        let (id, space) = (word("id"), word("space"));
        if [&id, &space].into_iter().flatten().any(|s| s.len() > NAME) {
            return None;
        }
        let staged = v["staged"].yes() && space.is_some();
        let words = Words {
            staged,
            text: v["text"].text().to_owned(),
            pictures: paths(v),
            along: Along::decode(&v["along"]),
            restored: Prefix::decode(&v["restored"]),
            held: v["held"]["text"]
                .exists()
                .then(|| Waiting::decode(&v["held"]))
                .into_iter()
                .chain(v["more_held"].items().iter().map(Waiting::decode))
                .collect(),
            queue: v["queue"].items().iter().map(Waiting::decode).collect(),
            remote: if staged || id.is_some() && space.is_some() {
                v["remote"]
                    .items()
                    .iter()
                    .filter_map(|v| Attached::decode(v, staged))
                    .collect()
            } else {
                Vec::new()
            },
            cut: v["cut"].yes(),
            // 0.10.0 does not know it and left the whole chat out.
            short: v["short"].yes(),
            sent: v["sent"].yes(),
            carried: v["carried"].yes(),
            unchanged: v["unchanged"].yes(),
        };
        Some(Self {
            connection: Connection::slash(verb, name).ok()?,
            // A chat with words in it is worth more than this.
            account: Account::parse(v["account"].text()).unwrap_or_default(),
            id,
            // Never a folder that depends on where Ortak was started.
            dir: Some(PathBuf::from(v["dir"].text()))
                .filter(|dir| dir.is_absolute())
                .unwrap_or_default(),
            space,
            model: choice("model"),
            effort: choice("effort"),
            agent_limit: v["agent_limit"].number(),
            hands: By::parse(v["hands"].text()),
            context_size: Size::parse(v["context_size"].text()),
            title: title(v["title"].text()),
            named: v["named"].yes(),
            place: Place::read(v["place"].text()),
            words: words.bounded(),
            open: v["open"].yes(),
            active: v["active"].yes(),
            at: v["at"].number()?,
        })
    }
}

/// A chat as it stands in the file, and the chat itself where it had to be
/// shortened.
type Row = (Option<Entry>, String);
/// What the file has room for. None is a chat that is left out. An open one
/// comes back in any case, if need be without its oldest words: its messages
/// stand in its log. The oldest get what is left, and those that are not open
/// come after the open ones.
fn fitting(chats: &[Entry]) -> Vec<Option<Row>> {
    let mut rows: Vec<Option<String>> = chats.iter().map(|e| Some(e.encode())).collect();
    let mut ranks: Vec<usize> = (0..chats.len()).collect();
    ranks.sort_by_key(|&i| {
        let e = &chats[i];
        // A limit alone must never displace a draft.
        let limit_only = !e.open && e.chooses_agents() && e.words.is_empty();
        Reverse((e.open, !limit_only, e.active, e.at))
    });
    ranks.truncate(CHATS);
    // Some of it is for what stands around the chats.
    let mut left = BYTES - 1024;
    let whole: usize = rows.iter().flatten().map(|row| row.len() + 2).sum();
    let mut places = vec![0; chats.len()];
    if whole > left {
        for &i in ranks.iter().filter(|&&i| chats[i].open) {
            let size = chats[i].bare().encode().len() + 2;
            if size <= left {
                left -= size;
                places[i] = size
            }
        }
    }
    let mut fits: Vec<Option<Row>> = chats.iter().map(|_| None).collect();
    for i in ranks {
        let room = left + places[i];
        let row = rows[i].take().filter(|row| row.len() + 2 <= room);
        fits[i] = match row {
            Some(row) => Some((None, row)),
            None => chats[i].shortened(room.saturating_sub(2)),
        };
        left = room - fits[i].as_ref().map_or(0, |(_, row)| row.len() + 2)
    }
    fits
}
/// As many of the chats as the file may hold, in the same order.
pub(super) fn bounded(chats: Vec<Entry>) -> Vec<Entry> {
    let fits = fitting(&chats);
    let chats = chats.into_iter().zip(fits);
    let kept = chats.filter_map(|(e, row)| row.map(|(short, _)| short.unwrap_or(e)));
    kept.collect()
}

impl Frame {
    fn encode(self) -> String {
        let screen = self
            .screen
            .map_or("[]".into(), |(w, h)| format!("[{w},{h}]"));
        format!(
            r#"{{"width":{},"height":{},"maximized":{},"screen":{screen}}}"#,
            self.width, self.height, self.maximized
        )
    }
    fn decode(v: &Value<'_>) -> Option<Self> {
        let side = |v: &Value<'_>| v.number().filter(|n| real(*n));
        let screen = match v["screen"].items() {
            [w, h] => side(w).zip(side(h)),
            _ => None,
        };
        Some(Self {
            width: side(&v["width"])?,
            height: side(&v["height"])?,
            maximized: v["maximized"].yes(),
            screen,
        })
    }
}

impl Kept {
    pub fn encode(&self) -> String {
        let rows = fitting(&self.chats).into_iter().flatten();
        let rows: Vec<String> = rows.map(|(_, row)| row).collect();
        let rights = self.rights.map(Rights::encode);
        let rights = rights.map(|rights| format!("\"rights\":{rights},"));
        format!(
            "{{\"version\":{VERSION},{}\"at\":{},\"window\":{},\"chats\":[\n{}\n]}}\n",
            rights.unwrap_or_default(),
            self.at,
            self.frame.map_or("null".into(), Frame::encode),
            rows.join(",\n")
        )
    }
    /// What a file says, and whether all of it was understood.
    pub fn decode(data: &[u8]) -> Result<(Self, bool), Fault> {
        let v = json::parse(data).ok_or(Fault::Damaged)?;
        match v["version"].number::<u64>() {
            Some(VERSION) => (),
            Some(n) if n > VERSION => return Err(Fault::Newer),
            _ => return Err(Fault::Damaged),
        }
        let Value::Array(rows) = &v["chats"] else {
            return Err(Fault::Damaged);
        };
        let chats: Vec<Entry> = rows.iter().filter_map(Entry::decode).collect();
        let whole = chats.len() == rows.len();
        let kept = Self {
            at: v["at"].number().unwrap_or(0),
            frame: Frame::decode(&v["window"]),
            chats: bounded(chats),
            rights: Rights::decode(&v["rights"]),
        };
        Ok((kept, whole))
    }
    /// What two windows left, `self` first. A chat that stands in both comes
    /// once, with the words of both.
    pub fn join(mut self, other: Self) -> Self {
        let settled = self.chats.iter().any(|e| e.active);
        for mut new in other.chats {
            new.active &= !settled;
            if let Some(old) = self.chats.iter_mut().find(|e| e.same_chat(&new)) {
                old.words = std::mem::take(&mut old.words).join(new.words);
                old.open |= new.open;
                old.active |= new.active;
                old.at = old.at.max(new.at);
            } else if !self.chats.iter().any(|e| e.repeats(&new)) {
                self.chats.push(new)
            }
        }
        Self {
            at: self.at.max(other.at),
            frame: self.frame.or(other.frame),
            chats: bounded(self.chats),
            rights: self.rights,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::connection::Profile;

    fn entry(id: &str, text: &str, at: i64) -> Entry {
        Entry {
            connection: Connection::Codex,
            account: Account::USUAL,
            id: Some(id.to_owned()).filter(|s| !s.is_empty()),
            dir: std::env::temp_dir().join("kargo \"takip\""),
            space: None,
            model: None,
            effort: None,
            agent_limit: None,
            hands: None,
            context_size: None,
            title: "Kargo takibi".into(),
            named: false,
            place: None,
            words: Words {
                along: Along::default(),
                text: text.into(),
                ..Words::default()
            },
            open: true,
            active: false,
            at,
        }
    }
    fn kept(chats: Vec<Entry>) -> Kept {
        Kept {
            at: 7,
            chats,
            ..Kept::default()
        }
    }
    fn picture(name: &str) -> Selection {
        Selection {
            path: std::env::temp_dir().join(name),
            version: None,
        }
    }
    fn read(kept: &Kept) -> Kept {
        let (read, whole) = Kept::decode(kept.encode().as_bytes()).unwrap();
        assert!(whole);
        read
    }
    fn ids(kept: &Kept) -> Vec<&str> {
        let ids = kept.chats.iter().map(|e| e.id.as_deref().unwrap_or("-"));
        ids.collect()
    }

    #[test]
    fn everything_comes_back_as_it_was() {
        let far = Entry {
            connection: Connection::LocalAcp(Profile::Copilot),
            account: Account::parse("00000000000000aa").unwrap(),
            space: Some("deniz@ofis:22#/home/deniz/iş".into()),
            model: Some("gpt-6.3".into()),
            effort: Some("high".into()),
            named: true,
            open: false,
            words: Words {
                text: "  Satır\r\n\t\"tırnak\" \\ \u{1} 🙂\n".into(),
                pictures: vec![picture("ekran \"1\".png"), picture("ş.jpg")],
                along: crate::along::sample("Bu \"satır\" ne?"),
                held: vec!["Önceki".into(), "Sonraki".into()],
                restored: None,
                remote: vec![Attached {
                    id: 12,
                    turn: 8,
                    file_revision: 42,
                    delivery: "a".repeat(32),
                    edit: Some(Waiting {
                        text: "Kaydedilmemiş".into(),
                        pictures: vec![picture("yeni.png")],
                    }),
                    message: Waiting {
                        text: "Uzaktaki soru".into(),
                        pictures: vec![picture("ek.png")],
                    },
                }],
                queue: vec![
                    "bir".into(),
                    Waiting {
                        text: "/tmp/a.txt oku\niki".into(),
                        pictures: vec![picture("iki.webp")],
                    },
                ],
                cut: true,
                short: true,
                sent: true,
                carried: true,
                unchanged: true,
                staged: false,
            },
            ..entry("o-1", "", -3)
        };
        let new = Entry {
            connection: Connection::Anthropic,
            account: Account::USUAL,
            active: true,
            ..entry("", "Yarım kalan", 12)
        };
        let all = Kept {
            frame: Some(Frame {
                width: 1092.8,
                height: 614.4,
                maximized: true,
                screen: Some((1366., 768.5)),
            }),
            ..kept(vec![entry("a", "", 1), far, new])
        };
        assert_eq!(read(&all), all);
        assert_eq!(read(&Kept::default()), Kept::default());
        for connection in Connection::ALL {
            let one = kept(vec![Entry {
                connection: *connection,
                account: Account::USUAL,
                ..entry("a", "", 1)
            }]);
            assert_eq!(read(&one), one);
        }
    }
    #[test]
    fn a_damaged_or_newer_file_is_told_apart() {
        let sound = kept(vec![entry("a", "bir", 1), entry("b", "iki", 2)]).encode();
        for damaged in [
            "",
            "bozuk",
            "[]",
            "{}",
            r#"{"version":0,"chats":[]}"#,
            r#"{"version":"1","chats":[]}"#,
            r#"{"version":1}"#,
            r#"{"version":1,"chats":{}}"#,
            &sound[..sound.len() / 2],
        ] {
            assert_eq!(Kept::decode(damaged.as_bytes()), Err(Fault::Damaged));
        }
        let newer = sound.replacen("\"version\":1", "\"version\":2", 1);
        assert_eq!(Kept::decode(newer.as_bytes()), Err(Fault::Newer));
        // What can be read is used, and the rest is not passed over in silence.
        let strange = sound.replacen("/sub codex", "/sub yarın", 1);
        let (rest, whole) = Kept::decode(strange.as_bytes()).unwrap();
        assert_eq!((ids(&rest), whole), (vec!["b"], false));
    }
    #[test]
    fn odd_values_become_harmless() {
        let odd = r#"{"version":1,"window":{"width":1e99,"height":-4},"chats":[{"connection":"/sub codex","dir":"../x","model":"--yolo","effort":"a\nb","title":"a\u0007\nb","queue":["x",{"text":"","pictures":["/a.png"]},{"text":"x","pictures":["a.png","../b.png",3]}],"pictures":"/c.png","at":5}]}"#;
        let (kept, whole) = Kept::decode(odd.as_bytes()).unwrap();
        assert!(whole && kept.frame.is_none());
        let e = &kept.chats[0];
        assert_eq!((&e.id, &e.model, &e.effort), (&None, &None, &None));
        assert_eq!((e.dir.as_os_str().len(), e.title.as_str()), (0, "a b"));
        assert_eq!(e.words.queue, ["x".into()]);
        assert!(e.words.pictures.is_empty());
        assert!(!e.open && !e.active);
    }
    #[test]
    fn a_long_text_is_cut_between_two_letters() {
        let words = Words {
            text: format!("a{}", "ş".repeat(TEXT)),
            ..Words::default()
        }
        .bounded();
        assert!(words.cut && words.text.len() == TEXT - 1);
        assert!(words.text.ends_with('ş'));
        let whole = Words {
            text: "a".repeat(TEXT),
            pictures: vec![picture("a.png"); picture::MOST + 1],
            queue: vec!["b".repeat(TEXT + 1).as_str().into(), "c".into()],
            ..Words::default()
        }
        .bounded();
        assert!(!whole.cut && whole.text.len() == TEXT);
        assert_eq!(whole.pictures.len(), picture::MOST);
        assert_eq!(
            whole.queue,
            ["c".into()],
            "the queue would not take it either"
        );
    }
    #[test]
    fn the_oldest_go_when_there_are_too_many() {
        let many = (0..CHATS as i64 + 20).map(|i| Entry {
            open: i % 2 == 0,
            ..entry(&format!("c{i}"), "x", i)
        });
        let read = read(&kept(many.collect()));
        assert_eq!(read.chats.len(), CHATS);
        assert!(read.chats.iter().filter(|e| e.open).count() == CHATS / 2 + 10);
        // Closed chats 1 to 39 are the oldest that nobody has open.
        assert_eq!(ids(&read)[..21].last(), Some(&"c40"));
        assert!(!ids(&read).contains(&"c39") && ids(&read).contains(&"c41"));
    }
    #[test]
    fn the_file_never_grows_past_its_bound() {
        let big = |id: &str, at| entry(id, &"\n".repeat(TEXT - 1).replacen('\n', "x", 1), at);
        let chats = (0..30).map(|i| big(&format!("c{i}"), i)).collect();
        let all = kept(chats);
        let text = all.encode();
        assert!(text.len() <= BYTES, "{}", text.len());
        let read = read(&all);
        // Every chat is there, and the newest have all of their words.
        assert_eq!(read.chats.len(), 30);
        assert_eq!(read.chats.last(), all.chats.last());
        let whole = |e: &&Entry| !e.words.short;
        assert!((8..30).contains(&read.chats.iter().filter(whole).count()));
        let first = &read.chats[0].words;
        assert!(first.short && first.text.len() < TEXT);
    }
    #[test]
    fn a_chat_with_too_many_words_still_comes_back() {
        let long = |n: usize| format!("{n}{}", "\n".repeat(TEXT - 3));
        let huge = |id: &str| Entry {
            words: Words {
                text: "Taslak".into(),
                queue: (0..WAITING).map(|n| long(n).as_str().into()).collect(),
                ..Words::default()
            },
            ..entry(id, "", 99)
        };
        let read = self::read(&kept(vec![entry("a", "bir", 1), huge("dev")]));
        assert_eq!(ids(&read), ["a", "dev"]);
        assert_eq!(read.chats[0].words.text, "bir");
        let words = &read.chats[1].words;
        assert!(words.short && words.text == "Taslak");
        let waits = words.queue.len();
        assert!((8..WAITING).contains(&waits), "{waits}");
        // The newest of them, in their order.
        let newest: Vec<Waiting> = (WAITING - waits..WAITING)
            .map(|n| long(n).as_str().into())
            .collect();
        assert!(words.queue == newest);
        // One that got no answer goes before those.
        let mut asked = huge("dev");
        asked.words.sent = true;
        let read = self::read(&kept(vec![asked]));
        let words = &read.chats[0].words;
        assert!(words.sent && words.queue[0].text.starts_with("0\n"));
        assert!(words.queue.last() == newest.last());
        // A closed one takes no room from it, and gives back what there is room for.
        let closed = Entry {
            open: false,
            ..huge("kapalı")
        };
        let read = self::read(&kept(vec![closed, huge("dev")]));
        assert!(read.chats.last().unwrap().words.queue.len() == waits);
    }
    #[test]
    fn a_file_of_0_10_0_is_read() {
        let old = kept(vec![entry("a", "bir", 1)]).encode();
        let old = old.replacen("\"short\":false,", "", 1);
        assert!(!old.contains("short"));
        let (read, whole) = Kept::decode(old.as_bytes()).unwrap();
        assert!(whole && read == kept(vec![entry("a", "bir", 1)]));
    }
    #[test]
    fn two_windows_become_one() {
        let queue = |e: Entry, queue: &[&str]| Entry {
            words: Words {
                queue: queue.iter().map(|s| (*s).into()).collect(),
                ..e.words
            },
            ..e
        };
        let mut first = kept(vec![
            queue(entry("a", "Birinci ", 5), &["x", "y"]),
            entry("", "Yeni", 1),
            entry("same", "Aynı", 1),
        ]);
        first.chats[0].active = true;
        let mut second = kept(vec![
            queue(entry("a", "İkinci", 9), &["y", "z"]),
            entry("", "Yeni", 4),
            entry("", "Başka", 4),
            entry("same", "Aynı metnin uzunu", 1),
            Entry {
                space: Some("deniz@ofis:22#/x".into()),
                ..entry("a", "Ofiste", 1)
            },
        ]);
        second.chats[2].active = true;
        let both = first.join(second);
        assert_eq!(ids(&both), ["a", "-", "same", "-", "a"]);
        let e = &both.chats[0];
        assert_eq!(e.words.text, "Birinci\n\nİkinci");
        let waits: Vec<_> = e.words.queue.iter().map(|m| m.text.as_str()).collect();
        assert_eq!((waits, e.at), (vec!["x", "y", "z"], 9));
        assert_eq!(both.chats[2].words.text, "Aynı metnin uzunu");
        assert_eq!(both.chats.iter().filter(|e| e.active).count(), 1);
        assert!(both.chats[0].active);
    }
    #[test]
    fn what_no_queue_takes_goes_into_the_box() {
        let waits = |numbers: std::ops::Range<usize>| Words {
            queue: numbers
                .map(|n| Waiting {
                    text: format!("mesaj {n}"),
                    pictures: vec![picture(&format!("{n}.png"))],
                })
                .collect(),
            ..Words::default()
        };
        let both = waits(0..WAITING - 1).join(waits(WAITING - 2..WAITING + 2));
        assert_eq!(both.queue, waits(0..WAITING).queue);
        assert_eq!(both.text, "mesaj 16\n\nmesaj 17");
        assert_eq!(both.pictures, [picture("16.png"), picture("17.png")]);
        let written = Words {
            text: "Yarım mesaj\n".into(),
            pictures: vec![picture("16.png")],
            ..waits(0..WAITING)
        };
        let both = written.join(waits(WAITING..WAITING + 1));
        assert_eq!(both.text, "Yarım mesaj\n\nmesaj 16");
        assert_eq!(both.pictures, [picture("16.png")], "not twice");
        assert!(both.queue.len() == WAITING && !both.cut);
    }
}
