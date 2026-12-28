//! What an agent says about a tool call, for the local window. The protocol leaves
//! rawInput and rawOutput open: the fields of the known agents are tried first,
//! and everything else is shown as it came.
use super::*;
use crate::stream::detail::{PACE, Tail, call, input, json};

/// The names that the known agents have for a command line.
pub(crate) const COMMAND: [&str; 5] = [
    "command",
    "cmd",
    "CommandLine",
    "command_line",
    "commandLine",
];
const SEARCH: [&str; 4] = ["pattern", "Pattern", "query", "Query"];
const ADDRESS: [&str; 3] = ["url", "Url", "URL"];
const PATHS: [&str; 11] = [
    "path",
    "filePath",
    "file_path",
    "absolute_path",
    "AbsolutePath",
    "TargetFile",
    "target_file",
    "Path",
    "File",
    "DirectoryPath",
    "notebook_path",
];
const OUTPUT: [&str; 4] = [
    "combinedOutput",
    "combined_output",
    "formatted_output",
    "output",
];
const RESULT: [&str; 4] = ["content", "message", "error", "result"];

/// Steps whose new output has not been sent to the window yet.
#[derive(Default)]
pub(super) struct Live {
    fresh: Vec<String>,
    sent: Option<Instant>,
}

fn first<'v>(raw: &'v Value<'v>, keys: &[&str]) -> &'v str {
    let texts = keys.iter().map(|k| raw[*k].text());
    texts
        .into_iter()
        .find(|s| !s.trim().is_empty())
        .unwrap_or("")
}
/// Words as one line that a shell would split the same way.
fn line(words: &[Value<'_>]) -> String {
    let quoted = words.iter().map(|w| {
        let w = w.text();
        let plain = |c: char| c.is_alphanumeric() || "-_./=:,+@%".contains(c);
        if !w.is_empty() && w.chars().all(plain) {
            w.to_owned()
        } else {
            format!("'{}'", w.replace('\'', r"'\''"))
        }
    });
    quoted.collect::<Vec<_>>().join(" ")
}
fn command(raw: &Value<'_>) -> String {
    let program = first(raw, &["executable"]);
    match raw["command"].items() {
        [] if program.is_empty() => first(raw, &COMMAND).to_owned(),
        [] => format!("{program} {}", line(raw["args"].items())),
        words => line(words),
    }
}
/// Takes over what the update says. True when that is more than new output.
pub(super) fn fill(t: &mut Tool, u: &Value<'_>) -> bool {
    let asked = asked(t, u);
    let changed = !asked.is_empty() && asked != t.input;
    if changed {
        t.input = asked
    }
    let returned = returned(u);
    if !returned.is_empty() {
        t.output = returned
    } else if t.output.is_empty() && !silent(&u["rawOutput"]) {
        // Only without any text: a last word like {"n":1} replaces nothing.
        t.output = json(&u["rawOutput"])
    }
    let before = t.exit;
    t.exit = exit(u).or(before);
    changed || t.exit != before
}
/// Empty when the update says nothing about it.
fn asked(t: &Tool, u: &Value<'_>) -> String {
    let raw = &u["rawInput"];
    let known = match t.kind.as_str() {
        "execute" => command(raw),
        "read" | "read_file" | "search" | "fetch" | "edit" | "write" | "delete" => {
            let lines = [&SEARCH[..], &ADDRESS, &PATHS].map(|keys| first(raw, keys));
            let lines = lines.into_iter().filter(|l| !l.is_empty());
            lines.collect::<Vec<_>>().join("\n")
        }
        // A path or a query says too little when nobody knows what the tool does.
        _ => String::new(),
    };
    let known = input(&known);
    if !known.is_empty() {
        return known;
    }
    match raw {
        Value::Null => {}
        Value::Object(o) if o.is_empty() => {}
        Value::String(s) => return input(s),
        raw => return call("", &t.name, raw),
    }
    let place = |l: &Value<'_>| match l["line"].number::<u64>() {
        Some(n) => format!("{}:{n}", l["path"].text()),
        None => l["path"].text().to_owned(),
    };
    let places = u["locations"].items().iter().map(place);
    input(&places.collect::<Vec<_>>().join("\n"))
}
/// The whole output so far: a newer update replaces an older one.
fn returned(u: &Value<'_>) -> String {
    let mut out = Tail::default();
    out.blocks(u["content"].items());
    let raw = &u["rawOutput"];
    if out.is_empty() {
        out.part(raw.text());
        out.part(first(raw, &OUTPUT))
    }
    if out.is_empty() {
        out.part(raw["stdout"].text());
        out.part(raw["stderr"].text())
    }
    if out.is_empty() {
        out.part(first(raw, &RESULT));
        out.part(raw["error"]["message"].text());
        out.blocks(raw["content"].items())
    }
    out.text()
}
/// True when nothing but the exit code is said, like by a command that printed
/// nothing. Empty fields would only be noise.
fn silent(raw: &Value<'_>) -> bool {
    let Value::Object(fields) = raw else {
        return true;
    };
    fields.iter().all(|(k, v)| match v {
        Value::Null | Value::Bool(false) => true,
        Value::String(s) => s.trim().is_empty(),
        _ => matches!(&**k, "exitCode" | "exit_code" | "metadata"),
    })
}
fn exit(u: &Value<'_>) -> Option<i64> {
    let raw = &u["rawOutput"];
    let codes = [
        &raw["exitCode"],
        &raw["exit_code"],
        &raw["metadata"]["exit"],
    ];
    codes.into_iter().find_map(|c| c.number())
}

