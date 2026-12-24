use super::*;
use crate::json::{parse, quote};

fn diff(changes: &str) -> String {
    let changes = parse(changes.as_bytes()).unwrap();
    patch(Path::new("/proje"), recorded(&changes))
}

#[test]
fn every_change_of_an_event_has_its_place_in_the_diff() {
    // Each file begins with a line of its own. Without it the lines after a
    // file that has none would seem to belong to that file.
    assert_eq!(
        diff(
            r#"{"/proje/a.rs":{"type":"update","unified_diff":"--- a.rs\n+++ a.rs\n@@ -1,2 +1,2 @@\n-a\n+\tb\u202e\n c\n\\ No newline at end of file\n@@ -9 +9 @@ fn son()\n-x\n+y\n","move_path":null},
            "/başka/yeni.md":{"type":"add","content":"bir\r\n\niki\n"},
            "/proje/boş.md":{"type":"add","content":""},
            "/proje/eski.md":{"type":"delete","content":"son\n"},
            "/proje/m.rs":{"type":"update","unified_diff":"","move_path":"/proje/src/m.rs"},
            "/proje/x.rs":{"type":"update","unified_diff":"@@ -7 +7 @@\n-1\n+2","move_path":"/proje/y.rs"}}"#
        ),
        "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n-a\n+\tb<U+202E>\n c\n@@ -9,1 +9,1 @@ fn son()\n-x\n+y\n\
         diff --git a//başka/yeni.md b//başka/yeni.md\nnew file mode 100644\n--- /dev/null\n+++ /başka/yeni.md\n@@ -0,0 +1,3 @@\n+bir\n+\n+iki\n\
         diff --git a/boş.md b/boş.md\nnew file mode 100644\n\
         diff --git a/eski.md b/eski.md\ndeleted file mode 100644\n--- a/eski.md\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-son\n\
         diff --git a/m.rs b/src/m.rs\nrename from m.rs\nrename to src/m.rs\n\
         diff --git a/x.rs b/y.rs\nrename from x.rs\nrename to y.rs\n--- a/x.rs\n+++ b/y.rs\n@@ -7,1 +7,1 @@\n-1\n+2"
    );
}

