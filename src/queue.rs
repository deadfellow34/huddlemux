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
}
const REFUSED: &str =
    "Sıraya yalnızca 96 KiB’a kadar düz mesaj eklenebilir. / komutları çalıştırılmaz.";

pub fn validate(s: &str) -> Result<(), String> {
    if s.trim_start().starts_with('/') {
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
        });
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
        self.entries.insert(0, item);
        self.paused = true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(q.add("/tmp/a.txt oku".into(), 1).is_err());
        q.admit("/tmp/a.txt oku".into(), 1).unwrap();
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