impl Client {
    /// Sends a step to the window. A running command can report every line it
    /// prints with everything before it, so output alone waits for its turn.
    pub(super) fn show(&mut self, id: &str, only_output: bool, out: &mut dyn Sink) {
        let Some(t) = self.tools.get(id) else {
            return;
        };
        let waiting = self.live.fresh.iter().position(|x| x == id);
        if only_output {
            if waiting.is_none() {
                self.live.fresh.push(id.into())
            }
            return;
        }
        if let Some(i) = waiting {
            self.live.fresh.swap_remove(i);
        }
        out.event(Event::Tool(t.clone()))
    }
    /// Sends the outputs that are due, or all of them at the end of a turn.
    pub(super) fn flush(&mut self, all: bool, out: &mut dyn Sink) {
        if self.live.fresh.is_empty()
            || (!all && self.live.sent.is_some_and(|at| at.elapsed() < PACE))
        {
            return;
        }
        self.live.sent = Some(Instant::now());
        for id in std::mem::take(&mut self.live.fresh) {
            if let Some(t) = self.tools.get(&id) {
                out.event(Event::Tool(Tool {
                    id,
                    kind: t.kind.clone(),
                    status: t.status.clone(),
                    output: t.output.clone(),
                    ..Default::default()
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn known_fields_say_what_was_asked() {
        for (kind, update, shown) in [
            (
                "execute",
                r#"{"rawInput":{"command":"ls 'ı ş'","description":"-"}}"#,
                "ls 'ı ş'",
            ),
            ("execute", r#"{"rawInput":{"CommandLine":"dir"}}"#, "dir"),
            (
                "execute",
                r#"{"rawInput":{"command":["rm","-rf","a b","it's",""]}}"#,
                r"rm -rf 'a b' 'it'\''s' ''",
            ),
            (
                "execute",
                r#"{"rawInput":{"executable":"git","args":["log","-1"]}}"#,
                "git log -1",
            ),
            (
                "read",
                r#"{"rawInput":{"filePath":"/x/ş"},"locations":[{"path":"/y"}]}"#,
                "/x/ş",
            ),
            (
                "read",
                r#"{"rawInput":{"pattern":"*.rs","path":"src"}}"#,
                "*.rs\nsrc",
            ),
            (
                "search",
                r#"{"rawInput":{"Query":"ara","DirectoryPath":"src"}}"#,
                "ara\nsrc",
            ),
            (
                "fetch",
                r#"{"rawInput":{"url":"https://a.b","format":"text"}}"#,
                "https://a.b",
            ),
            (
                "edit",
                r#"{"locations":[{"path":"/a","line":3},{"path":"/b"}]}"#,
                "/a:3\n/b",
            ),
            ("other", r#"{"rawInput":{"q":1}}"#, "Adım\n{\"q\":1}"),
            // What an unknown tool does with a path or a query only it knows, and
            // a move is not told without its target.
            (
                "other",
                r#"{"rawInput":{"query":"ara","force":true}}"#,
                "Adım\n{\"query\":\"ara\",\"force\":true}",
            ),
            (
                "",
                r#"{"rawInput":{"path":"/x","content":"y"}}"#,
                "Adım\n{\"path\":\"/x\",\"content\":\"y\"}",
            ),
            (
                "move",
                r#"{"rawInput":{"path":"/x","to":"/y"}}"#,
                "Adım\n{\"path\":\"/x\",\"to\":\"/y\"}",
            ),
            ("delete", r#"{"rawInput":{"path":"/x"}}"#, "/x"),
            (
                "execute",
                r#"{"rawInput":{"script":"x"}}"#,
                "Adım\n{\"script\":\"x\"}",
            ),
            ("think", r#"{"rawInput":"Düşün"}"#, "Düşün"),
            ("execute", r#"{"rawInput":{}}"#, ""),
            ("read", r#"{"status":"completed"}"#, ""),
        ] {
            let t = Tool {
                kind: kind.into(),
                name: "Adım".into(),
                ..Default::default()
            };
            assert_eq!(
                asked(&t, &parse(update.as_bytes()).unwrap()),
                shown,
                "{update}"
            );
        }
    }

    #[test]
    fn the_result_is_found_wherever_an_agent_puts_it() {
        for (update, shown, code) in [
            (
                r#"{"content":[{"type":"content","content":{"type":"text","text":"Bir"}},{"type":"diff","path":"a","newText":"x"}],"rawOutput":{"output":"İki"}}"#,
                "Bir",
                None,
            ),
            (r#"{"rawOutput":"düz metin"}"#, "düz metin", None),
            (
                r#"{"rawOutput":{"combinedOutput":"hata\n","exitCode":2}}"#,
                "hata",
                Some(2),
            ),
            (
                r#"{"rawOutput":{"output":"","stdout":"a","stderr":"b","exit_code":0}}"#,
                "a\nb",
                Some(0),
            ),
            (
                r#"{"rawOutput":{"output":"x","metadata":{"exit":1}}}"#,
                "x",
                Some(1),
            ),
            (r#"{"rawOutput":{"error":{"message":"Yok"}}}"#, "Yok", None),
            (
                r#"{"rawOutput":{"content":[{"type":"text","text":"Blok"}]}}"#,
                "Blok",
                None,
            ),
            (r#"{"rawOutput":{}}"#, "", None),
            (r#"{"status":"completed"}"#, "", None),
        ] {
            let u = parse(update.as_bytes()).unwrap();
            assert_eq!((returned(&u).as_str(), exit(&u)), (shown, code), "{update}");
        }
    }

    #[test]
    fn a_later_update_never_replaces_text_with_bare_data() {
        let mut t = Tool {
            kind: "execute".into(),
            ..Default::default()
        };
        for (update, changed, output) in [
            (
                r#"{"rawInput":{"command":"ls"},"rawOutput":{"n":3}}"#,
                true,
                r#"{"n":3}"#,
            ),
            (
                r#"{"rawInput":{"command":"ls"},"rawOutput":{"output":"a"}}"#,
                false,
                "a",
            ),
            (r#"{"rawOutput":{"exitCode":1}}"#, true, "a"),
            (r#"{"status":"failed"}"#, false, "a"),
        ] {
            let u = parse(update.as_bytes()).unwrap();
            assert_eq!(fill(&mut t, &u), changed, "{update}");
            assert_eq!((t.input.as_str(), t.output.as_str()), ("ls", output));
        }
        assert_eq!(t.exit, Some(1));
    }

    #[test]
    fn a_silent_command_shows_no_data_as_its_output() {
        let output = |raw: &str| {
            let mut t = Tool::default();
            let update = format!(r#"{{"rawOutput":{raw}}}"#);
            assert!(fill(&mut t, &parse(update.as_bytes()).unwrap()), "{raw}");
            assert_eq!(t.exit, Some(0));
            t.output
        };
        for raw in [
            r#"{"exitCode":0}"#,
            r#"{"exitCode":0,"stdout":"","stderr":"\n","signal":null,"timedOut":false}"#,
            r#"{"output":"","metadata":{"exit":0,"truncated":false}}"#,
        ] {
            assert_eq!(output(raw), "", "{raw}");
        }
        // Anything else it says is not dropped.
        for raw in [
            r#"{"exitCode":0,"files":3}"#,
            r#"{"exitCode":0,"stdout":"","signal":"SIGKILL"}"#,
        ] {
            assert_eq!(output(raw), raw);
        }
    }
}
