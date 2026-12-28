//! The messages that a chat of another computer had with the assistant before (earlier.rs),
//! and the first one of a long chat there (goal.rs).
use super::*;
use crate::{earlier::Part, story::past};
use huddlemux_core::{archive::goal, chat::Message};

impl App {
    /// Reads a page of the chat that the notes keep under this key. None when the list of
    /// the project does not have it.
    pub(crate) fn earlier_there(
        &self,
        space: &str,
        key: &str,
        at: Option<&str>,
    ) -> Option<impl FnOnce() -> Result<Part, String> + Send + 'static> {
        let link = self.ssh.links.get(space).filter(|l| !l.pipe.closed())?;
        let row = link.rows.iter().find(|r| {
            let conn = provider(&get(r, "provider"));
            conn.and_then(|conn| list::note_key(space, conn, &get(r, "session")))
                .is_some_and(|own| own == key)
        })?;
        let pipe = link.pipe.clone();
        // Without `steps` the host tells only what was said, and it does not begin to
        // follow this chat instead of the open one.
        let ask = json!({
            "op":"read", "project":link.root, "key":number(row, "key"),
            "revision":number(row, "revision"), "before":at.unwrap_or_default(), "follow":false
        });
        Some(move || {
            let (said, at) = page(pipe.exchange(ask)?.1)?;
            Ok(Part::new(past::messages(said), at))
        })
    }
    /// Looks for what the open chat began with. A place in a log is a number of bytes there,
    /// so older hosts can tell it too.
    pub(crate) fn goal_there(
        &self,
    ) -> Option<impl FnOnce() -> Result<Option<String>, String> + Send + 'static> {
        let s = self.current().ssh.as_ref().filter(|s| s.key != 0)?;
        let link = self.ssh.links.get(&s.space);
        let link = link.filter(|l| !l.pipe.closed())?;
        let (pipe, root) = (link.pipe.clone(), link.root.clone());
        let (key, revision) = (s.key, s.revision);
        Some(move || {
            goal::find(
                |bytes| format!("{bytes}.0"),
                |at| {
                    let ask = json!({
                        "op":"read", "project":root, "key":key, "revision":revision,
                        "before":at, "follow":false
                    });
                    page(pipe.exchange(ask)?.1)
                },
            )
        })
    }
}
/// The messages of a page, and where those before them end.
fn page(v: Value) -> Result<(Vec<Message>, Option<String>), String> {
    let mut reply = events::history_reply(&v)?;
    events::join_handoff(&mut reply.messages);
    let at = Some(reply.older).filter(|at| !at.is_empty());
    Ok((reply.messages, at))
}
