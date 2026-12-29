//! Sub-agents, switched off for a chat. Claude Code gets no tool that starts one, Codex has
//! a setting for it, and Antigravity can only be told.
//!
//! Work in the background of Huddlemux itself never starts any, so nothing is said there.
use crate::{
    chat::Chat,
    connection::{Connection, Profile},
};

/// In the hello of a host that can do it, and the name under which a message asks for it.
pub const FEATURE: &str = "subagents-off-v1";
/// The setting of Codex. It stands in the configuration reference of Codex under `agents`.
pub(crate) const CODEX: &str = "agents.enabled=false";
/// The tools of Claude Code that start an agent. "Task" is what older versions call "Agent".
const CLAUDE: [&str; 3] = ["Agent", "Task", "Workflow"];

/// Deny rules that take the tools away.
pub(crate) fn claude_off(chat: &Chat) -> Vec<String> {
    let off = chat.no_agents || crate::hands::instead(chat);
    match off && chat.connection == Connection::Claude {
        true => CLAUDE.map(String::from).to_vec(),
        false => Vec::new(),
    }
}
pub(crate) fn codex_off(chat: &Chat) -> bool {
    chat.no_agents && chat.connection == Connection::Codex
}
/// What an agent without a switch is told with a message.
pub(crate) fn asked(chat: &Chat) -> Option<String> {
    if chat.connection != Connection::LocalAcp(Profile::Antigravity) {
        return None;
    }
    if chat.no_agents {
        return Some(
            "For this request, do not start any subagents. Do all of the work yourself.".into(),
        );
    }
    chat.subagent_limit.map(|n| {
        format!(
            "For this request, if you delegate, keep at most {n} subagents running at once across this conversation. Wait for a slot before starting another."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU8;

    fn chat(connection: Connection) -> Chat {
        let mut chat = Chat::at(connection, "/".into(), None).unwrap();
        chat.subagent_limit = NonZeroU8::new(4);
        chat
    }
    #[test]
    fn each_assistant_is_kept_from_starting_agents_in_its_own_way() {
        let agy = Connection::LocalAcp(Profile::Antigravity);
        for (conn, tools, setting, told) in [
            (Connection::Claude, 3, false, false),
            (Connection::Codex, 0, true, false),
            (agy, 0, false, true),
        ] {
            let mut chat = chat(conn);
            assert!(claude_off(&chat).is_empty() && !codex_off(&chat));
            // The number alone is still told to the one that has no switch.
            assert_eq!(asked(&chat).is_some_and(|s| s.contains("at most 4")), told);
            chat.no_agents = true;
            assert_eq!(claude_off(&chat).len(), tools);
            assert_eq!(codex_off(&chat), setting);
            assert_eq!(
                asked(&chat).is_some_and(|s| s.contains("do not start")),
                told
            );
        }
    }
    /// What the program itself gets to see when a chat starts it.
    #[cfg(unix)]
    #[test]
    fn the_program_is_started_without_them() {
        use crate::{discovery::LaunchSpec, subscription::Pipe};
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = std::env::temp_dir().join(format!("hx-no-agents-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("assistant");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.part\"\nmv \"$0.part\" \"$0.args\"\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        for (connection, word) in [
            (Connection::Claude, r#""Agent","Task","Workflow""#),
            (Connection::Codex, CODEX),
        ] {
            for off in [true, false] {
                let mut chat = chat(connection);
                (chat.cwd, chat.no_agents) = (dir.clone(), off);
                let pipe = Pipe::start(LaunchSpec::given(&exe), &chat, false, &[]).unwrap();
                let args = dir.join("assistant.args");
                let told = (0..500).find_map(|_| {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    fs::read_to_string(&args).ok()
                });
                drop(pipe);
                let told = told.expect("the program ran");
                assert_eq!(told.contains(word), off, "{told}");
                fs::remove_file(args).unwrap();
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
