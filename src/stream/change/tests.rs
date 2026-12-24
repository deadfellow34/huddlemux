use super::*;

/// So many lines of one kind.
fn lines(sign: char, count: usize) -> String {
    (0..count).map(|n| format!("{sign}satır {n}\n")).collect()
}
/// The change of a file as the logs of Claude Code and Codex give it.
fn file(name: &str, added: usize, removed: usize) -> String {
    format!(
        "--- a/{name}\n+++ b/{name}\n@@ -1,{} +1,{} @@ def f\n{} ortak\n{}",
        removed + 1,
        added + 1,
        lines('-', removed),
        lines('+', added)
    )
}
/// Name, added and removed lines of each file, as the header lines tell or as they stand there.
fn told(patch: &str) -> Vec<(String, u32, u32)> {
    let mut all: Vec<(String, u32, u32)> = Vec::new();
    for f in files(patch) {
        let word = |word: &str| f.head.lines().find_map(|l| l.strip_prefix(word));
        let given = word(COUNT).or_else(|| word(LONG)).map(|rest| {
            let mut both = rest.split(' ').map(|n| n.parse().unwrap());
            (both.next().unwrap(), both.next().unwrap())
        });
        let (added, removed) = given.unwrap_or((f.added, f.removed));
        all.push((f.name.to_owned(), added, removed))
    }
    all
}

#[test]
fn a_change_that_fits_stays_as_it_is() {
    let patch = file("a.py", 3, 2) + &file("b.py", 0, 1);
    assert_eq!(fit(&patch, 4096), patch);
    assert_eq!(fit("", 10), "");
}

#[test]
fn files_that_do_not_fit_keep_their_names_and_true_counts() {
    let mut patch = file("kısa.py", 3, 2) + &file("uzun.py", 900, 40);
    for n in 0..5 {
        patch += &file(&format!("son/{n}.py"), 300 + n, n)
    }
    patch += "--- /dev/null\n+++ b/yeni.py\n@@ -0,0 +1,2 @@\n+a\n+b\n";
    let whole = told(&patch);
    assert_eq!(whole.len(), 8);
    assert_eq!(whole[1], ("uzun.py".into(), 900, 40));
    let short = fit(&patch, 6000);
    assert!(short.len() <= 6000, "{}", short.len());
    assert_eq!(told(&short), whole);
    // The first one is there as a whole, and the next one begins.
    assert!(short.starts_with(&file("kısa.py", 3, 2)));
    assert!(short.contains(&format!("{COUNT}900 40\n")) && short.contains("\n+satır 9\n"));
    assert!(short.contains(&format!("{LONG}304 4\n")), "{short}");
}

#[test]
fn the_names_of_codex_and_git_are_kept_as_well() {
    let codex = format!("/proje/a.py\n@@ -1 +1,801 @@\n-x\n{}", lines('+', 801));
    let short = fit(&codex, 2048);
    assert_eq!(told(&short), [("/proje/a.py".to_owned(), 801, 1)]);
    let git = format!(
        "diff --git a/b.py b/b.py\nnew file mode 100644\n--- /dev/null\n+++ b/b.py\n@@ -0,0 +1,800 @@\n{}",
        lines('+', 800)
    );
    for most in [2048, 200] {
        let short = fit(&git, most);
        assert!(short.contains("\nnew file mode ") && short.len() <= most);
        assert_eq!(told(&short), [("b.py".to_owned(), 800, 0)]);
    }
    // What other assistants tell are the texts before and after.
    let texts = format!("c.py\n-a\n{}+a\n+b\n{}", lines('-', 500), lines('+', 500));
    assert_eq!(told(&fit(&texts, 2048)), [("c.py".to_owned(), 1, 0)]);
}

#[test]
fn one_that_was_cut_before_keeps_its_counts() {
    let whole = file("a.py", 900, 40) + &file("b.py", 3, 2) + &file("c.py", 70, 0);
    let once = fit(&whole, 8000);
    let all = told(&whole);
    assert_eq!(told(&once), all);
    for most in [6000, 1500, 200] {
        let twice = fit(&once, most);
        assert!(twice.len() <= most, "{twice}");
        assert_eq!(told(&twice), all);
        assert_eq!(
            twice.matches(COUNT).count() + twice.matches(LONG).count(),
            {
                let lines = twice.lines();
                lines.filter(|l| counts(l)).count()
            }
        );
    }
}

#[test]
fn signs_inside_of_lines_begin_no_file() {
    let patch = "--- a/x.sql\n+++ b/x.sql\n@@ -1,3 +1,3 @@\n--- eski\n+++ yeni\n ortak\n-- a\n+- b\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-1\n+2\n";
    let all = [("x.sql".to_owned(), 2, 2), ("y".to_owned(), 1, 1)];
    assert_eq!(told(patch), all);
}

#[test]
fn more_names_than_room_end_with_a_mark() {
    let patch: String = (0..500).map(|n| file(&format!("{n}.py"), 9, 9)).collect();
    let short = fit(&patch, 16 * 1024);
    assert!(short.len() <= 16 * 1024 && short.ends_with(CUT));
    assert!(told(&short).len() > 200);
}
