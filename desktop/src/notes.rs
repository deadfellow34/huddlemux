//! What the user decided about a chat: a name of its own, and whether it is
//! put away. The chat logs belong to the assistants, so this stands in a file
//! of Ortak's own.
use crate::{
    data::Library,
    platform::keeps,
    shared::{self, Changes},
};
use huddlemux_core::{
    archive::fold,
    chat::Chat,
    connection::Connection,
    json::{self, quote},
    model::clean,
    system,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

/// Longest name in characters. A longer one is cut, not refused.
const NAME: usize = 120;
/// Colours that a label can have.
pub const TINTS: u8 = 6;
const FILE: &str = "desktop-chats.json";
/// What is noted about some chats now. None: nothing any more.
type Changed = Vec<(String, Option<Note>)>;
static CHANGED: Changes<Changed> = Changes::new();

#[derive(Clone, Debug, Default, PartialEq)]
struct Note {
    name: String,
    /// A key on this computer, never a copy of the source messages.
    previous: String,
    /// When the chat was put away, 0 for never. A message after that brings
    /// it back, also one written in a terminal.
    away: i64,
    /// The user wants to come back to it. Opening the chat takes the mark away.
    later: bool,
    /// The folder of the list that it lies in, empty for none.
    folder: String,
    /// The colour of its label, 0 for none.
    tint: u8,
}
#[derive(Clone, Debug, Default)]
pub struct Notes {
    chats: BTreeMap<String, Note>,
    /// Chats whose note was changed here since the last time it was handed over.
    changed: BTreeSet<String>,
    /// Revision of this window's notes, including updates from other windows.
    turn: u64,
}
impl PartialEq for Notes {
    fn eq(&self, other: &Self) -> bool {
        self.chats == other.chats
    }
}

impl Notes {
    /// Monotonic revision counter for derived views.
    pub(crate) fn revision(&self) -> u64 {
        self.turn
    }
}

/// The name of a chat in the notes; None before its first answer.
pub fn key(chat: &Chat) -> Option<String> {
    Some(key_of(chat.connection, chat.id.as_ref()?))
}
pub(crate) fn key_of(connection: Connection, id: &str) -> String {
    format!("{connection}:{id}")
}

/// Puts the notes that were changed into what the file says.
fn store(home: &Path, all: &[Changed]) -> Result<(), String> {
    system::private(home).map_err(|e| e.to_string())?;
    let _lock = shared::hold(home, "desktop-chats")?;
    let file = home.join(FILE);
    if let Ok(old) = std::fs::read(&file) {
        system::keep_damaged(&file, &old)?;
    }
    let mut notes = Notes::read_in(home)?;
    for (key, note) in all.iter().flatten().cloned() {
        match note {
            Some(note) => notes.chats.insert(key, note),
            None => notes.chats.remove(&key),
        };
    }
    system::atomic(&file, notes.encode().as_bytes()).map_err(|e| e.to_string())
}
/// What two computers of the user say about a chat of a third one (alike.rs).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Mark {
    name: String,
    folder: String,
    tint: u8,
    pub pin: bool,
}
impl Mark {
    fn of(note: &Note) -> Self {
        Self {
            name: note.name.clone(),
            folder: note.folder.clone(),
            tint: note.tint,
            pin: false,
        }
    }
    pub fn encode(&self) -> serde_json::Value {
        let Self {
            name,
            folder,
            tint,
            pin,
        } = self;
        serde_json::json!({"name":name,"folder":folder,"tint":tint,"pin":pin})
    }
    pub fn read(v: &serde_json::Value) -> Option<Self> {
        Some(Self {
            name: tidy(v["name"].as_str()?),
            folder: folder_name(v["folder"].as_str()?),
            tint: u8::try_from(v["tint"].as_u64()?)
                .ok()
                .filter(|n| *n <= TINTS)?,
            pin: v["pin"].as_bool()?,
        })
    }
}
/// Those of the chats whose key begins so, in the text of the file. The pins stand elsewhere.
pub(crate) fn marks_in(text: &[u8], front: &str) -> BTreeMap<String, Mark> {
    let all = Notes::parse(text).chats.into_iter();
    let one = |(key, note): (String, Note)| {
        let key = key.strip_prefix(front)?.to_owned();
        let mark = Mark::of(&note);
        (mark != Mark::default()).then_some((key, mark))
    };
    all.filter_map(one).collect()
}
/// Puts the new marks in place of the old ones, where those still stand. Tells which.
pub(crate) fn take_marks(
    home: &Path,
    front: &str,
    marks: BTreeMap<String, (Mark, Mark)>,
) -> Result<BTreeSet<String>, String> {
    system::private(home).map_err(|e| e.to_string())?;
    let _lock = shared::hold(home, "desktop-chats")?;
    let mut notes = Notes::read_in(home)?;
    let mut done = BTreeSet::new();
    for (id, (old, new)) in marks {
        let note = notes.chats.entry(format!("{front}{id}")).or_default();
        let old = Mark { pin: false, ..old };
        if Mark::of(note) == old {
            (note.name, note.folder, note.tint) = (new.name, new.folder, new.tint);
            done.insert(id);
        }
    }
    notes.chats.retain(|_, note| *note != Note::default());
    let text = notes.encode();
    // Nobody could read a file that is too large.
    if json::parse(text.as_bytes()).is_none() {
        return Err("Sohbet adları için yer kalmadı.".into());
    }
    let file = home.join(FILE);
    system::atomic(&file, text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(done)
}
/// Writes what was handed over.
pub(crate) fn save() -> Result<(), String> {
    CHANGED.write(|all| store(&system::own()?, all)).map(|_| ())
}

impl Notes {
    pub fn read() -> Self {
        let read = system::own().and_then(|home| Self::read_in(&home));
        read.unwrap_or_default()
    }
    pub(crate) fn read_in(home: &Path) -> Result<Self, String> {
        let text = shared::text(&home.join(FILE));
        let text = text.map_err(|e| format!("Sohbet notları okunamadı. {e}"))?;
        Ok(text.map_or_else(Self::default, |data| Self::parse(&data)))
    }
    /// Reads the file again, after everything that was changed here is in it.
    pub(crate) fn again() -> Result<Self, String> {
        save()?;
        Self::read_in(&system::own()?)
    }
    fn parse(data: &[u8]) -> Self {
        let Some(v) = json::parse(data) else {
            return Self::default();
        };
        let notes = v["chats"].items().iter().filter_map(|v| {
            let key = v["key"].text();
            let note = Note {
                name: tidy(v["name"].text()),
                previous: v["previous"].text().to_owned(),
                away: v["away"].number().unwrap_or(0),
                later: v["later"].yes(),
                folder: folder_name(v["folder"].text()),
                tint: v["tint"].number().filter(|n| *n <= TINTS).unwrap_or(0),
            };
            (!key.is_empty() && note != Note::default()).then(|| (key.to_owned(), note))
        });
        Self {
            chats: notes.collect(),
            ..Self::default()
        }
    }
    fn encode(&self) -> String {
        let chats = self.chats.iter().map(|(key, note)| {
            format!(
                r#"{{"key":{},"name":{},"previous":{},"away":{},"later":{},"folder":{},"tint":{}}}"#,
                quote(key),
                quote(&note.name),
                quote(&note.previous),
                note.away,
                note.later,
                quote(&note.folder),
                note.tint
            )
        });
        format!(r#"{{"chats":[{}]}}"#, chats.collect::<Vec<_>>().join(","))
    }
    fn said(&mut self) -> Changed {
        let changed = std::mem::take(&mut self.changed).into_iter();
        let note = |key: String| (self.chats.get(&key).cloned(), key);
        changed.map(note).map(|(note, key)| (key, note)).collect()
    }
    /// Hands over what was changed here since the last time. `save` writes it.
    pub(crate) fn hand_over(&mut self) {
        if keeps() && !self.changed.is_empty() {
            CHANGED.add(self.said())
        }
    }
    /// How far this window has come. Notes that were read before that are old.
    pub(crate) fn turn(&self) -> u64 {
        self.turn
    }
    /// Takes over what another window has noted. The file was read at this turn.
    pub(crate) fn follow(&mut self, file: Self, turn: u64) -> bool {
        let new = self.turn == turn && self.changed.is_empty() && *self != file;
        if new {
            self.chats = file.chats;
            self.turn += 1;
        }
        new
    }
    fn edit(&mut self, key: &str, change: impl FnOnce(&mut Note)) {
        let mut note = self.chats.get(key).cloned().unwrap_or_default();
        change(&mut note);
        if self.chats.get(key).cloned().unwrap_or_default() == note {
            return;
        }
        self.turn += 1;
        self.changed.insert(key.to_owned());
        if note == Note::default() {
            self.chats.remove(key);
        } else {
            self.chats.insert(key.to_owned(), note);
        }
    }
    /// A computer has another address now. What is noted there about its chats stays with them.
    pub(crate) fn relocate(&mut self, from: &str, to: &str) {
        let moved = |key: &str| {
            let rest = key.strip_prefix(from)?.strip_prefix('/')?;
            Some(format!("{to}/{rest}"))
        };
        let all: Vec<_> = self
            .chats
            .iter()
            .map(|(k, n)| (k.clone(), n.clone()))
            .collect();
        for (key, mut old) in all {
            if let Some(previous) = moved(&old.previous) {
                old.previous.clone_from(&previous);
                self.edit(&key, |note| note.previous = previous)
            }
            let Some(new) = moved(&key) else { continue };
            // What was noted at the new address already is younger.
            self.edit(&new, |note| {
                let fill = |to: &mut String, from: String| {
                    if to.is_empty() {
                        *to = from
                    }
                };
                fill(&mut note.name, old.name);
                fill(&mut note.previous, old.previous);
                fill(&mut note.folder, old.folder);
                note.away = note.away.max(old.away);
                note.later |= old.later;
                if note.tint == 0 {
                    note.tint = old.tint
                }
            });
            self.edit(&key, |note| *note = Note::default())
        }
    }
    pub(crate) fn link(&mut self, key: &str, previous: &str) {
        if key == previous || self.previous(key) == Some(previous) {
            return;
        }
        // Returning to an earlier assistant moves that session to the front.
        // Splice out its old position so "previous" cannot loop back to it.
        let mut cursor = previous;
        for _ in 0..self.chats.len() {
            let Some(parent) = self.previous(cursor) else {
                break;
            };
            if parent == key {
                let before = self.previous(key).unwrap_or_default().to_owned();
                let child = cursor.to_owned();
                self.edit(&child, |note| note.previous = before);
                break;
            }
            cursor = parent;
        }
        self.edit(key, |note| previous.clone_into(&mut note.previous));
    }
    pub(crate) fn previous(&self, key: &str) -> Option<&str> {
        let prior = &self.chats.get(key)?.previous;
        (!prior.is_empty() && prior != key).then_some(prior)
    }
    pub fn name(&self, key: &str) -> Option<&str> {
        let name = &self.chats.get(key)?.name;
        (!name.is_empty()).then_some(name.as_str())
    }
    /// An empty name gives the chat its own title back.
    pub fn rename(&mut self, key: &str, name: &str) {
        self.edit(key, |note| note.name = tidy(name))
    }
    pub fn away(&self, key: &str, last: i64) -> bool {
        self.chats
            .get(key)
            .is_some_and(|n| n.away != 0 && n.away >= last)
    }
    pub(crate) fn archived_at(&self, key: &str) -> Option<i64> {
        self.chats.get(key).map(|n| n.away).filter(|at| *at != 0)
    }
    pub fn put_away(&mut self, key: &str, at: Option<i64>) {
        self.edit(key, |note| note.away = at.unwrap_or(0))
    }
    pub fn later(&self, key: &str) -> bool {
        self.chats.get(key).is_some_and(|n| n.later)
    }
    pub fn mark(&mut self, key: &str, later: bool) {
        self.edit(key, |note| note.later = later)
    }
    pub fn folder(&self, key: &str) -> Option<&str> {
        let folder = &self.chats.get(key)?.folder;
        (!folder.is_empty()).then_some(folder.as_str())
    }
    pub fn tint(&self, key: &str) -> u8 {
        self.chats.get(key).map_or(0, |n| n.tint)
    }
    pub fn file(&mut self, key: &str, folder: &str, tint: u8) {
        self.edit(key, |note| {
            note.folder = folder_name(folder);
            note.tint = tint.min(TINTS)
        })
    }
    /// Every folder that has a chat, by name.
    pub fn folders(&self) -> BTreeSet<&str> {
        let folders = self.chats.values().map(|n| n.folder.as_str());
        folders.filter(|name| !name.is_empty()).collect()
    }
    /// Gives the chats their names, and makes them searchable by it.
    pub fn apply(&self, library: Arc<Library>) -> Arc<Library> {
        if !library.rows.iter().any(|r| self.chats.contains_key(&r.key)) {
            return library;
        }
        let mut library = Arc::unwrap_or_clone(library);
        for row in &mut library.rows {
            let folder = self.folder(&row.key).unwrap_or("");
            let tint = crate::labels::name(self.tint(&row.key));
            if !folder.is_empty() || !tint.is_empty() {
                row.query = format!("{} {} {}", row.query, fold(folder), fold(tint))
            }
            if let Some(name) = self.name(&row.key) {
                row.title = name.to_owned();
                row.query = format!("{} {}", fold(name), row.query)
            }
        }
        Arc::new(library)
    }
}
/// Like a name, but it has to fit into a heading.
fn folder_name(name: &str) -> String {
    tidy(name)
        .chars()
        .take(40)
        .collect::<String>()
        .trim()
        .into()
}
/// One line without control characters, at most `NAME` long.
pub fn tidy(name: &str) -> String {
    let line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    clean(&line).chars().take(NAME).collect::<String>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_of_a_computer_go_along_to_its_new_address() {
        let mut notes = Notes::default();
        notes.rename("ali@10.0.0.1:22/Claude:a", "Kargo");
        notes.file("ali@10.0.0.1:22/Claude:a", "İş", 3);
        notes.rename("ali@10.0.0.1:22/Codex:b", "Rapor");
        notes.link("ali@10.0.0.1:22/Codex:b", "ali@10.0.0.1:22/Claude:a");
        notes.rename("ali@10.0.0.10:22/Claude:a", "Başka");
        notes.rename("ali@ofis:22/Codex:b", "Yeni ad");
        notes.relocate("ali@10.0.0.1:22", "ali@ofis:22");
        assert_eq!(notes.name("ali@ofis:22/Claude:a"), Some("Kargo"));
        assert_eq!(notes.folder("ali@ofis:22/Claude:a"), Some("İş"));
        assert_eq!(notes.name("ali@ofis:22/Codex:b"), Some("Yeni ad"));
        assert_eq!(
            notes.previous("ali@ofis:22/Codex:b"),
            Some("ali@ofis:22/Claude:a")
        );
        assert_eq!(notes.name("ali@10.0.0.10:22/Claude:a"), Some("Başka"));
        assert_eq!(notes.chats.len(), 3);
        // Another window reads the same list of computers and does it again.
        let before = notes.clone();
        notes.relocate("ali@10.0.0.1:22", "ali@ofis:22");
        assert!(notes == before);
    }

    #[test]
    fn two_windows_keep_the_notes_of_each_other() {
        let home = crate::shared::tests::Home::new("notes");
        let read = || Notes::read_in(&home.0).unwrap();
        let mut one = Notes::default();
        for (key, name) in [("Codex:a", "Kargo"), ("Codex:b", "Rapor")] {
            one.rename(key, name)
        }
        store(&home.0, &[one.said()]).unwrap();
        let (mut one, mut two) = (read(), read());
        one.rename("Codex:a", "Kargo takibi");
        one.rename("Codex:c", "Yeni");
        store(&home.0, &[one.said()]).unwrap();
        two.rename("Codex:b", "");
        two.mark("Codex:d", true);
        store(&home.0, &[two.said()]).unwrap();
        let both = read();
        assert_eq!(both.name("Codex:a"), Some("Kargo takibi"));
        assert_eq!(
            (both.name("Codex:b"), both.name("Codex:c")),
            (None, Some("Yeni"))
        );
        assert!(both.later("Codex:d"));
        // The first window sees it, unless something was changed there meanwhile.
        let turn = one.turn();
        let mut busy = one.clone();
        assert!(one.follow(read(), turn) && one == both);
        assert!(!one.follow(read(), turn), "nothing new");
        busy.rename("Codex:e", "Şimdi");
        assert!(!busy.follow(both, turn));
        // What stays as it was is no change.
        one.rename("Codex:c", "Yeni");
        assert!(one.said().is_empty());
    }
    #[test]
    fn names_and_put_away_chats_survive_a_restart() {
        let mut notes = Notes::default();
        notes.rename("Codex:a", "  Kargo \"takip\"\n düzeltmesi ");
        notes.put_away("Claude Code:b", Some(500));
        notes.mark("Codex:d", true);
        notes.rename("Codex:c", "Geçici");
        notes.rename("Codex:c", "   ");
        let read = Notes::parse(notes.encode().as_bytes());
        assert_eq!(read, notes);
        assert_eq!(read.name("Codex:a"), Some("Kargo \"takip\" düzeltmesi"));
        assert_eq!(read.name("Codex:c"), None);
        assert!(read.later("Codex:d") && !read.later("Codex:a"));
        assert_eq!(read.chats.len(), 3, "an empty note is not kept");
        // A file of an earlier version does not know the mark.
        let old = Notes::parse(br#"{"chats":[{"key":"a","name":"x","away":0}]}"#);
        assert!(old.name("a") == Some("x") && !old.later("a"));
        // A folder and a label are kept in the same place.
        notes.file("Codex:a", " Müşteri  işleri ", 3);
        notes.link("Codex:a", "Claude:previous");
        notes.file("Codex:z", "", 99);
        let read = Notes::parse(notes.encode().as_bytes());
        assert_eq!(read.previous("Codex:a"), Some("Claude:previous"));
        assert_eq!(
            (read.folder("Codex:a"), read.tint("Codex:a")),
            (Some("Müşteri işleri"), 3)
        );
        assert_eq!(
            (read.folder("Codex:z"), read.tint("Codex:z")),
            (None, TINTS)
        );
        assert!(read.folders().into_iter().eq(["Müşteri işleri"]));
        assert_eq!(Notes::parse(b"bozuk"), Notes::default());
        assert_eq!(
            Notes::parse(br#"{"chats":[{"name":"x"}]}"#),
            Notes::default()
        );
    }

    #[test]
    fn a_later_message_brings_a_chat_back() {
        let mut notes = Notes::default();
        notes.put_away("a", Some(500));
        assert!(notes.away("a", 400));
        assert!(notes.away("a", 500));
        assert!(!notes.away("a", 501));
        assert!(!notes.away("b", 0));
        notes.put_away("a", None);
        assert!(!notes.away("a", 400));
    }

    #[test]
    fn a_name_is_one_line_of_bounded_length() {
        assert_eq!(tidy("a\u{1b}[31m\tb"), tidy("a\u{1b}[31m b"));
        assert!(!tidy("a\u{1b}[31mb").contains('\u{1b}'));
        assert_eq!(tidy(&"ş".repeat(500)).chars().count(), NAME);
    }
}
