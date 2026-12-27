//! Follow-ups for a single conversation. Only the SSH host persists them.
#[derive(Default)]
pub struct Queue {
    pub(crate) serial: u64,
    pub paused: bool,
    entries: Vec<Entry>,
}
#[derive(Clone)]
pub struct Entry {
    pub id: u64,
    pub text: String,
    pub turn: u64,
    /// No path or file name crosses SSH until the user sends the message.
    /// None denotes a local row or a host predating attachment counts.
    pub expected_files: Option<usize>,
    /// An opaque edit ID distinguishes replacements with the same file
    /// count and unchanged text. Zero is the original selection.
    pub file_revision: u64,
}
pub(crate) fn expected_files(row: &crate::json::Value<'_>) -> Result<Option<usize>, String> {
    let count = &row["expected_files"];
    count
        .exists()
        .then(|| {
            count
                .number()
                .filter(|n| *n <= crate::picture::MOST)
                .ok_or_else(|| "Uzak sıradaki ek sayısı geçersiz.".to_owned())
        })
        .transpose()
}
const REFUSED: &str =
    "Sıraya yalnızca 96 KiB’a kadar düz mesaj eklenebilir. / komutları çalıştırılmaz.";

/// A slash in an argument (e.g. /run /tmp/x) must not turn a command
/// into a message. Double slash escapes are reserved for provider commands.
pub fn path_message(s: &str) -> bool {
    s.split_whitespace()
        .next()
        .and_then(|word| word.strip_prefix('/'))
        .is_some_and(|name| {
            !name.starts_with('/') && (name.is_empty() || name.contains(['/', '\\', '.']))
        })
}

