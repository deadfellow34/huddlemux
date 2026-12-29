//! A chat that begins with what another one knows. That one stays as it is: the assistant
//! copies its session when the first message is sent, up to a point in it if there is one.
use crate::{
    acp,
    chat::{Chat, sent_along, speaker},
    discovery::{self, LaunchSpec},
    json::{Value, quote},
    model::{Provider, safe_id},
    stream::{Event, Sink},
    subscription::{CLOSED, ENDED, UNBEGUN, whole_turns},
};
use std::path::Path;

/// The first Claude Code that is known to end a copied session at a message.
const PRECISE: (u32, u32, u32) = (2, 1, 354);

pub const LOST: &str = "Asistan eski sohbeti bu noktadan açamadı.";
const OLD: &str = "Bu asistan sürümü bir sohbeti ortasından ayıramıyor.";
const OPEN: &str = "Bu asistan sürümü sohbeti yalnız okuyarak ve kayıt bırakmadan açmadı, bu yüzden soru gönderilmedi. Asistanı güncelle ya da soruyu sohbet olmadan sor.";
const DEAF: &str =
    "Asistan bu sohbeti açamadı, soru gönderilmedi. Soruyu sohbet olmadan da sorabilirsin.";

/// Where a chat comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fork {
    /// The session of the other chat.
    pub id: String,
    /// The last thing that goes along: a turn of Codex or a message of Claude Code. None: all.
    pub at: Option<String>,
}
impl Fork {
    /// Both names come from a log or an answer and go to a program.
    pub fn new(id: &str, at: Option<&str>) -> Option<Self> {
        let good = safe_id(id) && at.is_none_or(safe_id);
        good.then(|| Self {
            id: id.into(),
            at: at.map(Into::into),
        })
    }
}

/// The point at which the message in this record ends. `turn` is the one of Codex that the
/// records before it belong to.
pub(crate) fn mark(
    v: &Value<'_>,
    api: bool,
    provider: Provider,
    turn: &mut Option<String>,
) -> Option<String> {
    let known = |id: &str| safe_id(id).then(|| id.to_owned());
    match provider {
        // Claude Code ends a copy only at a message, not at what came into an answer.
        Provider::Claude if !api && !sent_along(v) => {
            speaker(v).and_then(|_| known(v["uuid"].text()))
        }
        Provider::Codex if !api => {
            let p = &v["payload"];
            let kind = p["type"].text();
            if v["type"].text() == "turn_context" || kind == "task_started" {
                *turn = known(p["turn_id"].text())
            }
            let own = p["turn_id"].text();
            let mark = if own.is_empty() {
                turn.clone()
            } else {
                known(own)
            };
            if matches!(kind, "task_complete" | "turn_aborted") {
                *turn = None
            }
            mark
        }
        _ => None,
    }
}

/// All of a chat, for a question beside it. Or why the answer cannot know it.
pub fn whole(chat: &Chat, to: Provider) -> Result<Fork, String> {
    let c = chat.connection;
    if c.api() || !matches!(c.provider(), Provider::Codex | Provider::Claude) {
        return Err("Yan soru bu bağlantıdaki sohbeti bilemez.".into());
    }
    if c.provider() != to {
        return Err(format!("Bu sohbeti yalnızca {} bilebilir.", c.provider()));
    }
    let from = chat.id.as_deref().and_then(|id| Fork::new(id, None));
    from.ok_or_else(|| "Sohbet henüz başlamadı.".into())
}
/// All of a chat, for a new one that works in another folder. None: only quotes can go there.
/// Claude Code finds a session from its own folder only, Codex is told the new one.
pub fn elsewhere(chat: &Chat) -> Option<Fork> {
    if chat.connection.provider() != Provider::Codex {
        return None;
    }
    let from = match &chat.id {
        Some(id) => Fork::new(id, None),
        None => chat.fork.clone(),
    };
    from.filter(|_| precise(chat))
}
/// Whether the installed assistant can copy a chat up to a point in it. Asks the program for
/// its version or its requests, so this is nothing for the thread of the window.
pub fn precise(chat: &Chat) -> bool {
    let provider = chat.connection.provider();
    if chat.connection.api() || chat.connection.profile().is_some() {
        return false;
    }
    let Ok(spec) = discovery::resolve(provider, &chat.cwd) else {
        return false;
    };
    match provider {
        Provider::Codex => whole_turns(&spec, &chat.cwd),
        Provider::Claude => recent(&spec, &chat.cwd),
        Provider::Acp(_) => false,
    }
}
fn recent(spec: &LaunchSpec, cwd: &Path) -> bool {
    acp::remembered(spec, cwd, &["--version"]).is_ok_and(|told| version(&told) >= Some(PRECISE))
}
pub(crate) fn version(told: &str) -> Option<(u32, u32, u32)> {
    told.split_whitespace().find_map(|word| {
        let mut n = word.trim_start_matches('v').split('.').map(str::parse);
        Some((n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?))
    })
}

