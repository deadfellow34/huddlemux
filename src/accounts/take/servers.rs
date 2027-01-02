//! The tool servers of the user, as far as no key or token stands in them.
use super::text;
use crate::{
    json::{self, Value, quote},
    secrets,
};
use std::path::Path;

/// More servers than this nobody has.
const MOST: usize = 200;

#[derive(Default)]
pub(super) struct Servers {
    /// For `--mcp-config`. None when there is none.
    pub text: Option<String>,
    /// Those that stay behind.
    pub left: Vec<String>,
    /// The file is there, but cannot be read at this moment.
    pub unclear: bool,
}
/// Those that the user has everywhere, and with a folder also those only for that one.
pub(super) fn read(usual: &Path, cwd: Option<&Path>) -> Servers {
    // An ordinary folder in its usual place has this file beside it.
    let beside = usual.with_file_name(".claude.json");
    let own = usual.join(".claude.json");
    let known = match text(&own) {
        Ok(None) if usual.ends_with(".claude") => text(&beside),
        known => known,
    };
    let locked = known.is_err();
    let data = known.ok().flatten().unwrap_or_default();
    let v = json::parse(data.as_bytes());
    let unclear = locked || v.is_none() && !data.is_empty();
    let v = v.unwrap_or(Value::Null);
    let project = cwd.map_or(&Value::Null, |cwd| project(&v["projects"], cwd));
    let off = project["disabledMcpServers"].items();
    let mut found = Servers {
        unclear,
        ..Servers::default()
    };
    let mut rows: Vec<(&str, String)> = Vec::new();
    for all in [&v["mcpServers"], &project["mcpServers"]] {
        let Value::Object(all) = all else { continue };
        for (name, server) in all.iter().take(MOST) {
            if off.iter().any(|other| other.text() == name) {
                continue;
            }
            // The one of the project counts more than another one with the same name.
            rows.retain(|(known, _)| known != name);
            match secretive(server) {
                true => found.left.push(crate::model::title(name)),
                false => rows.push((name, server.encode())),
            }
        }
    }
    if !rows.is_empty() {
        let rows: Vec<_> = rows
            .iter()
            .map(|(name, v)| format!("{}:{v}", quote(name)))
            .collect();
        found.text = Some(format!("{{\"mcpServers\":{{{}}}}}\n", rows.join(",")))
    }
    found
}
fn project<'a>(all: &'a Value<'a>, cwd: &Path) -> &'a Value<'a> {
    let Value::Object(all) = all else {
        return &Value::Null;
    };
    let same = |name: &str| match cfg!(windows) {
        true => {
            let cwd = cwd.to_string_lossy().replace('\\', "/");
            name.replace('\\', "/").eq_ignore_ascii_case(&cwd)
        }
        false => Path::new(name) == cwd,
    };
    let found = all.iter().rev().find(|(name, _)| same(name));
    found.map_or(&Value::Null, |(_, v)| v)
}
/// Whether something in a server could be meant for nobody else. In doubt it is.
fn secretive(server: &Value<'_>) -> bool {
    let Value::Object(fields) = server else {
        return true;
    };
    fields.iter().any(|(name, value)| match (&**name, value) {
        ("env", Value::Object(all)) => all.iter().any(|(name, v)| hidden(name, v.text())),
        ("headers", Value::Object(all)) => {
            all.iter().any(|(name, v)| !plain(name) || holds(v.text()))
        }
        ("args", Value::Array(all)) => args(all.iter().map(Value::text)),
        (_, value) => holds(&value.encode()),
    })
}
/// `--api-key x`, `--token=x` and `KEY=x` say what comes after them, `Name: x` is a header.
pub(super) fn args<'a>(all: impl Iterator<Item = &'a str>) -> bool {
    let mut all = all.peekable();
    let mut before = "";
    while let Some(arg) = all.next() {
        let asked = matches!(std::mem::replace(&mut before, arg), "-H" | "--header");
        if let Some((name, value)) = arg.split_once(':') {
            let value = value.trim();
            if hidden(name, value) || asked && !plain(name) && !value.is_empty() {
                return true;
            }
        }
        let (name, value) = arg.split_once('=').unwrap_or((arg, ""));
        let next = if value.is_empty() {
            all.peek().copied().unwrap_or("")
        } else {
            value
        };
        let flag = name.starts_with('-') || !value.is_empty();
        if holds(arg) || flag && hidden(name, next) {
            return true;
        }
    }
    false
}
/// Headers in which nobody puts a key.
fn plain(header: &str) -> bool {
    let known = ["accept", "content-type", "user-agent"];
    known.contains(&&*header.trim().to_ascii_lowercase())
}
/// A name that speaks of a secret, with something behind it.
pub(super) fn hidden(name: &str, value: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let told = [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASS",
        "AUTH",
        "CRED",
        "COOKIE",
        "DSN",
        "DATABASE_URL",
        "CONNECTION",
        "PRIVATE",
        "BEARER",
        "PAT",
        "PWD",
    ];
    let variable = value.starts_with("${") && value.ends_with('}') && !value.contains(":-");
    let ordinary = name.ends_with("PATH") || name.contains("PATTERN");
    let speaks = !ordinary && told.iter().any(|word| name.contains(word));
    !value.is_empty() && !variable && speaks || holds(value)
}
pub(super) fn holds(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    // A name and a password can stand before the host.
    let signed = lower.split("://").skip(1).any(|rest| {
        let host = rest.split(['/', '"', ' ', '?']).next().unwrap_or_default();
        host.contains('@')
    });
    // Some addresses are the key themselves: whoever knows them is let in.
    let opens = text.split("://").skip(1).any(|rest| {
        let end = |c: char| c.is_whitespace() || "\"'\\)>`".contains(c);
        let address = rest.split(end).next().unwrap_or_default();
        address.split(['/', '?', '&', '=', '#']).skip(1).any(random)
    });
    let asked = ["key=", "token=", "secret=", "password=", "bearer "];
    signed
        || opens
        || asked.iter().any(|word| lower.contains(word))
        || !secrets::scan(text).is_empty()
}
/// Long, and of letters and figures: nobody has thought of such a word.
fn random(word: &str) -> bool {
    let sign = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    word.len() >= 20
        && word.chars().all(sign)
        && word.contains(|c: char| c.is_ascii_digit())
        && word.contains(|c: char| c.is_ascii_alphabetic())
}
/// Whether a value anywhere in it has a name that speaks of a secret.
pub(super) fn speaks(value: &Value<'_>) -> bool {
    match value {
        Value::Object(all) => all.iter().any(|(name, v)| match v {
            Value::Object(_) | Value::Array(_) => speaks(v),
            v => hidden(name, v.text()),
        }),
        Value::Array(all) => all.iter().any(speaks),
        _ => false,
    }
}
