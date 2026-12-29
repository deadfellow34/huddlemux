//! Codex asks the user in two ways. With `request_user_input` it stops until the answer is there.
//! With `request_user_input_async` it goes on, and whatever it does meanwhile is a guess. Users
//! took that for a question that waits for them, so Codex is asked to stop.
//!
//! The first tool exists outside of the plan mode only with a switch, and nothing can take the
//! second one alone away. So Codex gets the switch, and is told in words which one to use.

/// The first version that is known to take the switch with a thread.
const SINCE: (u32, u32) = (0, 180);
const WORDS: &str = "When you need an answer, a decision or a choice from the user, call the `request_user_input` tool and wait for the answer. Do not use `request_user_input_async`, and do not go on with a guess while a question is open.";
/// Entries for the settings of a thread. It is an unfinished feature for Codex, and without the
/// second one it would warn the user of that in every chat.
const SWITCH: &str =
    r#""features.default_mode_request_user_input":true,"suppress_unstable_features_warning":true"#;

/// What a new thread is told, and what is switched on for it.
pub(super) struct Wish {
    pub words: &'static str,
    pub switch: &'static str,
}
/// None: nobody could answer, or this Codex does not know the switch.
pub(super) fn wish(version: Option<(u32, u32)>, shows: bool) -> Option<Wish> {
    let knows = version.is_some_and(|version| version >= SINCE);
    (shows && knows).then_some(Wish {
        words: WORDS,
        switch: SWITCH,
    })
}
/// What Codex hears of the user and of Huddlemux.
pub(super) fn beside(user: Option<String>, wish: Option<&Wish>) -> Option<String> {
    match (user, wish) {
        (Some(user), Some(wish)) => Some(format!("{user}\n\n{}", wish.words)),
        (user, wish) => user.or_else(|| wish.map(|wish| wish.words.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_is_asked_to_wait_where_somebody_can_answer() {
        assert!(wish(Some((0, 180)), true).is_some());
        assert!(wish(Some((1, 0)), true).is_some());
        for (version, shows) in [
            (Some((0, 180)), false),
            (Some((0, 179)), true),
            (None, true),
        ] {
            assert!(wish(version, shows).is_none(), "{version:?} {shows}");
        }
        let settings = format!("{{{SWITCH}}}");
        assert!(crate::json::parse(settings.as_bytes()).is_some());
    }

    #[test]
    fn it_stands_behind_what_the_user_says_to_all_assistants() {
        let wish = wish(Some((0, 180)), true);
        let both = beside(Some("Kısa yaz.".into()), wish.as_ref()).unwrap();
        assert!(both.starts_with("Kısa yaz.\n\nWhen you need"), "{both}");
        assert_eq!(beside(None, wish.as_ref()).as_deref(), Some(WORDS));
        let user = beside(Some("Kısa yaz.".into()), None);
        assert_eq!(user.as_deref(), Some("Kısa yaz."));
        assert_eq!(beside(None, None), None);
    }
}
