//! What the page has written into its console as a fault.
use super::wire::{clean, line};
use serde_json::Value;
use std::fmt::Write;

/// So many are kept. A page in a loop says the same for ever.
const KEPT: usize = 60;
const WORDS: usize = 700;

#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub words: String,
    /// The file and the line, as far as the page names them.
    pub place: String,
    pub times: u32,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Faults {
    pub list: Vec<Fault>,
    /// All of them, also those that are not kept.
    pub count: u32,
}
/// "/src/App.jsx:12"
fn place(url: &Value, row: &Value) -> String {
    let url = line(url.as_str().unwrap_or_default(), 300);
    let path = url.split_once("://").map_or(&*url, |(_, rest)| {
        rest.find('/').map_or("", |at| &rest[at..])
    });
    let path = path.split(['?', '#']).next().unwrap_or_default();
    match row.as_u64() {
        _ if path.is_empty() => String::new(),
        Some(row) => format!("{path}:{}", row + 1),
        None => path.into(),
    }
}
/// One thing that was given to console.error.
fn argument(v: &Value) -> String {
    let own = match &v["value"] {
        Value::String(words) => words.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    if !own.is_empty() {
        return own;
    }
    let parts = v["preview"]["properties"].as_array();
    let parts: Vec<_> = parts
        .into_iter()
        .flatten()
        .take(8)
        .map(|p| {
            let text = |key: &str| p[key].as_str().unwrap_or_default().to_owned();
            format!("{}: {}", text("name"), text("value"))
        })
        .collect();
    match parts.is_empty() {
        true => v["description"].as_str().unwrap_or_default().to_owned(),
        false => format!("{{{}}}", parts.join(", ")),
    }
}
impl Fault {
    fn new(words: &str, place: String) -> Option<Self> {
        let words = clean(words.trim(), WORDS);
        (!words.is_empty()).then_some(Self {
            words,
            place,
            times: 1,
        })
    }
    /// From `Runtime.consoleAPICalled`. Only what was meant as a fault.
    pub fn console(said: &Value) -> Option<Self> {
        if !matches!(said["type"].as_str(), Some("error" | "assert")) {
            return None;
        }
        let args = said["args"].as_array()?.iter().take(12).map(argument);
        let words: Vec<_> = args.collect();
        let frame = &said["stackTrace"]["callFrames"][0];
        // "%s" and its kind put the next words into the first.
        let mut words = words.into_iter();
        let mut first = words.next().unwrap_or_default();
        for sign in ["%s", "%o", "%O", "%d", "%i"] {
            while first.contains(sign) {
                let Some(next) = words.next() else { break };
                first = first.replacen(sign, &next, 1)
            }
        }
        let rest: Vec<_> = std::iter::once(first).chain(words).collect();
        Self::new(&rest.join(" "), place(&frame["url"], &frame["lineNumber"]))
    }
    /// From `Runtime.exceptionThrown`.
    pub fn thrown(said: &Value) -> Option<Self> {
        let all = &said["exceptionDetails"];
        let words = all["exception"]["description"].as_str();
        let value = all["exception"]["value"].as_str();
        let words = words.or(value).or(all["text"].as_str())?;
        let frame = &all["stackTrace"]["callFrames"][0];
        let own = place(&all["url"], &all["lineNumber"]);
        let own = match own.is_empty() {
            true => place(&frame["url"], &frame["lineNumber"]),
            false => own,
        };
        Self::new(words, own)
    }
    /// From `Log.entryAdded`: what the browser itself has found.
    pub fn log(said: &Value) -> Option<Self> {
        let entry = &said["entry"];
        let url = entry["url"].as_str().unwrap_or_default();
        if entry["level"] != "error" || url.ends_with("/favicon.ico") {
            return None;
        }
        Self::new(entry["text"].as_str()?, place(&entry["url"], &Value::Null))
    }
}
impl Faults {
    pub fn add(&mut self, fault: Fault) {
        self.count = self.count.saturating_add(1);
        let same = |old: &&mut Fault| old.words == fault.words && old.place == fault.place;
        if let Some(old) = self.list.iter_mut().find(same) {
            old.times = old.times.saturating_add(1)
        } else if self.list.len() < KEPT {
            self.list.push(fault)
        }
    }
    /// What was gathered since the last time.
    pub fn join(&mut self, new: Self) {
        self.count = self.count.saturating_add(new.count);
        for fault in new.list {
            let same = |old: &&mut Fault| old.words == fault.words && old.place == fault.place;
            if let Some(old) = self.list.iter_mut().find(same) {
                old.times = old.times.saturating_add(fault.times)
            } else if self.list.len() < KEPT {
                self.list.push(fault)
            }
        }
    }
    /// For an assistant.
    pub fn told(&self, page: &str) -> String {
        let mut out = format!("Sayfa: {}\n", line(page, 300));
        for fault in &self.list {
            let _ = write!(out, "\n- {}", fault.words.replace('\n', "\n  "));
            if !fault.place.is_empty() {
                let _ = write!(out, "\n  Yeri: {}", fault.place);
            }
            if fault.times > 1 {
                let _ = write!(out, "\n  {} kez", fault.times);
            }
        }
        clean(&out, 24_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_the_console_says_becomes_words() {
        let said = json!({"type": "error", "args": [
            {"type": "string", "value": "Kırık %s:"}, {"type": "string", "value": "sepet"},
            {"type": "object", "description": "Object",
             "preview": {"properties": [{"name": "a", "value": "1"}]}},
            {"type": "number", "value": 5}],
            "stackTrace": {"callFrames": [{"url": "http://localhost:5173/src/a.js?t=1", "lineNumber": 6}]}});
        let fault = Fault::console(&said).unwrap();
        assert_eq!(fault.words, "Kırık sepet: {a: 1} 5");
        assert_eq!(fault.place, "/src/a.js:7");
        for kind in ["log", "warning", "debug"] {
            let mut other = said.clone();
            other["type"] = kind.into();
            assert_eq!(Fault::console(&other), None);
        }
    }

    #[test]
    fn exceptions_and_failed_loads_count() {
        let said = json!({"exceptionDetails": {"text": "Uncaught", "url": "http://localhost/a.js",
            "lineNumber": 0, "exception": {"description": "TypeError: x is null\n    at f"}}});
        let fault = Fault::thrown(&said).unwrap();
        assert_eq!(
            (&*fault.words, &*fault.place),
            ("TypeError: x is null\n    at f", "/a.js:1")
        );
        let load =
            |url: &str| json!({"entry": {"level": "error", "text": "Failed (404)", "url": url}});
        assert_eq!(
            Fault::log(&load("http://localhost/a.png")).unwrap().place,
            "/a.png"
        );
        assert_eq!(Fault::log(&load("http://localhost/favicon.ico")), None);
    }

    #[test]
    fn the_same_is_counted_and_the_list_ends() {
        let mut all = Faults::default();
        let fault = |words: &str| Fault::new(words, "/a.js:1".into()).unwrap();
        all.add(fault("bir"));
        all.add(fault("bir"));
        assert_eq!((all.list.len(), all.count, all.list[0].times), (1, 2, 2));
        let told = all.told("http://localhost/");
        assert_eq!(
            told,
            "Sayfa: http://localhost/\n\n- bir\n  Yeri: /a.js:1\n  2 kez"
        );
        (0..500).for_each(|n| all.add(fault(&n.to_string())));
        assert_eq!((all.list.len(), all.count), (KEPT, 502));
        assert!(Fault::new(" \u{202e}\n", String::new()).is_none());
        let mut both = Faults::default();
        both.add(fault("bir"));
        both.join(all.clone());
        both.join(all);
        assert_eq!(
            (both.list.len(), both.count, both.list[0].times),
            (KEPT, 1005, 5)
        );
    }
}
