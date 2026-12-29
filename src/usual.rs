//! What a terminal chat starts with when the command does not say it: the assistant
//! that was used last, or else one that is installed, and the level of detail that was
//! chosen last.
use crate::{model::Provider, progress::Detail};
use huddlemux_core::{connection::Connection, discovery, hands, json, system};
use std::{fs, path::Path};

const FILE: &str = "assistant";
const LEVEL: &str = "thinking";
const HANDS: &str = "hands.json";

fn pick(kept: Option<&str>, installed: impl Fn(Provider) -> bool) -> Provider {
    let kept = kept.and_then(|name| Provider::parse(name.trim()).ok());
    kept.into_iter()
        .chain(Provider::ALL)
        .find(|p| installed(*p))
        .unwrap_or(Provider::Codex)
}
fn level(kept: Option<&str>) -> Detail {
    kept.and_then(|name| Detail::parse(name.trim()).ok())
        .unwrap_or_default()
}
fn kept(file: &str) -> Option<String> {
    fs::read_to_string(system::own().ok()?.join(file)).ok()
}
fn write(file: &str, name: &str) {
    let Ok(dir) = system::own() else { return };
    if kept(file).is_some_and(|old| old == name) {
        return;
    }
    // Without it the next chat opens as before.
    let _ = system::private(&dir).and_then(|()| system::atomic(&dir.join(file), name.as_bytes()));
}
pub fn assistant(cwd: &Path) -> Provider {
    pick(kept(FILE).as_deref(), |p| {
        discovery::resolve(p, cwd).is_ok()
    })
}
/// The level that was chosen in a chat.
pub fn detail() -> Detail {
    level(kept(LEVEL).as_deref())
}
pub fn keep_detail(detail: Detail) {
    write(LEVEL, detail.name())
}
/// Who does the work that the assistant of a chat hands out.
pub fn hands() -> hands::Choice {
    read_hands(kept(HANDS).as_deref())
}
fn read_hands(kept: Option<&str>) -> hands::Choice {
    let kept = kept.and_then(|text| json::parse(text.as_bytes()));
    kept.map_or_else(Default::default, |v| hands::Choice::decode(&v))
}
pub fn keep_hands(choice: &hands::Choice) {
    write(HANDS, &choice.encode())
}
/// Remembers who was chosen. Only a subscription: nothing that costs extra is
/// opened without being named.
pub fn keep(c: Connection) {
    if c.subscription() {
        write(FILE, c.provider().bin())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_last_assistant_comes_back_as_long_as_it_is_installed() {
        use Provider::{Claude, Codex};
        let all = |_| true;
        assert_eq!(pick(None, all), Codex);
        assert_eq!(pick(Some("claude\n"), all), Claude);
        assert_eq!(pick(Some("codex"), all), Codex);
        assert_eq!(pick(Some("bozuk"), all), Codex);
        // Only Claude Code is there: nobody has to name it.
        assert_eq!(pick(None, |p| p == Claude), Claude);
        assert_eq!(pick(Some("codex"), |p| p == Claude), Claude);
        assert_eq!(pick(Some("claude"), |_| false), Codex);
    }
    #[test]
    fn who_does_the_sub_agents_comes_back() {
        let choice = hands::Choice::read("codex gpt-6 high").unwrap();
        assert_eq!(read_hands(Some(&choice.encode())), choice);
        for odd in [None, Some(""), Some("codex"), Some("[]")] {
            assert_eq!(read_hands(odd), hands::Choice::default(), "{odd:?}");
        }
    }
    #[test]
    fn a_level_that_nobody_knows_is_the_usual_one() {
        assert_eq!(level(Some("full\n")), Detail::Full);
        assert_eq!(level(Some("low")), Detail::Low);
        for odd in [
            None,
            Some(""),
            Some("tam"),
            Some("full\0"),
            Some("full high"),
        ] {
            assert_eq!(level(odd), Detail::default(), "{odd:?}")
        }
    }
}
