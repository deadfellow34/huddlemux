//! Rows of the sub-agents that Huddlemux itself runs with another assistant (`hands`). It
//! knows all of them for sure, so a look brings the whole row and nothing has to be guessed.
use super::{Agent, Assignment, Roster, Status, assignment_text, public};
use crate::model::{Provider, Tokens};

pub(crate) struct Hired<'a> {
    /// Its name in the roster, also before its thread has one.
    pub key: String,
    /// Its thread. Empty until that has begun.
    pub id: &'a str,
    pub by: Provider,
    /// The folder, if it is not that of the chat.
    pub place: Option<&'a std::path::Path>,
    pub title: &'a str,
    pub task: &'a str,
    pub model: &'a str,
    pub effort: &'a str,
    pub status: Status,
    pub asks: bool,
    pub phase: &'a str,
    pub tokens: Tokens,
    pub tools: u64,
}
impl Agent {
    fn hired(&mut self, now: &Hired<'_>) {
        self.by = Some(now.by);
        self.place = now.place.map(Into::into);
        self.role = now.by.to_string();
        self.title = public(now.title);
        self.background = true;
        for (name, told) in [(&mut self.model, now.model), (&mut self.effort, now.effort)] {
            let told = public(told);
            if !told.is_empty() {
                *name = told
            }
        }
        if self.assignment.is_none() {
            self.assignment = assignment_text(now.task).map(|text| Assignment(text.into()))
        }
        self.named(now.id);
        if now.tokens.total > 0 {
            self.tokens = Some(now.tokens.total);
            self.breakdown = Some(now.tokens)
        }
        self.tools = Some(now.tools);
        self.note(now.phase);
        if self.status != now.status {
            self.set(now.status, None)
        }
        self.permission_wait = now.asks;
        self.updated = std::time::Instant::now()
    }
}
impl Roster {
    pub(crate) fn hired(&mut self, now: &Hired<'_>) {
        if let Some(a) = self.get(&[&now.key], "", true, "") {
            a.hired(now)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(status: Status) -> Hired<'static> {
        Hired {
            key: "hands-1".into(),
            id: "",
            by: Provider::Codex,
            place: None,
            title: "Testleri yaz",
            task: "Bütün testleri yaz.",
            model: "",
            effort: "",
            status,
            asks: false,
            phase: "Komut çalışıyor",
            tokens: Tokens::default(),
            tools: 0,
        }
    }
    #[test]
    fn a_row_says_who_works_and_follows_what_becomes_of_it() {
        let mut crew = Roster::default();
        crew.hired(&now(Status::Waiting));
        assert!(crew.running() && crew.rows[0].id().is_empty());
        assert_eq!(crew.rows[0].tokens, None);
        let mut later = now(Status::Running);
        (later.id, later.model, later.tools) = ("0199-a", "gpt-6.3-astra", 3);
        later.tokens.total = 70;
        crew.hired(&later);
        assert_eq!(crew.rows.len(), 1);
        let row = crew.rows[0].clone();
        assert_eq!(row.by, Some(Provider::Codex));
        assert_eq!((row.id(), row.title.as_str()), ("0199-a", "Testleri yaz"));
        assert_eq!((row.tokens, row.tools), (Some(70), Some(3)));
        assert_eq!(row.assignment(), Some("Bütün testleri yaz."));
        assert!(crew.works("0199-a"));
        // The window over SSH reads who it was, and not its task.
        let sent = row.encode();
        let v = crate::json::parse(sent.as_bytes()).unwrap();
        let read = Agent::decode(&v).unwrap();
        assert_eq!((read.by, read.assignment()), (row.by, None));
        later.status = Status::Complete;
        crew.hired(&later);
        assert!(!crew.running());
        // It has ended, so a new message takes the row away.
        crew.move_on();
        assert!(crew.rows.is_empty());
    }
}