#[test]
fn a_change_without_lines_is_still_named() {
    for (change, about) in [
        (r#"{"type":"add","content":""}"#, "\nnew file mode 100644"),
        (r#"{"add":{"content":""}}"#, "\nnew file mode 100644"),
        (r#"{"delete":{}}"#, "\ndeleted file mode 100644"),
        (r#"{"type":"delete"}"#, "\ndeleted file mode 100644"),
        (r#"{"type":"update","unified_diff":""}"#, ""),
    ] {
        let changes = format!(r#"{{"/proje/src/a.rs":{change}}}"#);
        let named = format!("diff --git a/src/a.rs b/src/a.rs{about}");
        assert_eq!(diff(&changes), named);
    }
    assert_eq!(diff("{}"), "");
    assert_eq!(diff("[]"), "");
}

#[test]
fn only_a_command_that_does_nothing_else_is_a_patch() {
    let patch = "*** Begin Patch\n*** Delete File: a\n*** End Patch";
    let words = |script: &str| format!(r#"["bash","-lc",{}]"#, quote(script));
    let found = |command: &str| {
        let command = parse(command.as_bytes()).unwrap();
        called(&command).map(str::to_owned)
    };
    for script in [
        format!("apply_patch <<'EOF'\n{patch}\nEOF"),
        format!("\napply_patch<<EOF\n{patch}\nEOF\n"),
        format!("applypatch << \"PATCH\"\n{patch}\nPATCH"),
    ] {
        assert_eq!(found(&words(&script)).as_deref(), Some(patch), "{script}");
        assert_eq!(found(&quote(&script)).as_deref(), Some(patch), "{script}");
    }
    assert_eq!(
        found(&format!(r#"["apply_patch",{}]"#, quote(patch))).as_deref(),
        Some(patch)
    );
    for script in [
        format!("apply_patch <<'EOF'\n{patch}\nEOF\nrm -r src"),
        format!("cd src && apply_patch <<'EOF'\n{patch}\nEOF"),
        format!("cat <<'EOF'\n{patch}\nEOF"),
        "apply_patch <<'EOF'\n*** End Patch\n*** Begin Patch\nEOF".into(),
        "apply_patch".into(),
        "apply_patch ".into(),
        String::new(),
    ] {
        assert_eq!(found(&words(&script)), None, "{script}");
    }
    assert_eq!(found(r#"["git","commit","-m"]"#), None);
    let script = quote(&format!("apply_patch <<EOF\n{patch}\nEOF"));
    assert_eq!(found(&format!(r#"["python3","-m",{script}]"#)), None);
    assert_eq!(found("null"), None);
}

#[test]
fn a_patch_of_the_model_is_read_as_far_as_it_makes_sense() {
    let read = |text: &str| patch(Path::new("/proje"), written(text));
    // Without a first "@@", with a blank line that lost its space.
    assert_eq!(
        read("*** Begin Patch\n*** Update File: a.rs\n a\n\n-b\n*** End Patch"),
        "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,2 @@\n a\n \n-b"
    );
    for nothing in [
        "",
        "+a",
        "*** Begin Patch\n*** End Patch",
        "@@\n-a",
        "*** Move to: b",
    ] {
        assert_eq!(read(nothing), "", "{nothing}");
    }
}

#[test]
fn lines_that_could_not_be_shown_are_not_collected() {
    let lines = "+\n".repeat(LIMIT);
    let whole = |kind: &str, key: &str| {
        let text = quote(&format!("@@ -1 +1 @@\n{lines}"));
        format!(r#"{{"/proje/a":{{"type":"{kind}","{key}":{text}}}}}"#)
    };
    for json in [
        whole("add", "content"),
        whole("delete", "content"),
        whole("update", "unified_diff"),
    ] {
        let changes = parse(json.as_bytes()).unwrap();
        let edits = recorded(&changes);
        assert!(edits[0].hunks[0].rows.len() <= LINES);
        let patch = patch(Path::new("/proje"), edits);
        assert!(patch.len() <= LIMIT);
        // All are counted. In a content the line of the hunk is one of them.
        let counts = [(LIMIT + 1, 0), (0, LIMIT + 1), (LIMIT, 0)];
        let told = |(new, old)| patch.contains(&format!("\nortak-count {new} {old}\n"));
        assert_eq!(counts.into_iter().filter(|c| told(*c)).count(), 1);
    }
    let files = "*** Add File: a\n".repeat(LIMIT);
    for text in [format!("*** Update File: a\n{lines}"), files] {
        let edits = written(&text);
        let rows = edits.iter().flat_map(|e| &e.hunks).map(|h| h.rows.len());
        assert!(rows.sum::<usize>() + edits.len() <= LINES);
    }
}

#[test]
fn a_huge_patch_keeps_every_file_and_its_count() {
    let line = "ş".repeat(LIMIT);
    let lines = "satır\n".repeat(LIMIT / 4);
    let small = "a\n".repeat(20_000);
    let file = |n: usize, text: &str| {
        format!(r#""/proje/{n}":{{"type":"add","content":{}}}"#, quote(text))
    };
    for files in [
        vec![file(1, &line)],
        vec![file(1, &lines)],
        vec![file(1, "a"), file(2, &lines), file(3, "b")],
        (0..40).map(|n| file(n, &small)).collect(),
    ] {
        let diff = diff(&format!("{{{}}}", files.join(",")));
        assert!(diff.len() <= LIMIT, "{}", diff.len());
        assert_eq!(diff.matches("diff --git a/").count(), files.len());
    }
    let three = diff(&format!(
        "{{{},{},{}}}",
        file(1, "a"),
        file(2, &lines),
        file(3, "b")
    ));
    assert!(three.starts_with("diff --git a/1 b/1\nnew file mode 100644\n--- /dev/null\n"));
    assert!(three.contains(&format!("\nortak-count {} 0\n@@ -0,0 ", LIMIT / 4)));
    let many: Vec<_> = (0..40).map(|n| file(n, &small)).collect();
    let many = diff(&format!("{{{}}}", many.join(",")));
    assert!(many.ends_with("\nortak-long 20000 0\n"));
    let place = format!("fn x()\u{202e} {}", "y".repeat(LIMIT));
    let hunk = quote(&format!("@@ -1 +1 @@ {place}\n-a\n+b"));
    let diff_of = |hunk: &str| {
        diff(&format!(
            r#"{{"/proje/a":{{"type":"update","unified_diff":{hunk}}}}}"#
        ))
    };
    let named = diff_of(&hunk);
    assert!(named.contains("@@ -1,1 +1,1 @@ fn x() yyy") && named.len() < 400);
    // One that just fits stays whole.
    let fits = diff(&format!("{{{}}}", file(1, &"a\n".repeat(80_000))));
    assert!(fits.len() > 200_000 && fits.ends_with("+a"));
}

/// One byte can become eight, and nothing of that is ever shown.
#[test]
fn a_line_of_signs_takes_no_more_room_than_can_be_shown() {
    let signs = "\u{7f}".repeat(LIMIT * 8);
    let edit = |_| {
        let rows = vec![('-', "a"), ('+', signs.as_str()), ('+', "b")];
        Edit {
            path: "/proje/a",
            hunks: vec![Hunk::new(1, 1, rows)],
            ..Default::default()
        }
    };
    let one = edit(0).diff(Path::new("/proje"), LIMIT);
    assert!(one.len() < LIMIT * 9, "{}", one.len());
    assert!(one.contains("\nortak-count 2 1\n"));
    let all = joined(Path::new("/proje"), (0..64).map(edit).collect());
    assert!(all.len() < LIMIT * 20, "{}", all.len());
    assert_eq!(all.matches("ortak-count 2 1\n").count(), 64);
}
/// The marks of a patch go on to count behind the last line that is collected.
#[test]
fn files_behind_a_long_one_are_not_forgotten() {
    let long = "+x\n".repeat(LINES + 9);
    let text = format!(
        "*** Begin Patch\n*** Update File: a\n@@\n{long}*** End of File\n+son\n*** Add File: b\n+1\n+2\n\
         *** Update File: c\n*** Move to: d\n@@\n-1\n*** Delete File: e\n*** End Patch"
    );
    let edits = written(&text);
    let names: Vec<_> = edits.iter().map(|e| (e.path, e.to, e.more)).collect();
    let more = edits[0].more.0 + edits[0].hunks[0].rows.len();
    assert_eq!(more, LINES + 10);
    assert_eq!(
        names[1..],
        [("b", "", (2, 0)), ("c", "d", (0, 1)), ("e", "", (0, 0))]
    );
    let patch = patch(Path::new("/proje"), edits);
    for file in [
        &format!("a/a b/a\nortak-count {more} 0\n"),
        "diff --git a/b b/b\nnew file mode 100644\nortak-long 2 0",
        "rename to d\nortak-long 0 1",
        "diff --git a/e b/e\ndeleted file mode 100644",
    ] {
        assert!(patch.contains(file), "{file}")
    }
}
