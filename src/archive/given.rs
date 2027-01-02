//! What Antigravity gave to a call. The short log keeps each argument as JSON in a text of its
//! own, and that JSON ends after 2 KB with "\n<truncated 812 bytes>". The full log keeps them as
//! they are. One text can look like either: a word in quotes that is searched for is JSON too.
//! So all of a call tell together which log it is from.
use crate::json::{self, Value};

/// Stands behind what is there of a text.
const MORE: &str = "\n… Devamı kısaltıldı.";

pub(super) struct Given<'v> {
    args: &'v Value<'v>,
    packed: bool,
}
impl<'v> Given<'v> {
    pub(super) fn to(call: &'v Value<'v>) -> Self {
        let args = &call["args"];
        let json = |v: &Value<'_>| match v {
            Value::String(text) => part(text).is_some() || json::parse(text.as_bytes()).is_some(),
            _ => false,
        };
        let packed = matches!(args, Value::Object(all) if all.iter().all(|(_, v)| json(v)));
        Self { args, packed }
    }
    pub(super) fn has(&self, name: &str) -> bool {
        self.args[name].exists()
    }
    /// A text to look at. Of a long one there may be only the beginning, and it says so.
    pub(super) fn text(&self, name: &str) -> String {
        let begins = || {
            let part = part(self.args[name].text())?;
            Some(opened(part) + MORE)
        };
        self.whole(name).or_else(begins).unwrap_or_default()
    }
    /// None when only a part of the text is there.
    pub(super) fn whole(&self, name: &str) -> Option<String> {
        let text = self.args[name].text();
        if !self.packed || text.is_empty() {
            return Some(text.to_owned());
        }
        match json::parse(text.as_bytes())? {
            Value::String(text) => Some(text.into_owned()),
            _ => Some(text.to_owned()),
        }
    }
    /// Reads what is no text. False when only a part of it is there.
    pub(super) fn read(&self, name: &str, read: impl FnOnce(&Value<'_>)) -> bool {
        let value = &self.args[name];
        match value.text() {
            "" => read(value),
            text => match json::parse(text.as_bytes()) {
                Some(value) => read(&value),
                None => return false,
            },
        }
        true
    }
}
/// What is there of the JSON of a long text. A line of it can only end where it was cut.
fn part(text: &str) -> Option<&str> {
    let (part, rest) = text.split_once("\n<truncated ")?;
    let count = rest.strip_suffix(" bytes>")?;
    let count = !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit());
    count.then_some(part)
}
/// The text whose JSON begins so. It can end within a letter such as `\u001b`.
fn opened(part: &str) -> String {
    let ends = (0..=12).filter_map(|n| part.get(..part.len().checked_sub(n)?));
    let mut texts = ends.filter_map(|part| {
        let whole = format!("{part}\"");
        let whole = json::parse(whole.as_bytes())?;
        let text = whole.text();
        // Half of an emoji at the end is where the text was cut.
        Some(text.strip_suffix('\u{fffd}').unwrap_or(text).to_owned())
    });
    texts.next().unwrap_or_else(|| part.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read<T>(args: &str, look: impl Fn(&Given<'_>) -> T) -> T {
        let call = format!(r#"{{"args":{args}}}"#);
        look(&Given::to(&json::parse(call.as_bytes()).unwrap()))
    }

    #[test]
    fn a_text_is_the_same_from_both_logs() {
        for args in [
            r#"{"Path":"\"/p/a\"","Target":"\"\\\"ad\\\"\"","Overwrite":"true","Content":"\"\""}"#,
            r#"{"Path":"/p/a","Target":"\"ad\"","Overwrite":true,"Content":""}"#,
        ] {
            let texts = ["Path", "Target", "Content", "None"];
            let texts = read(args, |given| texts.map(|name| given.text(name)));
            assert_eq!(texts, ["/p/a", "\"ad\"", "", ""], "{args}");
        }
    }
    #[test]
    fn a_text_that_ends_within_a_letter_is_read_up_to_it() {
        for end in ["", "\\", "\\u00", "\\ud83d", "\\ud83d\\ude"] {
            let text = json::quote(&format!("\"a\\nb{end}\n<truncated 90 bytes>"));
            let args = format!(r#"{{"CommandLine":{text}}}"#);
            let found = read(&args, |given| {
                (given.whole("CommandLine"), given.text("CommandLine"))
            });
            assert_eq!(found, (None, format!("a\nb{MORE}")), "{end}");
        }
    }
    #[test]
    fn a_file_that_speaks_of_the_mark_is_whole() {
        let text = "a\n<truncated 90 bytes>";
        let args = format!(r#"{{"Path":"/p/a","Content":{}}}"#, json::quote(text));
        let found = read(&args, |given| given.whole("Content"));
        assert_eq!(found.as_deref(), Some(text));
    }
}
