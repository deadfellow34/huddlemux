//! A chat can follow the defaults for this computer or choose its own limit.
use super::Choice;
use crate::app::{App, Menu, Msg};
use std::num::NonZeroU8;

const PRESETS: [u8; 5] = [1, 3, 5, 10, 20];

impl App {
    pub(crate) fn can_limit_agents(&self) -> bool {
        crate::platform::limits::SUPPORTED.contains(&self.current().chat.connection)
    }

    fn default_limit(&self) -> Option<NonZeroU8> {
        let t = self.current();
        self.prefs
            .agent_limits
            .get(t.chat.connection, t.ssh.is_some())
    }

    pub(crate) fn agent_limit(&self) -> Option<NonZeroU8> {
        if !self.can_limit_agents() {
            return None;
        }
        self.current().agent_limit.or_else(|| self.default_limit())
    }

    pub(super) fn limit_label(&self) -> String {
        match self.agent_limit() {
            Some(n) => format!("Alt ajanlar · {n}"),
            None => "Alt ajanlar".into(),
        }
    }

    pub(super) fn limit_rows(&self) -> Vec<Choice> {
        if !self.can_limit_agents() {
            return vec![];
        }
        let t = self.current();
        if self.menu == Some(Menu::CustomLimit) {
            let number = t.limit_input.parse::<NonZeroU8>().ok();
            return vec![Choice::new("Uygula", Msg::AgentLimit(number)).off(number.is_none())];
        }
        let picked = t.agent_limit;
        let default = match self.default_limit() {
            Some(n) => format!("Genel ayar · {n}"),
            None => "Asistanın varsayılanı".into(),
        };
        let mut rows = vec![
            Choice::new("Varsayılan", Msg::AgentLimit(None))
                .hint(default)
                .on(picked.is_none()),
        ];
        for n in PRESETS {
            let limit = NonZeroU8::new(n);
            rows.push(Choice::new(format!("{n} ajan"), Msg::AgentLimit(limit)).on(picked == limit));
        }
        let other = picked.filter(|n| !PRESETS.contains(&n.get()));
        rows.push(
            Choice::new("Özel sayı", Msg::Menu(Menu::CustomLimit))
                .hint(other.map_or_else(|| "1–255".into(), |n| n.to_string()))
                .on(other.is_some()),
        );
        rows
    }
}
