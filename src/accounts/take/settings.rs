//! `settings.json` of Claude Code, one entry after the other: what the user has changed in the
//! further account counts there, everything else follows the ordinary one.
use super::{
    LARGEST, Left, Taken,
    servers::{holds, speaks},
    text,
};
use crate::{
    accounts::small_or_large,
    json::{self, Value},
    system,
};
use std::{io, path::Path};

const FILE: &str = "settings.json";

/// Settings that say who signs in where, or hand variables to every program.
fn signs(name: &str) -> bool {
    let begins = [
        "aws",
        "gcp",
        "forceLogin",
        "inference",
        "ssh",
        "allowedProviders",
    ];
    name == "env" || name.ends_with("Helper") || begins.iter().any(|word| name.starts_with(word))
}
/// The setting without what could be a secret. None when it is not to go along.
fn clean(name: &str, value: &Value<'_>) -> Option<String> {
    if signs(name) || speaks(value) {
        return None;
    }
    if name != "permissions" {
        return Some(value.encode()).filter(|text| !holds(text));
    }
    // A single command with a key in it must not take the other rules away.
    let Value::Object(all) = value else {
        return None;
    };
    let kept = all.iter().filter_map(|(name, value)| {
        let value = match value {
            Value::Array(rules) => {
                let rules = rules.iter().map(Value::encode).filter(|rule| !holds(rule));
                format!("[{}]", rules.collect::<Vec<_>>().join(","))
            }
            other => Some(other.encode()).filter(|text| !holds(text))?,
        };
        Some(format!("{}:{value}", json::quote(name)))
    });
    Some(format!("{{{}}}", kept.collect::<Vec<_>>().join(",")))
}
pub(super) fn take(
    usual: &Path,
    home: &Path,
    taken: &mut Taken,
    left: &mut Left,
) -> io::Result<()> {
    // Rules that forbid something must not go because the file is locked for a moment.
    let Ok(data) = text(&usual.join(FILE)) else {
        return Ok(());
    };
    let data = data.unwrap_or_default();
    let trimmed = data.trim_start_matches('\u{feff}');
    let usual = match json::parse(trimmed.as_bytes()) {
        Some(v @ Value::Object(_)) => v,
        _ if trimmed.trim().is_empty() => Value::Object(Vec::new()),
        // Nobody can say what it means at this moment. The last ones go on.
        _ => return Ok(()),
    };
    let own = small_or_large(&home.join(FILE), LARGEST);
    let own = match own {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return Ok(()),
    };
    let mut rows: Vec<(String, String)> = match json::parse(&own) {
        Some(Value::Object(all)) => all
            .iter()
            .map(|(name, v)| (name.to_string(), v.encode()))
            .collect(),
        _ if own.trim_ascii().is_empty() => Vec::new(),
        // The assistant tells the user that these cannot be read.
        _ => return Ok(()),
    };
    let before = rows.clone();
    let Value::Object(all) = &usual else {
        return Ok(());
    };
    let mut wanted = std::collections::BTreeMap::new();
    for (name, value) in all {
        match clean(name, value) {
            Some(text) => _ = wanted.insert(name.to_string(), text),
            None => left.settings.push(crate::model::title(name)),
        }
    }
    // What we have written and nobody has changed since follows the ordinary account.
    rows.retain(|(name, now)| wanted.contains_key(name) || taken.settings.get(name) != Some(now));
    for (name, new) in &wanted {
        match rows.iter_mut().find(|(known, _)| known == name) {
            Some((_, now)) if taken.settings.get(name) == Some(now) => now.clone_from(new),
            Some(_) => {}
            // Somebody has taken it out in this account.
            None if taken.settings.contains_key(name) => {}
            None => rows.push((name.clone(), new.clone())),
        }
    }
    taken.settings = wanted;
    if rows == before {
        return Ok(());
    }
    let rows: Vec<_> = rows
        .iter()
        .map(|(k, v)| format!("{}:{v}", json::quote(k)))
        .collect();
    let text = format!("{{{}}}", rows.join(","));
    let text = json::parse(text.as_bytes()).map(|v| v.pretty());
    let text = text.ok_or(io::ErrorKind::InvalidData)?;
    system::atomic(&home.join(FILE), text.as_bytes())
}
