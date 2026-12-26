//! Per-project time machine controls. Only the authenticated bridge chooses the root.
use crate::{
    git::snapshot::{Snapshot, Store, history},
    json::{Value, quote},
    system,
};
use std::path::Path;

pub fn handle(dir: &Path, v: &Value<'_>, remote: bool) -> Result<String, String> {
    let mut output = String::new();
    let id = v["item_id"].text();
    let mut review = "null".to_owned();
    if matches!(v["action"].text(), "extract" | "pin" | "files" | "undo")
        && (id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
    {
        return Err(super::BAD.into());
    }
    match v["action"].text() {
        "status" => {}
        "files" => {
            let files = history::modified(dir, id)?;
            let names = files
                .iter()
                .take(500)
                .map(|n| quote(n))
                .collect::<Vec<_>>()
                .join(",");
            review = format!(
                r#"{{"id":{},"files":[{}],"total":{}}}"#,
                quote(id),
                names,
                files.len()
            );
        }
        "undo" => {
            let name = v["name"].text();
            let (key, text) = history::undo(dir, id, name, v["confirm"].text())?;
            if key.is_empty() {
                output = text
            } else {
                review = format!(
                    r#"{{"id":{},"name":{},"confirm":{},"preview":{}}}"#,
                    quote(id),
                    quote(name),
                    quote(&key),
                    quote(&text)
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
