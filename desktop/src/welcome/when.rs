//! When the welcome page comes. A file that cannot be read is no first start: the settings
//! of somebody may stand in it.
use crate::shared;
use serde_json::{Map, Value};
use std::{fs, path::Path};

const FILE: &str = "desktop.json";
/// What the other files of a window begin with, such as the chats of the last run.
const BESIDE: &str = "desktop-";

/// How far the user came, as the settings keep it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Mark {
    /// Nothing of it was ever shown here.
    #[default]
    New,
    /// The window was closed at this step.
    At(String),
    /// The user has put it off there.
    Later(String),
    /// A note was shown about it, and nobody is asked any more. It would go on there.
    Told(String),
    Done,
}
impl Mark {
    pub fn read(words: &str) -> Self {
        // The key is only ever compared with those of the steps.
        match words.split_once(':') {
            Some(("at", key)) => Self::At(key.into()),
            Some(("later", key)) => Self::Later(key.into()),
            Some(("told", key)) => Self::Told(key.into()),
            _ if words == "done" => Self::Done,
            _ => Self::New,
        }
    }
    pub fn write(&self) -> String {
        match self {
            Self::New => String::new(),
            Self::At(key) => format!("at:{key}"),
            Self::Later(key) => format!("later:{key}"),
            Self::Told(key) => format!("told:{key}"),
            Self::Done => "done".into(),
        }
    }
    pub fn key(&self) -> &str {
        match self {
            Self::At(key) | Self::Later(key) | Self::Told(key) => key,
            Self::New | Self::Done => "",
        }
    }
}
/// What this run does about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Start {
    /// Nothing, also where nobody can tell.
    #[default]
    Quiet,
    First,
    /// The settings are older than the page.
    Updated,
    /// The window was closed at this step.
    On(String),
    /// It was put off, and one note asks about it.
    Rests,
}

/// Looks before this run writes anything. `own` is None where the folder of Huddlemux is not
/// known.
pub(crate) fn look(own: Option<&Path>) -> Start {
    let Some(own) = own else {
        return Start::Quiet;
    };
    let Ok(text) = shared::text(&own.join(FILE)) else {
        return Start::Quiet;
    };
    let Some(text) = text else {
        return match beside(own) {
            Some(false) => Start::First,
            // The settings were taken away, but a window did run here.
            Some(true) => Start::Updated,
            None => Start::Quiet,
        };
    };
    let Ok(all) = serde_json::from_slice::<Map<String, Value>>(&text) else {
        return Start::Quiet;
    };
    match Mark::read(all.get("welcome").and_then(Value::as_str).unwrap_or("")) {
        Mark::New => Start::Updated,
        Mark::At(key) => Start::On(key),
        Mark::Later(_) => Start::Rests,
        Mark::Told(_) | Mark::Done => Start::Quiet,
    }
}
/// Whether a window left other files here. None: the folder cannot be read.
fn beside(own: &Path) -> Option<bool> {
    let all = match fs::read_dir(own) {
        Ok(all) => all,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    for one in all {
        let name = one.ok()?.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(BESIDE) && name.ends_with(".json") {
            return Some(true);
        }
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::Home;

    fn home(name: &str, files: &[(&str, &str)]) -> Home {
        let home = Home::new(name);
        fs::create_dir_all(&home.0).unwrap();
        for (name, text) in files {
            fs::write(home.0.join(name), text).unwrap()
        }
        home
    }
    fn start(files: &[(&str, &str)]) -> Start {
        look(Some(&home("welcome-when", files).0))
    }
    #[test]
    fn it_comes_by_itself_only_where_no_window_ever_ran() {
        let never = Home::new("welcome-never");
        assert_eq!(look(Some(&never.0)), Start::First, "no folder yet");
        assert_eq!(start(&[]), Start::First);
        // The program for the terminal or a host leaves files of its own.
        assert_eq!(start(&[("settings.json", "{}")]), Start::First);
        assert_eq!(look(None), Start::Quiet);
    }
    #[test]
    fn whoever_updates_gets_only_a_note() {
        for old in ["{}", r#"{"theme":2,"zoom":110}"#, r#"{"welcome":7}"#] {
            assert_eq!(start(&[(FILE, old)]), Start::Updated, "{old}");
        }
        assert_eq!(start(&[("desktop-keep.json", "{}")]), Start::Updated);
        for over in ["done", "told:", "told:mode"] {
            let text = format!(r#"{{"welcome":"{over}"}}"#);
            assert_eq!(start(&[(FILE, &text)]), Start::Quiet, "{over}");
        }
    }
    #[test]
    fn a_file_that_cannot_be_read_is_no_first_start() {
        for broken in ["", "{", "[]", "null", "{\"theme\":2,", "\u{0}\u{0}"] {
            assert_eq!(start(&[(FILE, broken)]), Start::Quiet, "{broken:?}");
        }
        // Not even a file.
        let home = home("welcome-held", &[]);
        fs::create_dir(home.0.join(FILE)).unwrap();
        assert_eq!(look(Some(&home.0)), Start::Quiet);
    }
    #[test]
    fn it_goes_on_where_the_window_was_closed() {
        assert_eq!(
            start(&[(FILE, r#"{"welcome":"at:mode"}"#)]),
            Start::On("mode".into())
        );
        assert_eq!(
            start(&[(FILE, r#"{"welcome":"later:mode"}"#)]),
            Start::Rests
        );
        for mark in [
            Mark::New,
            Mark::At("mode".into()),
            Mark::Later("agents".into()),
            Mark::Told(String::new()),
            Mark::Done,
        ] {
            assert_eq!(Mark::read(&mark.write()), mark);
        }
    }
}
