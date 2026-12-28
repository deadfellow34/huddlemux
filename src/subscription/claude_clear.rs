//! `/clear` of Claude Code. It leaves the session and goes on in an empty one, which the
//! chat here knows nothing of: the steps and the pieces of each later answer would be those
//! of a stranger, and the reopened chat would be the old one again. A new chat is the same
//! without all of that, so the command is not offered, and not sent.
use crate::{json::Value, stream::CommandInfo};

const NAME: &str = "clear";
/// What else Claude Code takes for it, unless the user has a command of that name.
const ALSO: [&str; 2] = ["new", "reset"];
const WHY: &str = concat!(
    "“/clear” bu sohbette kullanılamaz, mesajın gönderilmedi. ",
    "Temiz bir başlangıç için yeni sohbet aç, bu sohbet de yerinde kalır."
);

/// The words that mean it, from the list of all commands.
pub(super) fn words(commands: &Value<'_>) -> Vec<&'static str> {
    let own = |word: &&str| {
        let mut rows = commands.items().iter();
        !rows.any(|row| row["name"].text() == *word)
    };
    let also = ALSO.into_iter().filter(own);
    [NAME].into_iter().chain(also).collect()
}
/// What the user can pick from.
pub(super) fn without(commands: &Value<'_>) -> Vec<CommandInfo> {
    let mut list = CommandInfo::list(commands);
    list.retain(|command| command.name != NAME);
    list
}
pub(super) fn refused(text: &str, words: &[&str]) -> Option<&'static str> {
    let word = text.trim_start().strip_prefix('/')?;
    let word = word.split(char::is_whitespace).next()?;
    words.contains(&word).then_some(WHY)
}
pub(crate) fn told(notice: &str) -> bool {
    notice == WHY
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn a_command_of_the_user_with_that_name_still_works() {
        let list = |text: &str| words(&json::parse(text.as_bytes()).unwrap());
        assert_eq!(
            list(r#"[{"name":"clear"},{"name":"compact"}]"#),
            ["clear", "new", "reset"]
        );
        let own = list(r#"[{"name":"clear"},{"name":"reset"}]"#);
        assert_eq!(own, ["clear", "new"]);
        for (text, no) in [
            ("/clear", true),
            (" /new\nmerhaba", true),
            ("/reset", false),
            ("/clearance", false),
            ("clear", false),
            ("/", false),
        ] {
            assert_eq!(refused(text, &own).is_some(), no, "{text}")
        }
        // Another assistant has no such words.
        assert_eq!(refused("/clear", &[]), None);
    }
}
