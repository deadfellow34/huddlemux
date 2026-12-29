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

    /// The settings allow no sub-agents. A number that was picked for this chat allows them.
    pub(crate) fn agents_off(&self) -> bool {
        let t = self.current();
        self.can_limit_agents()
            && t.agent_limit.is_none()
            && self.prefs.agent_limits.off(t.ssh.is_some())
    }

    /// They are switched off, but the Huddlemux over there is too old for that.
    pub(super) fn agents_stay(&self) -> Option<String> {
        (self.current().welcome() && self.agents_on_anyway()).then(|| {
            "Alt ajanlar burada kapatılamaz, uzak bilgisayardaki Huddlemux’u güncelle".into()
        })
    }

    fn agents_on_anyway(&self) -> bool {
        let known = |l: &crate::ssh::Link| l.knows(huddlemux_core::subagents::FEATURE);
        let old = self.current().ssh.is_some() && !self.ssh_link().is_some_and(known);
        old && self.agents_off()
    }

    pub(super) fn limit_label(&self) -> String {
        if self.agents_off() && !self.agents_on_anyway() {
            return "Alt ajanlar · kapalı".into();
        }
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
            _ if self.prefs.agent_limits.off(t.ssh.is_some()) => "Genel ayar · kapalı".into(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        platform::Prefs,
        preferences::Set,
        worker::{Command, Handle},
    };
    use iced::widget::text_editor::Content;

    #[test]
    fn switched_off_counts_for_every_message_here_and_there() {
        for there in [None, Some(false), Some(true)] {
            let (mut a, _) = App::new();
            a.prefs = Prefs::default();
            a.tab().chat.cwd = "/proje".into();
            let _ = a.update(Set::AgentsOff(there.is_some(), true).into());
            if let Some(old) = there {
                a.far_from("Ofis", "/srv/proje".into(), old);
                assert_eq!(a.agents_stay().is_some(), old);
                assert_eq!(a.limit_label().ends_with("kapalı"), !old);
                let heard = a.far_tells_back(|_| serde_json::json!({}));
                a.tab().draft = Content::with_text("Derle");
                let task = a.update(Msg::Send);
                crate::testing::run(&mut a, task, |_| false);
                let heard = heard.lock().unwrap();
                let sent = heard.iter().find(|v| v["text"] == "Derle").unwrap();
                assert_eq!(sent[huddlemux_core::subagents::FEATURE], true);
                continue;
            }
            let (worker, asked) = Handle::idle();
            a.tab().worker = Some(worker);
            assert!(a.limit_label().ends_with("kapalı"));
            let _ = a.dispatch(Command::Send("Derle".into()), None);
            assert!(asked.try_recv().unwrap().chat.no_agents);
            // A number for this chat is a wish for them.
            a.tab().agent_limit = NonZeroU8::new(3);
            assert!(!a.agents_off());
        }
    }
    #[test]
    fn it_outlives_the_window_and_goes_back_with_its_page() {
        let mut p = Prefs::default();
        p.put(Set::AgentsOff(true, true));
        p.put(Set::AgentLimit(
            crate::platform::limits::SUPPORTED[0],
            false,
            NonZeroU8::new(4),
        ));
        let kept = Prefs::parse(p.encode().as_bytes()).agent_limits;
        assert_eq!(kept, p.agent_limits);
        assert_eq!((kept.off(false), kept.off(true)), (false, true));
        let (now, first) = p.changed(crate::app::SettingsTab::Chat);
        assert!(now.contains(&Set::AgentsOff(true, true)));
        assert!(first.contains(&Set::AgentsOff(true, false)));
    }
}