/// Whether these words say that the old session cannot be copied. Quotes from it still can go
/// along.
pub fn stuck(words: &str) -> bool {
    [LOST, OLD].contains(&words)
}
/// Whether these words say why such a chat did not begin.
pub(crate) fn told(words: &str) -> bool {
    stuck(words) || words == OPEN
}
/// How Claude Code is started for a chat that comes from another one.
pub(crate) fn flags(from: &Fork, spec: &LaunchSpec, chat: &Chat) -> Result<Vec<String>, String> {
    let from = Fork::new(&from.id, from.at.as_deref()).ok_or(LOST)?;
    crate::storage::back(chat.account, &from.id)?;
    let mut flags = vec!["--resume".into(), from.id, "--fork-session".into()];
    if let Some(at) = from.at {
        // An older one could go on from the end without a word.
        if !recent(spec, &chat.cwd) {
            return Err(OLD.into());
        }
        flags.extend(["--resume-session-at".into(), at])
    }
    if chat.background {
        flags.push("--no-session-persistence".into())
    }
    Ok(flags)
}
/// What `thread/fork` is told besides the settings of the chat.
pub(crate) fn fields(from: &Fork, chat: &Chat, points: bool) -> Result<String, String> {
    let from = Fork::new(&from.id, from.at.as_deref()).ok_or(LOST)?;
    let mut fields = format!(r#""threadId":{},"excludeTurns":true"#, quote(&from.id));
    if let Some(at) = from.at {
        if !points {
            return Err(OLD.into());
        }
        fields += &format!(r#","lastTurnId":{}"#, quote(&at))
    }
    if chat.background {
        fields += r#","ephemeral":true"#
    }
    Ok(fields)
}
/// Whether the answer to `thread/fork` is what was asked for.
pub(crate) fn proven(from: &Fork, chat: &Chat, reply: &Value<'_>) -> Result<(), String> {
    if reply["thread"]["id"].text() == from.id {
        return Err(LOST.into());
    }
    let bare = reply["sandbox"]["type"].text() == "readOnly" && reply["thread"]["ephemeral"].yes();
    if chat.background && !bare {
        return Err(OPEN.into());
    }
    Ok(())
}
/// Why the first message of such a chat did not go out, told to the user when the copy is
/// the reason.
pub(crate) fn failed(chat: &Chat, why: String, out: &mut dyn Sink) -> String {
    let refused = |why: &str| why.starts_with("Codex thread/fork") || why.starts_with(UNBEGUN);
    let copied = refused(&why) || [LOST, ENDED, CLOSED].contains(&&*why);
    let told = match () {
        _ if chat.id.is_some() || chat.fork.is_none() => return why,
        _ if [OLD, OPEN].contains(&&*why) => why,
        _ if copied && chat.background => DEAF.to_owned(),
        _ if copied => LOST.to_owned(),
        _ => return why,
    };
    out.event(Event::Notice(told.clone()));
    told
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn marks(provider: Provider, rows: &[&str]) -> Vec<Option<String>> {
        let mut turn = None;
        let read = |row: &&str| {
            let v = json::parse(row.as_bytes()).unwrap();
            mark(&v, false, provider, &mut turn)
        };
        rows.iter().map(read).collect()
    }
    fn some(name: &str) -> Option<String> {
        Some(name.into())
    }

    #[test]
    fn a_message_of_codex_ends_with_its_turn() {
        let rows = [
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"?"}}"#,
            r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"t1"}}"#,
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"a"}}"#,
            r#"{"type":"event_msg","payload":{"type":"task_complete","turn_id":"t1"}}"#,
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"b"}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","turn_id":"t2","item":{}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","turn_id":"--all"}}"#,
        ];
        let found = marks(Provider::Codex, &rows);
        assert_eq!(found[0], None);
        assert_eq!((&found[2], &found[3]), (&some("t1"), &some("t1")));
        assert_eq!(found[4], None);
        assert_eq!((&found[5], &found[6]), (&some("t2"), &None));
    }
    #[test]
    fn a_message_of_claude_has_its_own_name() {
        let rows = [
            r#"{"type":"assistant","uuid":"u-1"}"#,
            r#"{"type":"assistant","uuid":"u-2","isSidechain":true}"#,
            r#"{"type":"user","uuid":"-p"}"#,
            r#"{"type":"system","uuid":"u-3"}"#,
        ];
        let found = marks(Provider::Claude, &rows);
        assert_eq!(found, [some("u-1"), None, None, None]);
    }
    #[test]
    fn the_messages_of_a_page_carry_their_points() {
        let file = std::env::temp_dir().join(format!("ortak-marks-{}", std::process::id()));
        let row = |id: &str, who: &str| {
            format!(
                r#"{{"type":"{who}","uuid":"{id}","message":{{"role":"{who}","content":[{{"type":"text","text":"{id}"}}]}}}}"#
            )
        };
        let rows = [row("m-1", "user"), row("m-2", "assistant")];
        std::fs::write(&file, rows.join("\n")).unwrap();
        let dir = std::env::temp_dir();
        let chat = Chat::at(crate::connection::Connection::Claude, dir, None).unwrap();
        let (page, _) = crate::archive::Archive::page(&file, &chat, "", None).unwrap();
        std::fs::remove_file(&file).unwrap();
        let marks: Vec<_> = page.into_iter().map(|m| m.mark).collect();
        assert_eq!(marks, [some("m-1"), some("m-2")]);
    }
    #[test]
    fn a_name_that_could_be_an_option_goes_to_no_program() {
        assert!(Fork::new("s", Some("--dangerously")).is_none());
        assert!(Fork::new("-s", None).is_none() && Fork::new("", None).is_none());
        assert!(Fork::new("s", Some("a b")).is_none());
        assert_eq!(Fork::new("s", None).unwrap().at, None);
    }
    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert_eq!(version("2.1.354 (Claude Code)"), Some(PRECISE));
        assert!(version("v2.2.1") > Some(PRECISE) && version("2.1.99") < Some(PRECISE));
        assert!(version("Claude Code") < Some(PRECISE));
    }
}
