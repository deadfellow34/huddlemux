//! A question beside a chat that goes to a copy of it, so the answer knows what was said.
use super::Jobs;
use crate::{
    accounts::Account,
    chat::Chat,
    fork::{self, Fork},
    model::Provider,
};

/// The word in `/agent codex --chat …` for such a question.
pub const KNOWS: &str = "--chat";

/// Between an assistant and its account.
const OF: char = '@';

/// What a worker is started with. A question for the assistant of the chat goes to the same
/// model and the same account.
pub(super) fn args(chat: &Chat, provider: Provider, api: bool, from: Option<&Fork>) -> Vec<String> {
    let bill = if api { "api" } else { "sub" };
    let same = provider == chat.connection.provider() && api == chat.connection.api();
    let who = match same && !chat.account.usual() {
        true => format!("{}{OF}{}", provider.bin(), chat.account),
        false => provider.bin().into(),
    };
    let mut args = vec!["__worker".into(), who, bill.into()];
    if same {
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
/// The assistant and the account that a worker is told.
pub(super) fn who(told: &str) -> Option<(Provider, Account)> {
    let (provider, account) = told.split_once(OF).unwrap_or((told, ""));
    Some((Provider::parse(provider).ok()?, Account::parse(account)?))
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
    fn a_question_takes_the_quota_of_the_account_of_the_chat() {
        let mut chat = chat(Connection::Claude);
        chat.account = Account::parse("00000000000000aa").unwrap();
        let told = args(&chat, Provider::Claude, false, None);
        assert_eq!(told[1], "claude@00000000000000aa");
        assert_eq!(who(&told[1]), Some((Provider::Claude, chat.account)));
        // Another assistant, or a key, has nothing to do with it.
        for (provider, api) in [(Provider::Codex, false), (Provider::Claude, true)] {
            let told = args(&chat, provider, api, None);
            assert_eq!(who(&told[1]), Some((provider, Account::USUAL)));
        }
        assert_eq!(who("claude@../x"), None);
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
