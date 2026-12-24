//! Collect only successful parent Edit/Write patches. Git must independently
//! confirm every changed line before a review can be opened.
use crate::json::Value;
use std::{
    collections::HashMap,
    fmt::Write,
    path::{Component, Path},
};

const LIMIT: usize = 90 * 1024;
#[derive(Default)]
pub(super) struct Edits {
    paths: HashMap<String, String>,
    invalid: bool,
}
impl Edits {
    pub(super) fn observe(&mut self, root: &Path, v: &Value<'_>, out: &mut String) {
        if self.invalid {
            return;
        }
        for item in v["message"]["content"].items() {
            match (v["type"].text(), item["type"].text()) {
                ("assistant", "tool_use") if matches!(item["name"].text(), "Edit" | "Write") => {
                    let id = item["id"].text();
                    let path = item["input"]["file_path"].text();
                    if id.is_empty()
                        || id.len() > 256
                        || path.len() > 4096
                        || self.paths.len() >= 128
                        || self.paths.insert(id.into(), path.into()).is_some()
                    {
                        self.invalid = true;
                    }
                }
                ("user", "tool_result") => {
                    let Some(path) = self.paths.remove(item["tool_use_id"].text()) else {
                        continue;
                    };
                    if !item["is_error"].yes()
                        && patch(root, &path, &v["tool_use_result"], out).is_none()
                    {
                        self.invalid = true
                    }
                }
                _ => {}
            }
            if self.invalid {
                out.clear();
                return;
            }
        }
    }
}
fn patch(root: &Path, path: &str, result: &Value<'_>, out: &mut String) -> Option<()> {
    if path != result["filePath"].text() || path.chars().any(char::is_control) {
        return None;
    }
    // Claude writes the path as the system usually does. The real one has another
    // beginning on Windows, and another folder when the project is reached by a link.
    let given = root;
    let root = root.canonicalize().ok()?;
    let file = Path::new(path);
    let own = file.strip_prefix(given);
    let rel = own.or_else(|_| file.strip_prefix(&root)).unwrap_or(file);
    if rel.components().any(|c| !matches!(c, Component::Normal(_)))
        || root.join(rel).canonicalize().ok()? != root.join(rel)
    {
        return None;
    }
    let name = rel.to_str()?.replace(std::path::MAIN_SEPARATOR, "/");
    if name.is_empty() || name.len() > 512 || result["structuredPatch"].items().is_empty() {
        return None;
    }
    writeln!(
        out,
        "diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}"
    )
    .ok()?;
    for h in result["structuredPatch"].items() {
        let a = h["oldStart"].number::<u32>()?;
        let b = h["newStart"].number::<u32>()?;
        let mut n = h["oldLines"].number::<usize>()?;
        let mut m = h["newLines"].number::<usize>()?;
        writeln!(out, "@@ -{a},{n} +{b},{m} @@").ok()?;
        if out.len() > LIMIT {
            return None;
        }
        for row in h["lines"].items() {
            let text = row.text();
            if text.contains(['\r', '\n', '\0']) || text.len() + 1 > LIMIT - out.len() {
                return None;
            }
            match text.as_bytes().first()? {
                b' ' => {
                    n = n.checked_sub(1)?;
                    m = m.checked_sub(1)?
                }
                b'-' => n = n.checked_sub(1)?,
                b'+' => m = m.checked_sub(1)?,
                _ => return None,
            }
            writeln!(out, "{text}").ok()?;
        }
        if m != 0 || n != 0 {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn result_requires_matching_id_path_and_hunk_counts() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let event=crate::json::parse(br#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","id":"x","input":{"file_path":"Cargo.toml"}}]}}"#).unwrap();
        for (id, file, n, accepted) in [
            ("other", "Cargo.toml", 1, false),
            ("x", "Cargo.lock", 1, false),
            ("x", "Cargo.toml", 2, false),
            ("x", "Cargo.toml", 1, true),
        ] {
            let mut out = String::new();
            let mut edits = Edits::default();
            edits.observe(root, &event, &mut out);
            let data = format!(
                r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}"}}]}},"tool_use_result":{{"filePath":"{file}","structuredPatch":[{{"oldStart":0,"newStart":1,"oldLines":0,"newLines":{n},"lines":["+example"]}}]}}}}"#
            );
            edits.observe(
                root,
                &crate::json::parse(data.as_bytes()).unwrap(),
                &mut out,
            );
            assert_eq!(out.contains("+example"), accepted);
        }
    }
    #[test]
    fn a_whole_path_is_told_from_the_top_of_the_project() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let real = root.canonicalize().unwrap();
        let result = |file: &str| {
            let file = crate::json::quote(file);
            format!(
                r#"{{"filePath":{file},"structuredPatch":[{{"oldStart":0,"newStart":1,"oldLines":0,"newLines":1,"lines":["+example"]}}]}}"#
            )
        };
        // As the system writes it, and as it really is: they differ on Windows.
        for top in [root, &real] {
            let file = top.join("src").join("lib.rs");
            let file = file.to_str().unwrap();
            let (text, mut out) = (result(file), String::new());
            let told = crate::json::parse(text.as_bytes()).unwrap();
            assert!(patch(root, file, &told, &mut out).is_some(), "{file}");
            assert!(out.starts_with("diff --git a/src/lib.rs b/src/lib.rs\n"));
        }
        let outside = real.parent().unwrap().join("x");
        let outside = outside.to_str().unwrap();
        let text = result(outside);
        let told = crate::json::parse(text.as_bytes()).unwrap();
        assert!(patch(root, outside, &told, &mut String::new()).is_none());
    }
}
