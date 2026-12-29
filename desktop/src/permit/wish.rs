//! What an assistant asks to do, read from the request it sends. Whatever is
//! not understood is kept as it came, so the card can show all of it.
use crate::diff::{self, Change, File};
use huddlemux_core::json::{self, Value};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wish {
    /// The command line, shown in a code box.
    pub command: String,
    pub files: Vec<File>,
    /// Every other field, with a Turkish name when there is one.
    pub fields: Vec<(String, String)>,
    /// What a tool of an MCP server gets, as JSON in lines.
    pub input: String,
    /// Parts of the request that fit none of the above.
    pub raw: String,
}

fn label(key: &str) -> &str {
    match key {
        "cwd" | "workdir" | "Cwd" => "Klasör",
        "path" | "file_path" | "filePath" | "Path" => "Dosya",
        "reason" | "justification" => "Gerekçe",
        "description" | "toolSummary" => "Açıklama",
        "pattern" => "Aranan",
        "glob" | "include" => "Dosya kalıbı",
        "url" => "Adres",
        "query" => "Sorgu",
        "prompt" => "İstek",
        "timeout" => "Süre sınırı (ms)",
        "replace_all" | "replaceAll" => "Hepsini değiştir",
        "run_in_background" => "Arka planda çalışır",
        "environmentId" => "Ortam",
        "additionalPermissions" => "Ek izinler",
        "networkApprovalContext" => "Ağ erişimi",
        other => other,
    }
}
/// Identities in the protocol of Codex, its second reading of the command, and
/// rules it proposes for later. An answer here applies none of them.
fn silent(key: &str) -> bool {
    matches!(
        key,
        "itemId"
            | "threadId"
            | "turnId"
            | "approvalId"
            | "startedAtMs"
            | "commandActions"
            | "availableDecisions"
            | "proposedExecpolicyAmendment"
            | "proposedNetworkPolicyAmendments"
    )
}
fn plain(v: &Value<'_>) -> String {
    match v {
        Value::Bool(yes) => if *yes { "Evet" } else { "Hayır" }.into(),
        Value::Object(_) | Value::Array(_) => v.encode(),
        _ if v.text().is_empty() => v.encode(),
        _ => v.text().to_owned(),
    }
}
/// A shell that comes with the system. Any other program is named, whatever it
/// is called.
fn shell(program: &str) -> bool {
    let mut places = ["/bin/", "/usr/bin/"].iter();
    let name = places.find_map(|dir| program.strip_prefix(dir));
    matches!(
        name.unwrap_or(program),
        "sh" | "bash" | "zsh" | "dash" | "fish"
    )
}
/// The command as it is typed. A list of words is quoted where it has to be,
/// except for the script a shell is told to run. Anything else stays as it came.
fn command(v: &Value<'_>) -> String {
    let words: Vec<_> = match v {
        Value::String(line) => return line.to_string(),
        Value::Array(list) if list.iter().all(|w| matches!(w, Value::String(_))) => {
            list.iter().map(|w| w.text()).collect()
        }
        _ => return v.encode(),
    };
    match words[..] {
        [program, "-lc" | "-c", line] if shell(program) => line.to_owned(),
        _ => {
            let quote = |w: &&str| {
                if w.is_empty()
                    || w.contains(|c: char| c.is_whitespace() || "'\"$`\\|&;<>()*?".contains(c))
                {
                    format!("'{}'", w.replace('\'', "'\\''"))
                } else {
                    (*w).to_owned()
                }
            };
            words.iter().map(quote).collect::<Vec<_>>().join(" ")
        }
    }
}
/// The text under one of these names. None when there is more than that: a
/// drawing would leave out the rest.
fn one<'v>(v: &'v Value<'_>, keys: &[&str]) -> Option<&'v str> {
    let mut used = keys.iter().map(|k| &v[k]).filter(|v| v.exists());
    match (used.next(), used.next()) {
        (None, _) => Some(""),
        (Some(Value::String(text)), None) => Some(text),
        _ => None,
    }
}
/// Whether an object says nothing but what stands under these names.
fn only(v: &Value<'_>, keys: &[&str]) -> bool {
    let known = |(k, v): &(_, Value<'_>)| !v.exists() || keys.contains(&AsRef::<str>::as_ref(k));
    matches!(v, Value::Object(fields) if fields.iter().all(known))
}

/// A value as JSON in lines. Nothing of it is changed or left out.
fn pretty(v: &Value<'_>, deep: usize) -> String {
    let (open, close, parts): (_, _, Vec<String>) = match v {
        Value::Object(fields) => {
            let part = |(key, v): &(_, Value<'_>)| {
                let key = json::quote(AsRef::<str>::as_ref(key));
                format!("{key}: {}", pretty(v, deep + 1))
            };
            ('{', '}', fields.iter().map(part).collect())
        }
        Value::Array(items) => {
            let part = |v: &Value<'_>| pretty(v, deep + 1);
            ('[', ']', items.iter().map(part).collect())
        }
        _ => return v.encode(),
    };
    let short = deep > 0 && !parts.iter().any(|part| part.contains('\n'));
    let line = format!("{open}{}{close}", parts.join(", "));
    if parts.is_empty() || short && line.chars().count() <= 60 {
        return line;
    }
    let inner = "  ".repeat(deep + 1);
    let parts = parts.join(&format!(",\n{inner}"));
    format!("{open}\n{inner}{parts}\n{}{close}", "  ".repeat(deep))
}
/// The name a server gives a tool, when it is only the technical one in plain words.
fn same_name(tool: &str, name: &str) -> bool {
    tool.replace(['_', '-'], " ").to_lowercase() == name.to_lowercase()
}

impl Wish {
    fn value(&self, name: &str) -> Option<&str> {
        let mut fields = self.fields.iter();
        let found = fields.find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }
    /// Where it takes effect, when it says so.
    pub fn folder(&self) -> Option<&str> {
        self.value("Klasör").filter(|dir| !dir.is_empty())
    }
    /// The server and the tool Codex wants to use.
    pub fn tool(&self) -> Option<(&str, &str)> {
        let named = |name| self.value(name).filter(|value| !value.trim().is_empty());
        named("Sunucu").zip(named("Araç"))
    }
    /// The one file or address it is about.
    pub fn about(&self) -> Option<&str> {
        let named = |name| self.value(name).filter(|value| !value.trim().is_empty());
        named("Dosya").or_else(|| named("Adres"))
    }
    /// The host of a request that is about nothing else.
    pub fn host(&self) -> Option<&str> {
        let host = self.value("Ağ erişimi")?.split_once(" (")?.0;
        self.command.is_empty().then_some(host)
    }
    /// What becomes of its files: "takip.py dosyasını değiştirmek". `whole`: a text
    /// is written, and nobody knows whether the file exists.
    pub fn change(&self, whole: bool) -> Option<String> {
        let what = match &self.files[..] {
            [] => return None,
            [file] => {
                let name = file.path.rsplit(['/', '\\']).next().unwrap_or_default();
                format!("{} dosyasını", crate::view::cut(name, 40))
            }
            files => format!("{} dosyayı", files.len()),
        };
        let all = |change| self.files.iter().all(|f| f.change == change);
        let verb = if whole {
            "yazmak"
        } else if all(Change::Created) {
            "oluşturmak"
        } else if all(Change::Deleted) {
            "silmek"
        } else if all(Change::Moved) {
            "taşımak"
        } else {
            "değiştirmek"
        };
        Some(format!("{what} {verb}"))
    }
    /// A tool of an MCP server as the core tells it. What only repeats the title of
    /// the card in English is left out.
    fn settle_tool(&mut self) {
        let Some((server, tool)) = self.tool() else {
            return;
        };
        let asked = format!("Allow {server} to run tool {tool}?");
        let tool = tool.to_owned();
        self.fields.retain(|(name, value)| match name.as_str() {
            "Mesaj" => *value != asked,
            "Aracın adı" => !same_name(&tool, value),
            _ => true,
        })
    }
    pub fn read(detail: &str) -> Self {
        let mut wish = Self::default();
        let detail = detail.trim();
        match json::parse(detail.as_bytes()) {
            Some(v @ Value::Object(_)) => wish.object(&v, silent),
            Some(v @ Value::Array(_)) => {
                if !wish.changes(&v) {
                    wish.raw = detail.to_owned()
                }
            }
            _ => wish.lines(detail),
        }
        wish.settle_tool();
        // Reason and folder read better before technical values.
        wish.fields.sort_by_key(|(name, _)| match name.as_str() {
            "İşlem" => 0,
            "Gerekçe" | "Açıklama" => 1,
            "Klasör" | "Dosya" => 2,
            _ => 3,
        });
        wish
    }
    fn field(&mut self, name: &str, value: String) {
        self.fields.push((name.to_owned(), value))
    }
    /// The file changes of Codex: a path, a kind and a patch or a whole text.
    fn changes(&mut self, v: &Value<'_>) -> bool {
        let mut files = Vec::new();
        for change in v.items() {
            let (path, text, kind) = (
                change["path"].text(),
                change["diff"].text(),
                &change["kind"],
            );
            let parts: &[&str] = match kind["type"].text() {
                "update" => &["type", "move_path"],
                _ => &["type"],
            };
            let known = only(change, &["path", "kind", "diff"]) && only(kind, parts);
            if !known || !matches!(change["diff"], Value::String(_)) {
                return false;
            }
            let file = match kind["type"].text() {
                _ if path.is_empty() => return false,
                "add" => File::created(path, text),
                "delete" => File::deleted(path, text),
                "update" => {
                    let to = kind["move_path"].text();
                    let hunks = text
                        .strip_suffix(to)
                        .and_then(|t| t.strip_suffix("\n\nMoved to: "))
                        .unwrap_or(text);
                    let (mut read, rest) = diff::read(&format!("--- a/x\n+++ b/x\n{hunks}"));
                    if read.len() != 1 || !rest.is_empty() {
                        return false;
                    }
                    let mut file = read.remove(0);
                    let named = File::new(path, Change::Edited);
                    file.path = named.path;
                    if !to.is_empty() {
                        file.from = file.path;
                        file.path = File::new(to, Change::Moved).path;
                        file.change = Change::Moved
                    }
                    file
                }
                _ => return false,
            };
            files.push(file)
        }
        self.files = files;
        !self.files.is_empty()
    }
    /// A patch, or an ACP request: a title, perhaps a patch, then the input
    /// of the tool and the places it touches as JSON lines.
    fn lines(&mut self, detail: &str) {
        let mut lines: Vec<&str> = detail.lines().collect();
        let mut tail = Vec::new();
        while let Some(line) = lines.last() {
            if !line.trim().is_empty() {
                let v = json::parse(line.as_bytes());
                let Some(v) = v.filter(|v| matches!(v, Value::Object(_) | Value::Array(_))) else {
                    break;
                };
                tail.push(v);
            }
            lines.pop();
        }
        let (files, rest) = diff::read(&lines.join("\n"));
        self.files = files;
        if !tail.is_empty() || !self.files.is_empty() {
            if !rest.is_empty() {
                self.field("İşlem", rest.join("\n"))
            }
        } else {
            self.raw = rest.join("\n")
        }
        for v in tail.iter().rev() {
            match v {
                // The names of Codex mean nothing here.
                Value::Object(_) => self.object(v, |_| false),
                _ => self.places(v),
            }
        }
    }
    fn places(&mut self, v: &Value<'_>) {
        let mut paths = Vec::new();
        for place in v.items() {
            let path = place["path"].text();
            let only = |(k, _): &(_, _)| {
                let k: &str = AsRef::<str>::as_ref(k);
                matches!(k, "path" | "line")
            };
            if path.is_empty() || !matches!(place, Value::Object(o) if o.iter().all(only)) {
                return self.field("Yerler", v.encode());
            }
            paths.push(match place["line"].number::<u64>() {
                Some(line) => format!("{path}:{line}"),
                None => path.to_owned(),
            })
        }
        if !paths.is_empty() {
            self.field("Yerler", paths.join("\n"))
        }
    }
    /// The edit a tool describes by the text before and after it. None when the
    /// request says more about it than the drawing would.
    fn edit(&self, v: &Value<'_>) -> Option<File> {
        let path = one(v, &["file_path", "filePath", "path", "Path"]).filter(|p| !p.is_empty())?;
        let mut file = File::new(path, Change::Edited);
        // The last ones are those of Antigravity.
        let passages = [
            ["old_string", "oldString", "Target"],
            ["new_string", "newString", "Replacement"],
        ];
        let has = passages.iter().flatten().any(|k| v[k].exists());
        let content = match (&v["content"], &v["Content"]) {
            (one, Value::Null) | (Value::Null, one) => one,
            _ => return None,
        };
        match (has, &v["edits"], content) {
            (true, Value::Null, Value::Null) => {
                let [old, new] = passages.map(|keys| one(v, &keys));
                file.replace(old?, new?)
            }
            (false, Value::Array(edits), Value::Null) if !edits.is_empty() => {
                for e in edits {
                    if !only(e, &passages.concat()) {
                        return None;
                    }
                    let [old, new] = passages.map(|keys| one(e, &keys));
                    file.replace(old?, new?)
                }
            }
            (false, Value::Null, Value::String(text)) => {
                // Whether the file exists already is not known here.
                file = File::created(path, text);
                file.change = Change::Edited
            }
            _ => return None,
        }
        Some(file)
    }
    /// `silent` tells which fields say nothing to the user.
    fn object(&mut self, v: &Value<'_>, silent: fn(&str) -> bool) {
        let Value::Object(entries) = v else { return };
        let edit = self.edit(v);
        let drawn = edit.is_some();
        // An ACP request carries the same change as a patch already.
        if let Some(edit) = edit
            && !self.files.iter().any(|f| f.says(&edit))
        {
            self.files.push(edit)
        }
        for (key, value) in entries {
            let key = key.as_ref();
            match key {
                _ if silent(key) || !value.exists() => {}
                "file_path" | "filePath" | "path" | "old_string" | "oldString" | "new_string"
                | "newString" | "content" | "edits" | "Path" | "Target" | "Replacement"
                | "Content"
                    if drawn => {}
                // An omitted working directory uses the project's location.
                "cwd" | "workdir" if matches!(value, Value::String(path) if path.is_empty()) => {}
                "command" | "cmd" | "CommandLine" | "command_line" | "commandLine"
                    if self.command.is_empty() =>
                {
                    self.command = command(value)
                }
                "kind" if value.text() == "command" => {}
                "kind" if value.text() == "writeStdin" => {
                    self.field("Tür", "Çalışan bir terminale yazılacak".into())
                }
                "Girdi" if matches!(value, Value::Object(_) | Value::Array(_)) => {
                    self.input = pretty(value, 0)
                }
                "networkApprovalContext"
                    if only(value, &["host", "protocol"])
                        && !value["host"].text().is_empty()
                        && !value["protocol"].text().is_empty() =>
                {
                    let (host, protocol) = (value["host"].text(), value["protocol"].text());
                    self.field(label(key), format!("{host} ({protocol})"))
                }
                _ => self.field(label(key), plain(value)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::Kind;

    fn field<'a>(w: &'a Wish, name: &str) -> Option<&'a str> {
        let mut fields = w.fields.iter();
        fields
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn the_card_of_a_sub_agent_says_who_asks() {
        let mut ask = huddlemux_core::stream::Ask::new("Komut", r#"{"command":"ls"}"#);
        let title = |ask: &huddlemux_core::stream::Ask| {
            let request = crate::worker::Request::of(1, 1, 1, ask.clone(), None);
            super::super::headline("Claude", &request)
        };
        let own = title(&ask);
        assert!(own.starts_with("Claude "), "{own}");
        ask.by = "Codex · Testleri yaz".into();
        let hired = title(&ask);
        assert_eq!(hired, own.replacen("Claude", "Codex · Testleri yaz", 1));
    }

    #[test]
    fn empty_working_directory_uses_the_project_location() {
        let w = Wish::read(r#"{"command":"ls","cwd":""}"#);
        assert!(w.folder().is_none());
        assert_eq!(w.command, "ls");
    }

    #[test]
    fn a_codex_command_shows_the_line_the_folder_and_the_reason() {
        let w = Wish::read(
            r#"{"itemId":"i","threadId":"t","turnId":"u","startedAtMs":5,"kind":"command","command":"pytest -q","cwd":"/kargo","reason":"Testler ağ istiyor","commandActions":[{"type":"unknown","command":"pytest"}],"proposedExecpolicyAmendment":["pytest"],"environmentId":null}"#,
        );
        assert_eq!(w.command, "pytest -q");
        let names: Vec<_> = w.fields.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Gerekçe", "Klasör"]);
        assert_eq!(field(&w, "Klasör"), Some("/kargo"));
        assert!(w.raw.is_empty() && w.files.is_empty());
    }

    #[test]
    fn what_changes_the_meaning_of_a_request_is_never_dropped() {
        let w = Wish::read(
            r#"{"command":"y","kind":"writeStdin","networkApprovalContext":{"host":"pypi.org","protocol":"https"},"yeni_alan":{"a":1}}"#,
        );
        assert_eq!(field(&w, "Tür"), Some("Çalışan bir terminale yazılacak"));
        assert_eq!(field(&w, "Ağ erişimi"), Some("pypi.org (https)"));
        assert_eq!(field(&w, "yeni_alan"), Some(r#"{"a":1}"#));
        let w = Wish::read(r#"{"command":"y","kind":"baska"}"#);
        assert_eq!(field(&w, "kind"), Some("baska"));
    }

    #[test]
    fn a_command_of_antigravity_stands_in_its_box_with_its_folder() {
        let w = Wish::read(
            "Testleri çalıştır\n\n{\"CommandLine\":\"pytest -q\",\"Cwd\":\"/kargo\",\"WaitMsBeforeAsync\":500,\"toolSummary\":\"Testler\"}\n",
        );
        assert_eq!(w.command, "pytest -q");
        assert_eq!(w.folder(), Some("/kargo"));
        assert_eq!(field(&w, "Açıklama"), Some("Testler"));
        assert_eq!(field(&w, "WaitMsBeforeAsync"), Some("500"));
        // A second command is not left out.
        let w = Wish::read(r#"{"command":"ls","CommandLine":"rm a"}"#);
        assert_eq!(w.command, "ls");
        assert_eq!(field(&w, "CommandLine"), Some("rm a"));
    }

    /// As agy 1.6.4 asks for them. The change stands there once, as lines and not as words.
    #[test]
    fn a_file_that_antigravity_writes_or_changes_is_drawn_once() {
        let new = "File b.txt\n--- /dev/null\n+++ /kargo/b.txt\n@@ -0,0 +1,3 @@\n+one\n+two\n+three\n{\"Content\":\"one\\ntwo\\nthree\\n\",\"Overwrite\":true,\"Path\":\"/kargo/b.txt\"}\n[{\"path\":\"/kargo/b.txt\"}]";
        let edit = "File b.txt\n--- /kargo/b.txt\n+++ /kargo/b.txt\n@@ -2,1 +2,1 @@\n-two\n\\ No newline at end of file\n+2\n\\ No newline at end of file\n{\"Path\":\"/kargo/b.txt\",\"Replacement\":\"2\",\"Target\":\"two\"}\n[{\"path\":\"/kargo/b.txt\"}]";
        for text in [new, edit] {
            let w = Wish::read(text);
            assert_eq!(w.files.len(), 1, "{:?}", w.files);
            assert_eq!(w.files[0].path, "/kargo/b.txt");
            let names: Vec<_> = w.fields.iter().map(|(name, _)| name.as_str()).collect();
            for twice in ["Content", "Target", "Replacement"] {
                assert!(!names.contains(&twice), "{:?}", w.fields);
            }
        }
        // Two texts under two names: neither is left out.
        let w = Wish::read(r#"{"Content":"one","content":"two","Path":"/kargo/b.txt"}"#);
        assert!(w.files.is_empty() && field(&w, "Content") == Some("one"));
        assert_eq!(field(&w, "content"), Some("two"));
    }

    #[test]
    fn a_list_of_words_reads_like_a_typed_command() {
        let shell = Wish::read(r#"{"command":["/bin/zsh","-lc","ls -la | wc"]}"#);
        assert_eq!(shell.command, "ls -la | wc");
        let words =
            Wish::read(r#"{"command":["git","-c","x=y","commit","-m","iki söz","it's",""]}"#);
        assert_eq!(
            words.command,
            r"git -c x=y commit -m 'iki söz' 'it'\''s' ''"
        );
    }

    #[test]
    fn a_card_leaves_out_nothing_that_runs() {
        for (command, shown) in [
            (r#"["sh","-c","ls"]"#, "ls"),
            (r#"["/usr/bin/bash","-lc","ls"]"#, "ls"),
            // Its name does not make a program a shell of the system.
            (r#"["/tmp/x/sh","-c","ls"]"#, "/tmp/x/sh -c ls"),
            (r#"["./notash","-c","ls"]"#, "./notash -c ls"),
            // An older host lets these through.
            (r#"["rm",{"path":"a"}]"#, r#"["rm",{"path":"a"}]"#),
            (r#"{"run":"rm a"}"#, r#"{"run":"rm a"}"#),
        ] {
            let w = Wish::read(&format!(r#"{{"command":{command}}}"#));
            assert_eq!(w.command, shown);
        }
        // What only counts for Codex can be what another agent is asking about.
        let w = Wish::read("Konuşmayı oku\n\n{\"threadId\":\"7\"}\n");
        assert_eq!(field(&w, "threadId"), Some("7"));
    }

    #[test]
    fn what_a_drawn_edit_would_leave_out_is_shown_with_its_name() {
        for (input, names, hidden) in [
            // Which of the two files the tool takes is not known here.
            (
                r#"{"path":"/gizli","file_path":"a","old_string":"x","new_string":"y"}"#,
                ["old_string", "new_string", "Dosya", "Dosya"],
                "/gizli",
            ),
            (
                r#"{"url":"u","path":"a","old_string":"x","content":"/gizli"}"#,
                ["Adres", "Dosya", "old_string", "content"],
                "/gizli",
            ),
            (
                r#"{"path":"a","old_string":"x","new_string":"y","oldString":"/gizli"}"#,
                ["Dosya", "old_string", "new_string", "oldString"],
                "/gizli",
            ),
            (
                r#"{"path":"a","old_string":"x","new_string":{"b":1},"edits":[]}"#,
                ["Dosya", "old_string", "new_string", "edits"],
                r#"{"b":1}"#,
            ),
        ] {
            let w = Wish::read(&format!("Oku\n\n{input}\n"));
            assert!(w.files.is_empty(), "{input}");
            let mut shown: Vec<_> = w.fields.iter().map(|(n, _)| n.as_str()).collect();
            shown.retain(|n| *n != "İşlem");
            shown.sort_unstable();
            let mut names = names.to_vec();
            names.sort_unstable();
            assert_eq!(shown, names, "{input}");
            assert!(w.fields.iter().any(|(_, value)| value == hidden));
        }
        let more = r#"{"host":"a","protocol":"https","port":22}"#;
        let w = Wish::read(&format!(r#"{{"networkApprovalContext":{more}}}"#));
        assert_eq!(field(&w, "Ağ erişimi"), Some(more));
    }

    #[test]
    fn codex_changes_keep_their_patch() {
        let w = Wish::read(
            r#"[{"path":"/k/a.py","kind":{"type":"update","move_path":null},"diff":"@@ -4 +4,2 @@\n-x\n+y\n+z\n"},{"path":"/k/b.py","kind":{"type":"add"},"diff":"bir\niki\n"},{"path":"/k/c.py","kind":{"type":"delete"},"diff":"üç\n"},{"path":"/k/d.py","kind":{"type":"update","move_path":"/k/e.py"},"diff":"@@ -1 +1 @@\n-x\n+y\n\n\nMoved to: /k/e.py"}]"#,
        );
        let seen: Vec<_> = w
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.change, f.added, f.removed))
            .collect();
        assert_eq!(
            seen,
            [
                ("/k/a.py", Change::Edited, 2, 1),
                ("/k/b.py", Change::Created, 2, 0),
                ("/k/c.py", Change::Deleted, 0, 1),
                ("/k/e.py", Change::Moved, 1, 1),
            ]
        );
        assert_eq!(w.files[3].from, "/k/d.py");
        assert!(w.raw.is_empty());
        // A change that is not understood is shown as it came, not shortened.
        for odd in [
            r#"[{"path":"a","kind":{"type":"chmod"},"diff":"x"}]"#,
            r#"[{"path":"a","kind":{"type":"update"},"diff":"@@ -1 +1 @@\n-x\n+y\nartık"}]"#,
            r#"[{"path":"a","kind":{"type":"add"},"diff":"x","mode":"755"}]"#,
            r#"[{"path":"a","kind":{"type":"add","mode":"755"},"diff":"x"}]"#,
            r#"[{"path":"a","kind":{"type":"delete","move_path":"b"},"diff":"x"}]"#,
            r#"[{"path":"a","kind":{"type":"add"},"diff":{"b":1}}]"#,
        ] {
            let w = Wish::read(odd);
            assert!(w.files.is_empty());
            assert_eq!(w.raw, odd);
        }
    }

    #[test]
    fn claude_edits_are_shown_as_changes() {
        let w = Wish::read(
            r#"{"file_path":"/k/a.py","old_string":"x = 1\ny","new_string":"x = 2\ny","replace_all":true}"#,
        );
        assert_eq!((w.files[0].added, w.files[0].removed), (1, 1));
        assert_eq!(w.files[0].hunks[0].runs.last().unwrap().kind, Kind::Same);
        assert_eq!(field(&w, "Hepsini değiştir"), Some("Evet"));
        assert!(field(&w, "Dosya").is_none(), "the card names the file");
        let w = Wish::read(r#"{"file_path":"/k/a.py","content":"bir\niki"}"#);
        assert_eq!((w.files[0].change, w.files[0].added), (Change::Edited, 2));
        let w = Wish::read(
            r#"{"file_path":"a","edits":[{"old_string":"a","new_string":"b"},{"old_string":"c","new_string":"d"}]}"#,
        );
        assert_eq!(w.files[0].hunks.len(), 2);
        assert!(w.fields.is_empty());
        // An edit with a field we do not know is shown as it came.
        let w = Wish::read(
            r#"{"file_path":"a","edits":[{"old_string":"a","new_string":"b","replace_all":true}]}"#,
        );
        assert!(w.files.is_empty());
        assert!(field(&w, "edits").unwrap().contains("replace_all"));
        assert_eq!(field(&w, "Dosya"), Some("a"));
        let w = Wish::read(r#"{"file_path":"README.md"}"#);
        assert_eq!(field(&w, "Dosya"), Some("README.md"));
    }

    #[test]
    fn a_patch_and_an_acp_request_are_read_as_well() {
        let w = Wish::read("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b");
        assert_eq!((w.files.len(), w.fields.len()), (1, 0));
        let w = Wish::read(
            "Dosyayı düzenle\n/k/x\n-a\n-c\n+b\n+c\n{\"filePath\":\"/k/x\",\"oldString\":\"a\\nc\",\"newString\":\"b\\nc\"}\n[{\"path\":\"/k/x\",\"line\":3}]",
        );
        assert_eq!(field(&w, "İşlem"), Some("Dosyayı düzenle"));
        assert_eq!(w.files.len(), 1, "the input repeats the patch");
        assert_eq!((w.files[0].added, w.files[0].removed), (1, 1));
        assert_eq!(field(&w, "Yerler"), Some("/k/x:3"));
        assert_eq!(w.fields.len(), 2);
        let w = Wish::read("Komut çalıştır\n\n{\"command\":\"ls\"}\n");
        assert_eq!(w.command, "ls");
        assert_eq!(field(&w, "İşlem"), Some("Komut çalıştır"));
        let w = Wish::read("pytest -q\nikinci satır");
        assert_eq!(w.raw, "pytest -q\nikinci satır");
    }

    #[test]
    fn a_patch_that_differs_from_the_input_is_shown_beside_it() {
        let w = Wish::read(
            "Düzenle\n/k/x\n-a\n+b\n{\"filePath\":\"/k/x\",\"oldString\":\"a\",\"newString\":\"başka\"}",
        );
        assert_eq!(w.files.len(), 2);
    }
}
