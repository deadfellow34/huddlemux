//! Claude Code edits as unified diffs for the local window. `edits` reads the
//! same results as a proof for reviews and refuses what a display can still show.
use crate::{
    json::{Value, parse},
    stream::{
        change::fit,
        diff::{CUT, Diff, Rows},
    },
};
use std::path::Path;

/// Enough for ordinary edits. A longer diff says how many lines there are.
const LIMIT: usize = 64 * 1024;
/// Unchanged lines shown on both sides of a change in a notebook cell.
const AROUND: usize = 3;
/// Files that a command has changed.
const FILES: usize = 100;

pub(super) fn patch(cwd: &Path, tool: &str, result: &Value<'_>) -> String {
    match tool {
        "Edit" | "MultiEdit" | "Write" => file(cwd, result),
        "NotebookEdit" => cell(cwd, result),
        "Bash" | "PowerShell" => command(cwd, &result["bashEditDiff"]),
        _ => String::new(),
    }
}
/// Claude Code compares the files before and after a command. Together they get the room of
/// one edit.
fn command(cwd: &Path, result: &Value<'_>) -> String {
    let files = result["files"].items();
    let texts = files.iter().take(FILES).filter_map(|file| {
        let path = Some(file["filePath"].text()).filter(|path| !path.is_empty())?;
        let side = |gone: &str| (!file[gone].yes()).then_some(path);
        let mut diff = Diff::new(cwd, side("created"), side("deleted"), LIMIT);
        hunks(&mut diff, file["hunks"].items());
        Some(diff.named())
    });
    let mut all = fit(&texts.collect::<Vec<_>>().join("\n"), LIMIT);
    let more = files.len() > FILES || result["moreFiles"].number().unwrap_or(0) > 0;
    if more && !all.is_empty() && !all.ends_with(CUT) {
        all.push_str(CUT)
    }
    all
}
fn file(cwd: &Path, result: &Value<'_>) -> String {
    let rows = result["structuredPatch"].items();
    // A new file comes without hunks, only with its content.
    let new = result["type"].text() == "create" && rows.is_empty();
    let path = Some(result["filePath"].text());
    let mut diff = Diff::new(cwd, path.filter(|_| !new), path, LIMIT);
    if new {
        let lines = result["content"].text().lines();
        diff.hunk(0, 1, lines.map(|l| ('+', l)).collect())
    }
    hunks(&mut diff, rows);
    diff.text()
}
fn hunks(diff: &mut Diff, all: &[Value<'_>]) {
    for h in all {
        let rows = h["lines"].items().iter().map(Value::text);
        let rows = rows.filter_map(|row| match row.chars().next() {
            Some(sign @ (' ' | '+' | '-')) => Some((sign, &row[1..])),
            None => Some((' ', row)),
            // "\ No newline at end of file" is not a line of either side.
            _ => None,
        });
        let start = |key: &str| h[key].number().unwrap_or(1);
        diff.hunk(start("oldStart"), start("newStart"), rows.collect())
    }
}
/// A notebook result has no hunks. The old source is looked up by the cell's id,
/// and without it there is no diff: half of one would look like a new cell.
fn cell(cwd: &Path, result: &Value<'_>) -> String {
    let mode = result["edit_mode"].text();
    let old = match mode {
        "insert" => Some(String::new()),
        _ => source(result["original_file"].text(), result["cell_id"].text()),
    };
    let Some(old) = old else {
        return String::new();
    };
    let new = match mode {
        "delete" => "",
        _ => result["new_source"].text(),
    };
    let path = Some(result["notebook_path"].text());
    let mut diff = Diff::new(cwd, path, path, LIMIT);
    let (from, to, rows) = change(&old, new);
    diff.hunk(from, to, rows);
    diff.text()
}
fn source(notebook: &str, id: &str) -> Option<String> {
    let book = parse(notebook.as_bytes())?;
    let mut cells = book["cells"].items().iter();
    let cell = cells.find(|c| !id.is_empty() && c["id"].text() == id)?;
    Some(match &cell["source"] {
        Value::Array(lines) => lines.iter().map(Value::text).collect(),
        text => text.text().to_owned(),
    })
}
/// One hunk from the first to the last line that differs.
fn change<'a>(old: &'a str, new: &'a str) -> (u64, u64, Rows<'a>) {
    let a = old.lines().collect::<Vec<_>>();
    let b = new.lines().collect::<Vec<_>>();
    let head = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
    let (left, right) = (&a[head..], &b[head..]);
    let ends = left.iter().rev().zip(right.iter().rev());
    let tail = ends.take_while(|(a, b)| a == b).count();
    if left.len() == tail && right.len() == tail {
        return (0, 0, vec![]);
    }
    let from = head.saturating_sub(AROUND);
    let after = &left[left.len() - tail..];
    let mut rows = vec![];
    for (sign, lines) in [
        (' ', &a[from..head]),
        ('-', &left[..left.len() - tail]),
        ('+', &right[..right.len() - tail]),
        (' ', &after[..tail.min(AROUND)]),
    ] {
        rows.extend(lines.iter().map(|l| (sign, *l)))
    }
    let start = |lines: &[&str]| if lines.is_empty() { 0 } else { from as u64 + 1 };
    (start(&a), start(&b), rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::quote;

    fn diff(tool: &str, json: &str) -> String {
        patch(Path::new("/proje"), tool, &parse(json.as_bytes()).unwrap())
    }

    #[test]
    fn hunks_become_a_unified_diff() {
        let json = r#"{"filePath":"/proje/src/ö ç.rs","originalFile":"-","structuredPatch":[
            {"oldStart":3,"oldLines":9,"newStart":3,"newLines":9,"lines":[" a","-\tb\r","+\tc\u202e\u0007","","\\ No newline at end of file"]},
            {"oldStart":20,"newStart":20,"lines":["-x"]}]}"#;
        let expected = concat!(
            "--- a/src/ö ç.rs\n+++ b/src/ö ç.rs\n",
            "@@ -3,3 +3,3 @@\n a\n-\tb\n+\tc<U+202E><U+0007>\n \n",
            "@@ -20,1 +20,0 @@\n-x"
        );
        for tool in ["Edit", "MultiEdit", "Write"] {
            assert_eq!(diff(tool, json), expected);
        }
        assert_eq!(diff("Read", json), "");
        // Outside the project the whole path is named.
        let other = r#"{"filePath":"/başka/a","structuredPatch":[{"oldStart":1,"newStart":1,"lines":["+a"]}]}"#;
        assert!(diff("Edit", other).starts_with("--- /başka/a\n+++ /başka/a\n@@ -1,0 +1,1 @@"));
        // One entry cannot pretend to be several lines.
        let forged = r#"{"filePath":"/proje/a","structuredPatch":[{"oldStart":1,"newStart":1,"lines":["+a\n@@ -9 +9 @@"]}]}"#;
        assert!(diff("Edit", forged).ends_with("+a<U+000A>@@ -9 +9 @@"));
    }

    #[test]
    fn a_new_file_is_all_added_lines() {
        let json = r#"{"type":"create","filePath":"/proje/yeni.txt","content":"bir\r\n\niki\n","structuredPatch":[],"originalFile":null}"#;
        assert_eq!(
            diff("Write", json),
            "--- /dev/null\n+++ b/yeni.txt\n@@ -0,0 +1,3 @@\n+bir\n+\n+iki"
        );
        for json in [
            r#"{"type":"create","filePath":"/proje/boş","content":"","structuredPatch":[]}"#,
            r#"{"type":"update","filePath":"/proje/aynı","content":"a","structuredPatch":[]}"#,
            r#""Error: Dosya okunmadı""#,
            "null",
        ] {
            assert_eq!(diff("Write", json), "", "{json}");
        }
    }

    #[test]
    fn a_notebook_cell_is_compared_with_its_old_source() {
        let book = r#"{"cells":[{"id":"a","source":"x"},{"id":"b","source":["1\n","2\n","3\n","4\n","5\n","6"]}]}"#;
        let edit = |mode: &str, id: &str, new: &str| {
            let json = format!(
                r#"{{"notebook_path":"/proje/n.ipynb","edit_mode":"{mode}","cell_id":"{id}","new_source":{},"original_file":{}}}"#,
                quote(new),
                quote(book)
            );
            diff("NotebookEdit", &json)
        };
        let head = "--- a/n.ipynb\n+++ b/n.ipynb\n";
        assert_eq!(
            edit("replace", "b", "1\n2\n3\n4\nbeş\n6"),
            format!("{head}@@ -2,5 +2,5 @@\n 2\n 3\n 4\n-5\n+beş\n 6")
        );
        assert_eq!(
            edit("insert", "yeni", "bir\niki"),
            format!("{head}@@ -0,0 +1,2 @@\n+bir\n+iki")
        );
        assert_eq!(
            edit("delete", "a", "x"),
            format!("{head}@@ -1,1 +0,0 @@\n-x")
        );
        for (mode, id, new) in [
            ("replace", "yok", "x"),
            ("replace", "", "x"),
            ("replace", "a", "x"),
        ] {
            assert_eq!(edit(mode, id, new), "", "{mode} {id}");
        }
    }

    #[test]
    fn the_files_of_a_command_share_the_room() {
        let lines = format!("[{}\"+son\"]", "\"+satır\",".repeat(LIMIT / 128));
        let hunks = format!(r#"[{{"oldStart":1,"newStart":1,"lines":{lines}}}]"#);
        let file = |n: usize| format!(r#"{{"filePath":"/proje/{n}.txt","hunks":{hunks}}}"#);
        let some = |count: usize, more: usize| {
            let files: Vec<_> = (0..count).map(file).collect();
            let files = files.join(",");
            let json = format!(r#"{{"bashEditDiff":{{"files":[{files}],"moreFiles":{more}}}}}"#);
            diff("Bash", &json)
        };
        let all = some(FILES + 9, 0);
        assert!(all.len() <= LIMIT + CUT.len(), "{}", all.len());
        for n in [0, 1, 50, FILES - 1] {
            assert!(all.contains(&format!("b/{n}.txt\n")), "{n}");
        }
        assert!(!all.contains(&format!("/{FILES}.txt")) && all.ends_with(CUT));
        assert!(some(2, 3).ends_with(CUT) && !some(2, 0).ends_with(CUT));
        for json in [
            r#"{"stdout":"a"}"#,
            r#"{"bashEditDiff":{"files":[{"hunks":[]}]}}"#,
            "null",
        ] {
            assert_eq!(diff("Bash", json), "", "{json}");
        }
    }

    #[test]
    fn a_huge_change_is_cut_and_says_how_long_it_is() {
        let written = |content: &str| {
            let content = quote(content);
            let json = format!(
                r#"{{"type":"create","filePath":"/proje/a","structuredPatch":[],"content":{content}}}"#
            );
            diff("Write", &json)
        };
        let title = "diff --git a/a b/a\nnew file mode 100644\n";
        let cut = written(&"satır\n".repeat(LIMIT));
        assert!(
            cut.len() <= LIMIT && cut.len() > LIMIT - 200,
            "{}",
            cut.len()
        );
        let begins = format!("{title}ortak-count {LIMIT} 0\n@@ -0,0 +1,{LIMIT} @@\n+satır\n");
        assert!(cut.starts_with(&begins) && cut.ends_with("\n+satır\n"));
        // Half a line would say something else.
        let line = "ş".repeat(3 * LIMIT);
        assert_eq!(written(&line), format!("{title}ortak-long 1 0\n"));
        assert_eq!(
            written(&(line + "\nson")),
            format!("{title}ortak-long 2 0\n")
        );
        // Every hunk counts, also those behind the end.
        let lines = format!("[{}\"-a\"]", "\"+satır\",".repeat(LIMIT / 2));
        let hunk = |at: usize| format!(r#"{{"oldStart":{at},"newStart":{at},"lines":{lines}}}"#);
        let hunks = [hunk(1), hunk(2), hunk(3)].join(",");
        let json = format!(r#"{{"filePath":"/proje/a","structuredPatch":[{hunks}]}}"#);
        let cut = diff("Edit", &json);
        assert!(cut.contains(&format!("\nortak-count {} 3\n", 3 * LIMIT / 2)));
        // The path is no way around the limit.
        let path = quote(&format!("/proje/{}", "ş".repeat(LIMIT)));
        let json = format!(
            r#"{{"filePath":{path},"structuredPatch":[{{"oldStart":1,"newStart":1,"lines":["+a"]}}]}}"#
        );
        let diff = diff("Edit", &json);
        assert!(diff.len() < LIMIT && diff.ends_with("ş\n@@ -1,0 +1,1 @@\n+a"));
    }
}
