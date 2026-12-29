//! What a step was about, for the page of the share: the command, the file or what was looked
//! for in one line, and all of it for whoever opens the step. The user wants to see it there.
//! Only the account of the owner opens that page, and only with the code. What signs somebody
//! in is hidden all the same, and so is all that a command printed which asks for a secret. A
//! change and the reason of a refusal stay here.
use crate::{
    chores,
    json::{self, Value},
    model::clean,
    secrets::mask,
    stream::{Tool, detail},
};
use std::path::Path;

mod private;

/// The most of the line that names a step, in characters.
const LINE: usize = 300;
/// The most of what a command printed. A page holds many steps.
const OUTPUT: usize = 2 * 1024;

/// What a step can be opened for.
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Command,
    Files,
    /// Words, a pattern or an address.
    Search,
    /// A tool that is called by its name. What it was given stays here.
    Call,
    /// Nobody knows what its text is, so it is not told.
    Other,
}
impl Asked {
    fn of(kind: &str, input: &str) -> Self {
        let tool = Tool {
            kind: kind.into(),
            ..Default::default()
        };
        match tool.label() {
            _ if matches!(kind, "MCP" | "mcpToolCall" | "dynamicToolCall" | "Araç") => Self::Call,
            "Bash" | "PowerShell" | "Komut" => Self::Command,
            "Read" | "Write" | "Edit" | "Dosya okuma" | "Dosya değişikliği" | "Görsel inceleme"
                if names_files(input) =>
            {
                Self::Files
            }
            "Grep" | "Glob" | "Arama" | "Kaynak okuma" => Self::Search,
            _ => Self::Other,
        }
    }
}

/// A step without what the page never gets. A running one comes in pieces, and not each of
/// them says of which kind it is, so the rest is decided when it goes out.
pub(in crate::remote::sessions) fn shown(tool: &Tool) -> Tool {
    let hide = |text: &str| mask(text).into_owned();
    let named = |name: &str| name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let bare = tool.kind == "execute" && tool.input.is_empty() && tool.detail.is_empty();
    let detail = match bare && named(&tool.name) {
        true => &tool.name,
        false => &tool.detail,
    };
    Tool {
        detail: hide(detail),
        input: hide(&tool.input),
        output: hide(&tool.output),
        patch: String::new(),
        reason: String::new(),
        ..tool.clone()
    }
}
/// Whether all of it are paths. A call without one comes with everything it was given, and that
/// may be what was to be written into a file.
fn names_files(input: &str) -> bool {
    let path = |path: &str| {
        let odd = |c: char| "{}<>=;*\"".contains(c);
        let whole = Path::new(path).is_absolute() && !path.starts_with("//");
        !path.contains(odd) && (whole || !path.contains(char::is_whitespace) && !path.is_empty())
    };
    let input = input.strip_suffix(detail::REST_CUT).unwrap_or(input);
    let mut paths = input.lines().flat_map(|line| line.split(" → "));
    !input.is_empty() && paths.all(path)
}
/// The path from the folder of the chat on, or the name of a file that stands elsewhere.
fn file(path: &str, dir: &Path) -> String {
    let path = Path::new(path.trim());
    let inside = path.strip_prefix(dir).ok();
    let inside = inside.filter(|rest| !rest.as_os_str().is_empty());
    let name = || path.file_name().map(Path::new);
    let elsewhere = name().filter(|_| path.is_absolute());
    let short = inside.or(elsewhere).unwrap_or(path);
    short.to_string_lossy().into_owned()
}
fn files(paths: &str, dir: &Path) -> String {
    let cut = paths.ends_with(detail::REST_CUT);
    let mut paths = paths.lines();
    let first = paths.next().unwrap_or_default();
    // One that was moved has two of them.
    let first: Vec<_> = first.split(" → ").map(|path| file(path, dir)).collect();
    let first = first.join(" → ");
    match paths.count() {
        0 => first,
        // Nobody knows how many a list had that was cut.
        _ if cut => format!("{first} ve diğer dosyalar"),
        more => format!("{first} ve {more} dosya daha"),
    }
}
/// One line that says what was done. Empty when only the assistant has words for it.
fn about(step: &Value<'_>, asked: Asked, dir: &Path) -> String {
    let input = step["input"].text();
    let line = match asked {
        Asked::Command => chores::title(input),
        Asked::Files => files(input, dir),
        Asked::Search | Asked::Call => input.lines().next().unwrap_or_default().to_owned(),
        Asked::Other => String::new(),
    };
    clean(&line).chars().take(LINE).collect()
}
/// A row as the page gets it.
pub(super) fn named<'a>(mut row: Value<'a>, dir: &Path) -> Value<'a> {
    let step = &row["step"];
    let input = step["input"].text();
    let asked = Asked::of(step["kind"].text(), input);
    // Antigravity calls every tool that is not known here a command.
    let runs = asked == Asked::Command && !input.is_empty();
    let line = about(step, asked, dir);
    let output = step["output"].text();
    let output = match output.len() <= OUTPUT {
        _ if runs && !output.is_empty() && private::private(input, output) => {
            private::WITHHELD.to_owned()
        }
        true => output.to_owned(),
        false => detail::end(output, OUTPUT),
    };
    if !step.exists() {
        return row;
    }
    let Some(Value::Object(fields)) = row.entry("step") else {
        return row;
    };
    fields.retain(|(name, _)| match &**name {
        "input" => !matches!(asked, Asked::Call | Asked::Other),
        "output" => false,
        _ => true,
    });
    let mut more = |name: &'static str, text: String| {
        if !text.is_empty() {
            fields.push((name.into(), Value::String(text.into())))
        }
    };
    more("about", line);
    if runs {
        more("output", output)
    }
    row
}
/// The same for what a running answer tells: `"entries":[…],"told":1,"left":false,`.
pub(super) fn news(fields: &str, dir: &Path) -> Option<String> {
    let all = format!("{{{}}}", fields.trim_end_matches(','));
    let Value::Object(all) = json::parse(all.as_bytes())? else {
        return None;
    };
    let mut out = String::with_capacity(fields.len());
    for (name, value) in all {
        let value = match value {
            Value::Array(rows) => {
                Value::Array(rows.into_iter().map(|row| named(row, dir)).collect())
            }
            value => value,
        };
        out.push_str(&format!("{}:{},", json::quote(&name), value.encode()))
    }
    Some(out)
}
#[cfg(test)]
mod tests;
