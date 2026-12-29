//! Small choices about what stands in a chat and in the message box beside the messages.
use huddlemux_core::json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// What the assistants share of their thinking.
    pub thoughts: bool,
    /// The button that puts a message into clear words.
    pub tidy: bool,
    /// What the assistant thinks that the user could write next.
    pub next: bool,
}
impl Default for Reading {
    fn default() -> Self {
        Self {
            thoughts: true,
            tidy: true,
            next: true,
        }
    }
}
impl Reading {
    /// What an older Huddlemux did not write is as at first.
    pub(crate) fn read(v: &Value<'_>) -> Self {
        let on = |key: &str| !v[key].exists() || v[key].yes();
        Self {
            thoughts: on("thoughts"),
            tidy: on("tidy"),
            next: on("next"),
        }
    }
    pub(crate) fn write(self) -> String {
        let Self {
            thoughts,
            tidy,
            next,
        } = self;
        format!(r#"{{"thoughts":{thoughts},"tidy":{tidy},"next":{next}}}"#)
    }
}