pub fn validate(s: &str) -> Result<(), String> {
    if s.trim_start().starts_with('/') && !path_message(s) {
        return Err(REFUSED.into());
    }
    sound(s)
}
/// What every message has to be, whatever it begins with.
fn sound(s: &str) -> Result<(), String> {
    if s.contains('\0') || s.trim().is_empty() || s.len() > 96 * 1024 {
        return Err(REFUSED.into());
    }
    Ok(())
}
impl Queue {
    pub fn decode(data: &crate::json::Value<'_>) -> Result<Self, String> {
        let err = "Uzak mesaj sırası geçersiz.";
        let mut q = Self {
            serial: data["serial"].number().ok_or(err)?,
            paused: data["paused"].yes(),
            entries: vec![],
        };
        let crate::json::Value::Array(rows) = &data["rows"] else {
            return Err(err.into());
        };
        if rows.len() > 16 {
            return Err(err.into());
        }
        for row in rows {
            let id = row["id"].number().ok_or(err)?;
            let text = row["text"].text();
            validate(text)?;
            if id == 0 || id > q.serial || q.entries.iter().any(|e| e.id == id) {
                return Err(err.into());
            }
            q.entries.push(Entry {
                id,
                turn: row["turn"].number().ok_or(err)?,
                text: text.to_string(),
                expected_files: expected_files(row)?,
                file_revision: if row["file_revision"].exists() {
                    row["file_revision"].number().ok_or(err)?
                } else {
                    0
                },
            });
        }
        Ok(q)
    }
    pub fn rows(&self) -> &[Entry] {
        &self.entries
    }
    pub fn add(&mut self, text: String, turn: u64) -> Result<(), String> {
        validate(&text)?;
        self.admit(text, turn)
    }
    /// Takes a message that may begin with "/", such as a path or a command
    /// of the assistant. The caller has made sure that it is none of ours.
    pub fn admit(&mut self, text: String, turn: u64) -> Result<(), String> {
        sound(&text)?;
        if self.entries.len() >= 16 {
            return Err("Sıra dolu (16 mesaj).".into());
        }
        self.serial = self.serial.checked_add(1).ok_or("Sıra kimliği tükendi.")?;
        self.entries.push(Entry {
            id: self.serial,
            text,
            turn,
            expected_files: None,
            file_revision: 0,
        });
        Ok(())
    }
    pub(crate) fn set_expected(
        &mut self,
        id: u64,
        files: Option<usize>,
        revision: u64,
    ) -> Result<(), String> {
        let item = self
            .entries
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or("Mesaj artık sırada değil.")?;
        if item.expected_files.unwrap_or(0) > 0 && files.is_none() {
            return Err("Ekli mesajı düzenlemek için Huddlemux’u güncelle.".into());
        }
        item.expected_files = files;
        item.file_revision = revision;
        Ok(())
    }
    pub fn edit(&mut self, id: u64, text: String) -> Result<(), String> {
        validate(&text)?;
        self.rewrite(id, text)
    }
    /// Like `admit`, for a message that waits already.
    pub fn rewrite(&mut self, id: u64, text: String) -> Result<(), String> {
        sound(&text)?;
        let item = self
            .entries
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or("Mesaj artık sırada değil.")?;
        item.text = text;
        Ok(())
    }
    pub fn remove(&mut self, id: u64) {
        self.entries.retain(|x| x.id != id)
    }
    pub fn earlier(&mut self, id: u64) {
        if let Some(i) = self.entries.iter().position(|x| x.id == id)
            && i > 0
        {
            self.entries.swap(i - 1, i)
        }
    }
    pub fn later(&mut self, id: u64) {
        if let Some(i) = self.entries.iter().position(|x| x.id == id)
            && i + 1 < self.entries.len()
        {
            self.entries.swap(i, i + 1)
        }
    }
    pub fn to_end(&mut self, id: u64) {
        if let Some(i) = self.entries.iter().position(|e| e.id == id) {
            self.entries[i..].rotate_left(1);
        }
    }
    pub fn pause(&mut self) {
        if !self.entries.is_empty() {
            self.paused = true
        }
    }
    pub fn next_after(&mut self, success: bool) -> Option<Entry> {
        if !success {
            self.pause()
        }
        if self.paused || self.entries.is_empty() {
            return None;
        }
        Some(self.entries.remove(0))
    }
    pub fn restore(&mut self, item: Entry) {
        // A recovered draft can restore an entry before the first local add.
        self.serial = self.serial.max(item.id);
        self.entries.insert(0, item);
        self.paused = true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn later_and_end_are_distinct_moves() {
        let mut q = Queue::default();
        for i in 1..=4 {
            q.add(i.to_string(), 1).unwrap();
        }
        q.later(1);
        assert_eq!(q.rows()[1].id, 1);
        q.to_end(1);
        assert_eq!(
            q.rows().iter().map(|e| e.id).collect::<Vec<_>>(),
            [2, 3, 4, 1]
        );
    }
    #[test]
    fn only_explicit_follow_ups() {
        let mut q = Queue::default();
        assert!(q.add("  /run ls".into(), 10).is_err());
        for s in ["bir", "iki", "üç"] {
            q.add(s.into(), 10).unwrap()
        }
        q.edit(2, "Türkçe\n```\nx\n```".into()).unwrap();
        q.remove(1);
        q.earlier(3);
        assert!(q.next_after(false).is_none());
        assert!(q.next_after(true).is_none());
        q.paused = false;
        assert_eq!(q.next_after(true).unwrap().id, 3);
        assert_eq!(q.next_after(true).unwrap().id, 2);
        assert!(q.next_after(true).is_none())
    }
    #[test]
    fn a_message_may_begin_with_a_slash_when_the_caller_knows_it() {
        let mut q = Queue::default();
        q.add("/tmp/a.txt oku".into(), 1).unwrap();
        q.edit(1, " /Users/ali/not.md oku".into()).unwrap();
        assert!(validate("/run /tmp/a.txt").is_err());
        assert!(validate("//compact").is_err());
        assert!(validate("/compact").is_err());
        let data =
            crate::json::parse(br#"{"serial":1,"rows":[{"id":1,"turn":1,"text":"/tmp/a.txt"}]}"#)
                .unwrap();
        assert_eq!(Queue::decode(&data).unwrap().rows()[0].text, "/tmp/a.txt");
        assert!(q.edit(1, "/compact".into()).is_err());
        q.rewrite(1, "/compact".into()).unwrap();
        assert_eq!(q.next_after(true).unwrap().text, "/compact");
        for bad in ["", " \n", "a\0b"] {
            assert!(q.admit(bad.into(), 1).is_err())
        }
        assert!(q.admit("a".repeat(96 * 1024 + 1), 1).is_err());
        assert!(q.rows().is_empty())
    }
}
