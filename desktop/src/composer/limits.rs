//! A chat can follow the defaults for this computer or choose its own limit.
use super::Choice;
use crate::app::{App, Menu, Msg};
use huddlemux_core::{
    connection::Connection,
    hands::{self, By},
};
use std::num::NonZeroU8;

const PRESETS: [u8; 5] = [1, 3, 5, 10, 20];
pub(super) const MOST: &str = "Eş zamanlı alt ajan sınırı";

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

    /// Whether the assistant of this chat can hand work to another one.
    pub(super) fn can_lend(&self) -> bool {
        self.current().chat.connection == Connection::Claude
    }
    fn lends_there(&self) -> bool {
        let known = |l: &crate::ssh::Link| l.knows(hands::FEATURE);
        self.current().ssh.is_none() || self.ssh_link().is_some_and(known)
    }
    /// Who does the work that the assistant hands out, with the next message.
    pub(crate) fn hands(&self) -> hands::Choice {
        let usual = &self.prefs.agent_limits.hands;
        match self.can_lend() && self.lends_there() {
            true => hands::Choice {
                by: self.current().hands.unwrap_or(usual.by),
                ..usual.clone()
            },
            false => Default::default(),
        }
    }
    /// Picks that for this chat. It stays, whatever the settings say later.
    pub(crate) fn lend(&mut self, by: By) {
        if self.can_lend() {
            self.tab().hands = Some(by)
        }
    }
    fn hands_rows(&self) -> Vec<Choice> {
        if !self.can_lend() {
            return vec![];
        }
        let (now, able) = (self.hands().by, self.lends_there());
        let rows = By::ALL.map(|by| {
            let hint = match by {
                By::Own => "Kendi alt ajanları",
                _ if !able => "Uzaktaki Huddlemux’u güncelle",
                By::Codex => "Claude yönetir, Codex yapar",
                By::Both => "Claude her işte seçer",
            };
            Choice::new(by.label(), Msg::AgentsBy(by))
                .hint(hint)
                .on(by == now)
                .off(!able && by != By::Own)
        });
        let mut rows = Vec::from(rows);
        rows[0].head = "Alt ajanları kim yapsın?".into();
        rows
    }

    fn agents_on_anyway(&self) -> bool {
        let known = |l: &crate::ssh::Link| l.knows(huddlemux_core::subagents::FEATURE);
        let old = self.current().ssh.is_some() && !self.ssh_link().is_some_and(known);
        old && self.agents_off()
    }

    pub(super) fn limit_label(&self) -> String {
        let all = std::iter::once("Alt ajanlar".to_owned()).chain(self.limit_short());
        all.collect::<Vec<_>>().join(" · ")
    }
    /// What there differs from the usual: who does the work, and how many at once.
    pub(super) fn limit_short(&self) -> Option<String> {
        if self.agents_off() && !self.agents_on_anyway() {
            return Some("kapalı".into());
        }
        let by = self.hands().by;
        let by = (by != By::Own).then(|| by.label().to_owned());
        let most = self.agent_limit().map(|n| n.to_string());
        let all: Vec<_> = by.into_iter().chain(most).collect();
        (!all.is_empty()).then(|| all.join(" · "))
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
        let mut rows = self.hands_rows();
        let mut first = Choice::new("Varsayılan", Msg::AgentLimit(None))
            .hint(default)
            .on(picked.is_none());
        if !rows.is_empty() {
            first.head = MOST.into()
        }
        rows.push(first);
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
    fn pick(a: &mut App, label: &str) {
        let _ = a.update(Msg::Menu(Menu::AgentLimit));
        let rows = a.picker().unwrap();
        let row = rows.iter().find(|row| row.title == label).unwrap();
        assert!(!row.off, "{label}");
        let _ = a.update(row.msg.clone());
    }
    fn far_choice(old: bool) -> (App, serde_json::Value) {
        let (mut a, _) = App::new();
        a.prefs = Prefs::default();
        a.far_from("Ofis", "/srv/proje".into(), old);
        a.tab().chat.connection = Connection::Claude;
        a.prefs.agent_limits.hands.by = By::Codex;
        let heard = a.far_tells_back(|_| serde_json::json!({}));
        a.tab().draft = Content::with_text("Derle");
        let task = a.update(Msg::Send);
        crate::testing::run(&mut a, task, |_| false);
        let heard = heard.lock().unwrap();
        let sent = heard.iter().find(|v| v["text"] == "Derle").unwrap().clone();
        (a, sent)
    }

    #[test]
    fn claude_leads_and_codex_does_the_work_when_the_user_says_so() {
        let (mut a, _) = App::new();
        a.prefs = Prefs::default();
        a.tab().chat.cwd = "/proje".into();
        a.tab().chat.connection = Connection::Claude;
        assert_eq!(a.hands(), hands::Choice::default());
        assert_eq!(a.limit_label(), "Alt ajanlar");
        pick(&mut a, "Codex");
        assert_eq!(a.limit_label(), "Alt ajanlar · Codex");
        assert_eq!(a.limit_short().as_deref(), Some("Codex"));
        // Whoever looks at the message box sees it.
        for width in [1100., 1366., 1920.] {
            a.width = width;
            let words = a.worded();
            assert!(words.agents || words.agents_short, "{width}: {words:?}");
        }
        a.prefs.agent_limits.hands.model = Some("gpt-6-luna".into());
        let (worker, asked) = Handle::idle();
        a.tab().worker = Some(worker);
        let _ = a.dispatch(Command::Send("Derle".into()), None);
        let choice = asked.try_recv().unwrap().chat.hands;
        assert_eq!(choice.by, By::Codex);
        assert_eq!(choice.model.as_deref(), Some("gpt-6-luna"));
        // What was picked here stays when the settings change.
        let _ = a.update(Set::Hands(choice).into());
        pick(&mut a, "Codex");
        let _ = a.update(Set::Hands(Default::default()).into());
        assert_eq!(a.hands().by, By::Codex);
        pick(&mut a, "Claude");
        assert_eq!(a.current().hands, Some(By::Own));
        assert_eq!(a.hands().by, By::Own);
        // Another assistant has nobody to lend work to.
        a.tab().chat.connection = Connection::Codex;
        a.tab().hands = None;
        assert_eq!(a.hands(), hands::Choice::default());
        let rows = a.limit_rows();
        assert_eq!(rows[0].title, "Varsayılan");
        assert!(rows[0].head.is_empty());
    }
    #[test]
    fn a_computer_over_ssh_hears_of_it_only_when_it_can_do_it() {
        let (a, sent) = far_choice(false);
        assert_eq!(sent[hands::FEATURE]["by"], "codex", "{sent}");
        assert_eq!(a.limit_label(), "Alt ajanlar · Codex");
        let (a, sent) = far_choice(true);
        assert!(sent[hands::FEATURE].is_null(), "{sent}");
        assert_eq!(a.limit_label(), "Alt ajanlar");
        let rows = a.hands_rows();
        assert!(rows[0].on && !rows[0].off);
        assert!(rows[1].off && rows[1].hint.contains("güncelle"));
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
        let choice = hands::Choice {
            by: By::Both,
            model: Some("gpt-6".into()),
            effort: Some("high".into()),
        };
        p.put(Set::Hands(choice.clone()));
        let kept = Prefs::parse(p.encode().as_bytes()).agent_limits;
        assert_eq!(kept.hands, choice);
        assert_eq!(kept, p.agent_limits);
        assert_eq!((kept.off(false), kept.off(true)), (false, true));
        let (now, first) = p.changed(crate::app::SettingsTab::Chat);
        assert!(now.contains(&Set::AgentsOff(true, true)));
        assert!(first.contains(&Set::AgentsOff(true, false)));
        assert!(now.contains(&Set::Hands(choice)));
        assert!(first.contains(&Set::Hands(hands::Choice::default())));
    }
}
