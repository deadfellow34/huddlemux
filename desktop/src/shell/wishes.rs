//! What the user wants of Ortak outside its window, as desktop.json keeps it.
use super::summon::Key;
use huddlemux_core::json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Outside {
    /// Closing the window only puts it beside the clock.
    pub stays: bool,
    /// The user has read once where the window went.
    pub told: bool,
    /// Brings the window from everywhere.
    pub key: Key,
    /// Notifications can be heard.
    pub sound: bool,
    /// Notifications say what an answer or a request is about.
    pub content: bool,
}
impl Default for Outside {
    fn default() -> Self {
        Self {
            stays: false,
            told: false,
            key: Key::Off,
            sound: true,
            content: false,
        }
    }
}
impl Outside {
    pub fn read(v: &Value) -> Self {
        Self {
            stays: v["stays"].yes(),
            told: v["told"].yes(),
            key: Key::read(v["key"].text()),
            sound: !v["sound"].exists() || v["sound"].yes(),
            content: v["content"].yes(),
        }
    }
    pub fn write(&self) -> String {
        let Self { stays, told, .. } = self;
        let (sound, content) = (self.sound, self.content);
        let key = self.key.name();
        format!(
            r#"{{"stays":{stays},"told":{told},"key":"{key}","sound":{sound},"content":{content}}}"#
        )
    }
    /// What the settings show and give back.
    pub fn chosen(&self) -> Self {
        Self {
            told: false,
            ..self.clone()
        }
    }
    pub fn choose(&mut self, new: Self) {
        let told = self.told;
        *self = Self { told, ..new }
    }
}
