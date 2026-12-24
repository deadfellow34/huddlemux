//! A key that brings Ortak with an empty message to the front, whatever program is in
//! use, and sends it back.
use super::{HERE, Order};
use crate::{
    app::{App, Msg},
    kit::{pick, setting},
    preferences::Set,
    theme::Ink,
    view::{El, small},
};
use iced::{Task, widget::column, window};
use std::fmt;

/// The keys to choose from. AltGr is Ctrl+Alt on a Turkish keyboard, so none has these
/// two, and none types a letter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Key {
    #[default]
    Off,
    WinO,
    WinY,
    F8,
}
impl Key {
    const ALL: [Self; 4] = [Self::Off, Self::WinO, Self::WinY, Self::F8];
    /// The name in the file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "",
            Self::WinO => "win-shift-o",
            Self::WinY => "win-shift-y",
            Self::F8 => "ctrl-shift-f8",
        }
    }
    pub fn read(name: &str) -> Self {
        let mut all = Self::ALL.into_iter();
        all.find(|key| key.name() == name).unwrap_or_default()
    }
}
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Off => "Kapalı",
            Self::WinO => "Win+Shift+O",
            Self::WinY => "Win+Shift+Y",
            Self::F8 => "Ctrl+Shift+F8",
        })
    }
}
/// Why Windows does not give the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Refused {
    Taken,
    /// The number of the error.
    Odd(i32),
}
#[derive(Default)]
pub(crate) struct Summon {
    /// What the thread was told.
    key: Key,
    refused: Option<Refused>,
}
#[cfg(feature = "visual-test")]
impl Summon {
    pub fn show(&mut self, refused: Refused) {
        self.refused = Some(refused)
    }
}

impl App {
    /// Only the window that others find has the key.
    pub(super) fn tell_key(&mut self) {
        let key = match self.place.first() {
            true => self.prefs.outside.key,
            false => Key::Off,
        };
        if std::mem::replace(&mut self.shell.summon.key, key) != key {
            self.shell.summon.refused = None;
            self.shell.order(Order::Key(key))
        }
    }
    pub(super) fn key_told(&mut self, key: Key, refused: Option<Refused>) {
        // The answer to an older choice says nothing now.
        if key == self.shell.summon.key {
            self.shell.summon.refused = refused
        }
    }
    /// The key was pressed. `front`: this window was in use at that moment.
    pub(super) fn summoned(&mut self, front: bool) -> Task<Msg> {
        if front && !self.away() {
            return match self.stays(false) {
                // Without an icon it stays: this key never ends Ortak.
                true => self.put_away(),
                false => window::oldest().and_then(|id| window::minimize(id, true)),
            };
        }
        let t = self.current();
        let chat = match t.welcome() && t.ssh.is_none() {
            // What was written stays.
            true => self.activate(),
            false => self.begin_anew(),
        };
        Task::batch([chat, self.come_forward()])
    }
    pub(super) fn key_setting(&self, c: Ink) -> Option<El<'_>> {
        let now = self.prefs.outside.chosen();
        let chosen = now.key;
        let choose = move |key| Set::Outside(super::Outside { key, ..now.clone() }).into();
        let row = setting(
            "Her yerden çağır",
            "Huddlemux açıkken bu tuş onu her programdan boş bir mesajla öne getirir. Yeniden basınca geri gider.",
            pick(Key::ALL.to_vec(), Some(chosen), choose, c),
            c,
        );
        let refused = self.shell.summon.refused.filter(|_| chosen != Key::Off);
        let trouble = refused.map(|why| {
            let words = match why {
                Refused::Taken => {
                    format!("{chosen} başka bir programda kullanılıyor. Başka bir tuş seç.")
                }
                Refused::Odd(code) => {
                    format!("Windows {chosen} tuşunu vermedi (0x{code:08X}). Başka bir tuş seç.")
                }
            };
            small(words, c.gold)
        });
        let other = chosen != Key::Off && refused.is_none() && !self.place.first();
        let other = other.then(|| {
            let words = match self.is_far() {
                true => {
                    "Bu tuş sunucu penceresini değil, bu bilgisayarın Huddlemux penceresini çağırır. Seçimin orada en geç bir dakika içinde geçerli olur."
                }
                false => {
                    "Bu tuş ilk açtığın Huddlemux penceresini çağırır. Seçimin orada en geç bir dakika içinde geçerli olur."
                }
            };
            small(words, c.muted)
        });
        HERE.then(|| column![row, trouble, other].spacing(10).into())
    }
}

#[cfg(test)]
mod tests;
