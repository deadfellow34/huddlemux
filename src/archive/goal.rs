//! What a chat is about: the first thing that the user wrote in it. Only the end of a long
//! log is open, and whoever goes on with the chat would not hear of it.
use super::Archive;
use crate::{
    chat::{Chat, Message, recap},
    handoff,
};
use std::{io, path::Path};

/// So much of the beginning of a log is looked at, more each time nothing was found. A
/// message can have a picture of some MiB in it.
pub const ROOMS: [u64; 4] = [64 * 1024, 256 * 1024, 1024 * 1024, 4 * 1024 * 1024];
/// Pages of one such part.
const PAGES: usize = 16;
/// Nobody passes on more of one message, see `Transfer`.
const LONGEST: usize = 16 * 1024;

/// Looks for it with `read`, which gives the messages before a place and the place where the
/// ones before them end. `at` names the place behind so many bytes.
pub fn find<P, E>(
    at: impl Fn(u64) -> P,
    read: impl FnMut(P) -> Result<(Vec<Message>, Option<P>), E>,
) -> Result<Option<String>, E> {
    Ok(message(at, read)?.as_deref().and_then(request))
}
/// The whole message that tells it.
fn message<P, E>(
    at: impl Fn(u64) -> P,
    mut read: impl FnMut(P) -> Result<(Vec<Message>, Option<P>), E>,
) -> Result<Option<String>, E> {
    for room in ROOMS {
        let (mut next, mut first) = (Some(at(room)), None);
        for _ in 0..PAGES {
            let Some(place) = next.take() else { break };
            let (said, older) = read(place)?;
            let tells = |m: &Message| m.user && request(&m.text).is_some();
            first = said.into_iter().find(tells).map(|m| m.text).or(first);
            next = older
        }
        // Something from the middle would pass for the beginning.
        if first.is_some() && next.is_none() {
            return Ok(first);
        }
    }
    Ok(None)
}
/// The same for a log on this computer.
pub fn of(path: &Path, chat: &Chat) -> io::Result<Option<String>> {
    find(|at| at, |at| Archive::page(path, chat, "", Some(at)))
}
/// The message itself, with the quotes that went along with it.
pub fn opening(path: &Path, chat: &Chat) -> io::Result<Option<String>> {
    message(|at| at, |at| Archive::page(path, chat, "", Some(at)))
}
/// What the user asked for with this message. A chat that went on from another assistant
/// begins with quotes of what was said there, and the goal is the first one of the user.
pub fn request(text: &str) -> Option<String> {
    if recap(text) {
        return None;
    }
    let words = match handoff::unpack(text) {
        Some((quotes, words)) => {
            let asked = quotes.into_iter().find(|(user, _)| *user);
            asked.map_or_else(|| words.to_owned(), |(_, text)| text)
        }
        None => text.to_owned(),
    };
    let own = handoff::own(&words).trim();
    (!own.is_empty()).then(|| handoff::head(own, LONGEST).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{connection::Connection, handoff::Transfer, json::quote};
    use std::{cell::RefCell, path::PathBuf};

    struct Log(PathBuf);
    impl Log {
        fn new(name: &str, lines: &[String]) -> Self {
            let name = format!("hmux-goal-{name}-{}.jsonl", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::write(&path, lines.join("\n") + "\n").unwrap();
            Self(path)
        }
        fn goal(&self) -> Option<String> {
            let chat = Chat::at(Connection::Claude, std::env::temp_dir(), None).unwrap();
            of(&self.0, &chat).unwrap()
        }
    }
    impl Drop for Log {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    fn line(user: bool, text: &str) -> String {
        let kind = if user { "user" } else { "assistant" };
        let text = quote(text);
        format!(
            r#"{{"type":"{kind}","message":{{"role":"{kind}","content":[{{"type":"text","text":{text}}}]}}}}"#
        )
    }
    fn work(n: usize) -> Vec<String> {
        let each = |i| line(i % 2 == 0, &format!("Adım {i}: {}", "iş ".repeat(400)));
        (0..n).map(each).collect()
    }

    #[test]
    fn a_long_log_tells_what_it_began_with() {
        let mut lines = vec![line(true, "Kargo paneli yap"), line(false, "Başladım")];
        lines.extend(work(3000));
        let log = Log::new("long", &lines);
        assert!(log.0.metadata().unwrap().len() > 3 * 1024 * 1024);
        assert_eq!(log.goal().as_deref(), Some("Kargo paneli yap"));
        assert_eq!(Log::new("none", &[]).goal(), None);
        assert_eq!(Log::new("mute", &[line(false, "Merhaba")]).goal(), None);
    }
    #[test]
    fn a_big_picture_or_many_notes_before_it_do_not_hide_it() {
        let image = format!(
            r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{}"}}}},{{"type":"text","text":"Bu ekranı düzelt"}}]}}}}"#,
            "A".repeat(1500 * 1024)
        );
        let mut lines = vec![image];
        lines.extend(work(40));
        assert_eq!(
            Log::new("picture", &lines).goal().as_deref(),
            Some("Bu ekranı düzelt")
        );
        let note = format!(r#"{{"type":"system","text":"{}"}}"#, "x".repeat(1000));
        let mut lines = vec![note; 300];
        lines.push(line(true, "Notlardan sonra"));
        assert_eq!(
            Log::new("notes", &lines).goal().as_deref(),
            Some("Notlardan sonra")
        );
    }
    #[test]
    fn a_chat_that_changed_hands_tells_the_goal_of_the_first_one() {
        let rows = [(true, "Kargo paneli yap"), (false, "Yaptım.")];
        let to = Connection::Claude;
        let sent = Transfer::preview(to, String::new(), None, 0, 2, |i| rows[i]);
        let first = format!("{}Rengi değiştir", sent.prefix);
        let log = Log::new("hands", &[line(true, &first), line(true, "Sonraki")]);
        assert_eq!(log.goal().as_deref(), Some("Kargo paneli yap"));
        // A summary that the assistant wrote for itself is nobody's request.
        let recap =
            "This session is being continued from a previous conversation that ran out of context.";
        let log = Log::new("recap", &[line(true, recap), line(true, "Devam et")]);
        assert_eq!(log.goal().as_deref(), Some("Devam et"));
        // A chat that went along with the message is not what the user wrote.
        let head = handoff::headed("Eski", "Codex");
        let log = Log::new("along", &[line(true, &format!("Şuna bak\n\n{head}"))]);
        assert_eq!(log.goal().as_deref(), Some("Şuna bak"));
    }
    #[test]
    fn pages_are_followed_to_the_beginning_or_nothing_is_told() {
        let said = |text: &str| Message {
            user: true,
            text: text.into(),
            ..Default::default()
        };
        let asked = RefCell::new(Vec::new());
        let read = |at: String| {
            asked.borrow_mut().push(at.clone());
            Ok::<_, ()>(match at.as_str() {
                "65536.0" => (vec![said("Üçüncü"), said("Son")], Some("65536.2".into())),
                "65536.2" => (vec![said("İlk"), said("İkinci")], None),
                _ => (Vec::new(), None),
            })
        };
        assert_eq!(find(|n| format!("{n}.0"), read), Ok(Some("İlk".into())));
        assert_eq!(*asked.borrow(), ["65536.0", "65536.2"]);
        // It never ends.
        let read = |n: u64| Ok::<_, ()>((vec![said("Ortadan")], Some(n - 1)));
        assert_eq!(find(|n| n, read), Ok(None));
        assert_eq!(find(|n| n, |_| Err("Koptu")), Err("Koptu"));
        // Only as much as can go along.
        let read = |_: u64| Ok::<_, ()>((vec![said(&"uzun ".repeat(9000))], None));
        assert!(find(|n| n, read).unwrap().unwrap().len() <= LONGEST);
    }
}
