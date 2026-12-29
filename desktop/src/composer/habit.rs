//! What Enter does where a message is written, and where a message goes that is
//! sent while an answer runs. Both are settings, and everything that names these
//! keys reads them here.
use crate::{
    app::{App, Tab},
    composer::Line,
    follow::Action,
    kit::{group, segmented, setting},
    platform::Prefs,
    preferences::Set,
    shortcuts::{Shortcut, spelled},
    theme::Ink,
    view::El,
};
use iced::keyboard::{Key, Modifiers, key::Named};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stroke {
    Send,
    /// During an answer: the way the setting did not choose.
    Other,
}
/// What this press does, None when it begins a new line or is another key. `enter`:
/// Enter alone sends.
pub(crate) fn stroke(enter: bool, key: &Key, m: Modifiers) -> Option<Stroke> {
    if *key != Key::Named(Named::Enter) {
        return None;
    }
    match (enter, m.command(), m.shift()) {
        (true, false, false) | (false, true, false) => Some(Stroke::Send),
        (true, true, false) | (false, true, true) => Some(Stroke::Other),
        _ => None,
    }
}

const ENTER: &str = "Enter";
const WITH: &str = "Mod Enter";
const BOTH: &str = "Mod Shift Enter";
const LINE: &str = "Shift Enter";

impl Prefs {
    /// The keys that send, for a tip.
    pub(crate) fn send_keys(&self) -> String {
        spelled(if self.enter { ENTER } else { WITH })
    }
    pub(super) fn other_keys(&self) -> String {
        spelled(if self.enter { WITH } else { BOTH })
    }
    /// The name and the keys of a shortcut, as the settings made them.
    pub(crate) fn taught(&self, one: &Shortcut) -> (&'static str, &'static str) {
        match (one.combo, self.enter, self.direct) {
            (ENTER, enter, direct) => (
                match direct {
                    true => "Gönder, yanıt sürerken yanıta ilet",
                    false => one.title,
                },
                if enter { ENTER } else { WITH },
            ),
            (WITH, enter, direct) => (
                match direct {
                    true => "Yanıt sürerken sıraya ekle",
                    false => one.title,
                },
                if enter { WITH } else { BOTH },
            ),
            (LINE, false, _) => (one.title, ENTER),
            _ => (
                one.title,
                one.what.map_or(one.combo, |what| self.keys.combo(what)),
            ),
        }
    }
}
impl Tab {
    /// Another instruction can be written while the assistant confirms the last one.
    pub(crate) fn accepts_directions(&self) -> bool {
        self.busy
            && !self.cancelled
            && self.response.is_some()
            && self.followups.can_steer
            && !self.waiting()
    }
    pub(crate) fn steers(&self) -> bool {
        self.accepts_directions() && self.followups.direction.is_none()
    }
    /// Match the live button to what the provider can accept for this turn.
    pub(crate) fn steers_draft(&self) -> bool {
        self.accepts_directions()
            && self.followups.steers_files(&self.pictures)
            && crate::follow::State::ordinary(&self.draft.text())
    }
}
impl App {
    /// What sending does while an answer runs.
    pub(crate) fn during(&self) -> Action {
        match self.prefs.direct && self.current().steers_draft() {
            true => Action::Steer,
            false => Action::Add,
        }
    }
    /// What the keys do with the box while an answer runs, for the line under it.
    pub(super) fn sending(&self) -> String {
        let (send, other) = (self.prefs.send_keys(), self.prefs.other_keys());
        if self.drafted() != Line::Message {
            return format!("{send} komutu çalıştırır");
        }
        if self.boxed().is_some() {
            return format!("{send} soruyu yanıtlar");
        }
        if !self.current().steers_draft() {
            return format!("{send} sıraya ekler, yanıt bitince gider");
        }
        match self.prefs.direct {
            true => format!("{send} yanıta iletir, {other} sıraya ekler"),
            false => format!("{send} sıraya ekler, {other} yanıta iletir"),
        }
    }
    /// The sign and the words of the round button for a message.
    pub(super) fn send_face(&self) -> (&'static str, String) {
        let keys = self.prefs.send_keys();
        match (self.current().busy, self.during()) {
            (true, Action::Steer) => ("up", format!("Yanıta ilet ({keys})")),
            (true, _) => ("queue", format!("Sıraya ekle ({keys})")),
            _ => ("up", format!("Gönder ({keys})")),
        }
    }
    pub(crate) fn typing_settings(&self, c: Ink) -> El<'_> {
        let p = &self.prefs;
        let enter = [("Gönderir", true), ("Yeni satır açar", false)];
        let enter = enter.map(|(title, on)| (title, p.enter == on, Set::Enter(on).into()));
        let keys = if p.enter {
            format!("Yeni satır için {}.", spelled(LINE))
        } else {
            format!("Göndermek için {}.", spelled(WITH))
        };
        let direct = [("Sıraya girer", false), ("Yanıta iletilir", true)];
        let direct = direct.map(|(title, on)| (title, p.direct == on, Set::Direct(on).into()));
        let other = p.other_keys();
        let goes = if p.direct {
            format!(
                "{other} sıraya ekler. Asistanın çalışan turda alamadığı mesajlar da sıraya girer."
            )
        } else {
            format!("Yanıt bitince gider. {other} onu yanıta iletir.")
        };
        let rows = [
            Some(setting("Enter", keys, segmented(enter, c), c)),
            Some(setting(
                "Yanıt sürerken yazdığın mesaj",
                goes,
                segmented(direct, c),
                c,
            )),
            Some(self.tidy_setting(c)),
            Some(self.next_setting(c)),
        ];
        group("Mesaj yazma", rows, c)
    }
}

#[cfg(test)]
mod tests;
