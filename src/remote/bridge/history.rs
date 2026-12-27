//! Per-project time machine controls. Only the authenticated bridge chooses the root.
use crate::{
    git::snapshot::{Snapshot, Store, history},
    json::{Value, quote},
    system,
};
use std::path::Path;

fn matching(files: &[String], query: &str) -> Vec<String> {
    let query = query.to_lowercase();
    files
        .iter()
        .filter(|n| n.to_lowercase().contains(&query))
        .cloned()
        .collect()
}

#[test]
fn finds_beyond_the_first_five_hundred() {
    let files: Vec<_> = (0..501).map(|i| format!("file-{i}")).collect();
    assert_eq!(matching(&files, "FILE-500"), ["file-500"]);
    assert_eq!(matching(&files, "")[500], "file-500");
}

pub fn handle(dir: &Path, v: &Value<'_>, remote: bool) -> Result<String, String> {
    let mut output = String::new();
    let id = v["item_id"].text();
    let mut review = "null".to_owned();
    let valid = |name: &str| {
        !name.is_empty()
            && name.len() <= 128
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    if (matches!(
        v["action"].text(),
        "extract" | "pin" | "files" | "undo" | "compare"
    ) && !valid(id))
        || (v["action"].text() == "compare" && !valid(v["other"].text()))
    {
        return Err(super::BAD.into());
    }
    match v["action"].text() {
        "status" => {}
        "compare" => {
            let name = v["name"].text();
            let d = history::range::inspect(dir, id, v["other"].text(), name)?;
            let offset = v["offset"].number::<usize>().unwrap_or(0);
            let rows = d
                .rows
                .iter()
                .skip(offset)
                .take(30)
                .map(|(path, kind)| format!("[{},{}]", quote(path), quote(kind)))
                .collect::<Vec<_>>()
                .join(",");
            let (patch, more) = match d.patch {
                None => ("null".to_owned(), false),
                Some(mut text) => {
                    let clipped = text.len() > 64 * 1024;
                    if clipped {
                        let mut end = 64 * 1024;
                        while !text.is_char_boundary(end) {
                            end -= 1
                        }
                        text.truncate(end);
                    }
                    (quote(&text), clipped)
                }
            };
            let unknown = d
                .rows
                .iter()
                .filter(|(_, label)| *label == "unknown")
                .count();
            review = format!(
                r#"{{"range":[{},{}],"from":{},"to":{},"omitted":{},"rows":[{}],"offset":{offset},"total":{},"unknown":{unknown},"name":{},"patch":{patch},"more":{more}}}"#,
                quote(&d.first.id),
                quote(&d.last.id),
                d.first.at,
                d.last.at,
                d.first.omitted.saturating_add(d.last.omitted),
                rows,
                d.rows.len(),
                quote(name)
            );
        }
        "files" => {
            let files = history::modified(dir, id)?;
            let offset = v["offset"].number::<usize>().unwrap_or_default();
            let matched = matching(&files, v["query"].text());
            let names = matched
                .iter()
                .skip(offset)
                .take(50)
                .map(|n| quote(n))
                .collect::<Vec<_>>()
                .join(",");
            review = format!(
                r#"{{"id":{},"files":[{}],"total":{},"offset":{offset},"query":{}}}"#,
                quote(id),
                names,
                matched.len(),
                quote(v["query"].text())
            );
        }
        "undo" => {
            let name = v["name"].text();
            let block = v["block"].number::<usize>();
            let (key, text) = match block {
                Some(i) => history::undo_block(dir, id, name, v["confirm"].text(), i)?,
                None => history::undo(dir, id, name, v["confirm"].text())?,
            };
            if key.is_empty() && !v["confirm"].text().is_empty() {
                output = text
            } else {
                review = format!(
                    r#"{{"id":{},"name":{},"confirm":{},"preview":{},"block":{}}}"#,
                    quote(id),
                    quote(name),
                    quote(&key),
                    quote(&text),
                    block.map_or_else(|| "null".to_owned(), |i| i.to_string())
                );
            }
        }
        "recording" => history::recording(dir, v["enabled"].yes())?,
        "configure" if !remote && v["confirmed"].yes() => history::configure(
            dir,
            v["enabled"].yes(),
            v["days"].number().ok_or(super::BAD)?,
            v["limit"].number().ok_or(super::BAD)?,
        )?,
        "clear" if v["confirmed"].yes() => history::clear(dir)?,
        "pin" => history::pin(dir, id, v["pinned"].yes())?,
        "extract" => {
            let path = if remote {
                history::extract_inside(dir, id)?
            } else {
                history::extract(dir, id)?
            };
            output = path.display().to_string();
        }
        _ => return Err(super::BAD.into()),
    }
    let s = history::status(dir)?;
    let rows = s
        .points
        .iter()
        .map(|p| {
            format!(
                r#"{{"id":{},"at":{},"pinned":{},"changed":{},"omitted":{}}}"#,
                quote(&p.id),
                p.at,
                p.pinned,
                p.changed,
                p.omitted
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!(
        r#"{{"review":{review},"enabled":{},"days":{},"limit":{},"used":{},"warning":{},"output":{},"points":[{}]}}"#,
        s.enabled,
        s.days,
        s.limit_mb,
        s.used_bytes,
        quote(&s.warning),
        quote(&output),
        rows
    ))
}

pub(super) fn before(dir: &Path) -> Option<(Store, Snapshot)> {
    if !history::enabled(dir).ok()? {
        return None;
    }
    let store = Store::open(&system::own().ok()?.join("turns")).ok()?;
    let before = store.take(dir).ok()??;
    Some((store, before))
}

pub(super) fn finish(dir: &Path, (store, before): (Store, Snapshot)) -> Result<(), String> {
    if let Some(after) = store.take(dir)? {
        let files = store.changes(&before, &after)?;
        if !files.is_empty() {
            store.archive_turn(dir, &before, &after, files.len())?
        }
    }
    Ok(())
}
