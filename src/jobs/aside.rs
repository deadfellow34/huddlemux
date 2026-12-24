//! A question beside a chat that goes to a copy of it, so the answer knows what was said.
use super::Jobs;
use crate::{
    chat::Chat,
    fork::{self, Fork},
    model::Provider,
};

/// The word in `/agent codex --chat …` for such a question.
pub const KNOWS: &str = "--chat";

/// What a worker is started with. A question for the assistant of the chat goes to the same
/// model.
pub(super) fn args(chat: &Chat, provider: Provider, api: bool, from: Option<&Fork>) -> Vec<String> {
    let bill = if api { "api" } else { "sub" };
    let mut args = vec!["__worker".into(), provider.bin().into(), bill.into()];
    if provider == chat.connection.provider() && api == chat.connection.api() {
        args.push(chat.model.clone().unwrap_or_default());
        args.push(chat.effort.clone().unwrap_or_default());
        args.extend(from.map(|from| from.id.clone()))
    }
    args
}
/// The chat that a worker is told to copy.
pub(super) fn origin(args: &[String]) -> Option<Option<Fork>> {
    match args {
        [_, _] | [_, _, _, _] => Some(None),
        [_, bill, _, _, id] if bill == "sub" => Fork::new(id, None).map(Some),
        _ => None,
    }
}
impl Jobs {
    /// `from` is the chat as it was when the user was asked.
    pub fn aside(
        &mut self,
        chat: &Chat,
        provider: Provider,
        from: &Fork,
        prompt: &str,
    ) -> Result<(), String> {
        if fork::whole(chat, provider)? != *from {
            return Err("Sohbet değişti, soru gönderilmedi. Yeniden sor.".into());
        }
        self.begin(chat, provider, false, prompt, false, Some(from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Connection;

    fn chat(connection: Connection) -> Chat {
        let mut chat = Chat::at(connection, std::env::temp_dir(), None).unwrap();
        chat.id = Some("old".into());
        chat.model = Some("big".into());
        chat
    }
    #[test]
    fn only_the_assistant_of_a_chat_is_told_which_one_to_copy() {
        let chat = chat(Connection::Codex);
        let from = fork::whole(&chat, Provider::Codex).unwrap();
        let told = args(&chat, Provider::Codex, false, Some(&from));
        assert_eq!(told, ["__worker", "codex", "sub", "big", "", "old"]);
        assert_eq!(origin(&told[1..]), Some(Some(from.clone())));
        assert_eq!(args(&chat, Provider::Codex, false, None).len(), 5);
        assert_eq!(args(&chat, Provider::Claude, false, Some(&from)).len(), 3);
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        for wrong in [
            words(&["codex", "api", "", "", "old"]),
            words(&["codex", "sub", "", "", "--all"]),
            words(&["codex", "sub", "", "", ""]),
            words(&["codex", "sub", ""]),
        ] {
            assert_eq!(origin(&wrong), None, "{wrong:?}");
        }
    }
    #[test]
    fn a_question_goes_to_the_chat_the_user_was_asked_about() {
        let mut chat = chat(Connection::Claude);
        let from = fork::whole(&chat, Provider::Claude).unwrap();
        assert!(fork::whole(&chat, Provider::Codex).is_err());
        chat.id = Some("new".into());
        let mut jobs = Jobs::default();
        let why = jobs.aside(&chat, Provider::Claude, &from, "Neden?");
        assert!(why.unwrap_err().contains("Sohbet değişti"));
        chat.id = None;
        assert!(fork::whole(&chat, Provider::Claude).is_err());
        chat.connection = Connection::Anthropic;
        chat.id = Some("old".into());
        assert!(fork::whole(&chat, Provider::Claude).is_err());
        assert!(jobs.jobs.is_empty());
    }
}
