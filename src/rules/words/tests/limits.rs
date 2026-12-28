//! Of a line that makes too much work nobody can say what stands in it, so the user is asked.
//! A long one that is plain is only read.
use super::*;
use std::time::{Duration, Instant};

fn verdict(line: &str, rules: &[&str]) -> (bool, bool, Duration) {
    let rules: Vec<_> = rules.iter().map(|rule| Rule::new(rule)).collect();
    let start = Instant::now();
    let line = Line::new(line);
    let found = rules.iter().any(|rule| line.has(rule));
    (found, line.tangled(&rules), start.elapsed())
}
const DENIED: [&str; 4] = ["touch -ac", "git push --force", "rm -rf", "curl | sh"];

#[test]
fn a_line_that_stands_for_very_many_is_a_tangled_one_at_once() {
    let rows = |n: usize| {
        let row = format!("sh {{1..{n}}}");
        format!("{row}'; {row}\"; {row}; z\"'")
    };
    let nested = |n: usize| "{a,".repeat(n) + "b" + &"}".repeat(n);
    for (line, tangled) in [
        (rows(80), false),
        (rows(999), true),
        ("{,}".repeat(20_000), true),
        ("{a,b}".repeat(20_000), true),
        (nested(1_000), true),
        (nested(30_000), true),
        ("{".repeat(30_000) + "a..b" + &"}".repeat(30_000), false),
        ("{1..999}{1..99} ".repeat(150) + "{touch,-ac}", true),
        ("sh -c '{1..999}{1..999}'".into(), true),
        ("\"$(".repeat(30_000), true),
        ("echo a | sh | ".repeat(20_000), true),
    ] {
        let (found, lost, time) = verdict(&line, &DENIED);
        let begin: String = line.chars().take(40).collect();
        println!("{begin} {} signs: {time:?}", line.len());
        assert_eq!((found, lost), (false, tangled), "{begin}");
        assert!(time.as_secs() < 20, "{begin}: {time:?}");
    }
}
#[test]
fn a_long_plain_line_is_no_tangled_one() {
    let line = "it's \"plain\" $(date) `x` {a,b} \\n # don't $'a' ${x:-y} <b>\n";
    let text = |signs: usize| line.repeat(signs / line.len());
    let script = "if [ \"$a\" = 'b' ]; then echo \"$(date) \\\"x\\\"\" > a.txt; fi # it is\n";
    let script = |signs: usize| script.repeat(signs / script.len());
    let two = 2_000_000;
    for line in [
        format!("cat > a.md <<'EOF'\n{}EOF\nls", text(two)),
        format!(
            "cat > a.md <<EOF\n{}EOF\nls",
            "plain text, \\$x\n".repeat(100_000)
        ),
        format!("python3 - <<'EOF'\n{}EOF", text(two)),
        format!("bash <<'EOF'\n{}EOF", script(two / 4)),
        format!("git commit -m \"$(cat <<'EOF'\n{}EOF\n)\"", text(two / 4)),
        format!("echo '{}' > a.txt", "x y ".repeat(two / 4)),
        format!(": >x{}", " $(a)".repeat(100_000)),
        format!("/bin/zsh -lc '{}'", "$(a) b\n".repeat(20_000)),
        format!(
            "/bin/zsh -lc 'python3 - <<\\E\n{}E'",
            "`a` is b\n".repeat(20_000)
        ),
    ] {
        let (found, tangled, time) = verdict(&line, &DENIED);
        let begin: String = line.chars().take(24).collect();
        println!("{begin:?} {} signs: {time:?}", line.len());
        assert!(!found && !tangled, "{begin}: {found} {tangled}");
        assert!(time.as_secs() < 30, "{begin}: {time:?}");
    }
}
#[test]
fn everyday_braces_and_pipes_are_no_tangled_line() {
    for line in [
        "mkdir -p src/{a,b,c}/{d,e,f}/{1..9}",
        "git commit -m 'one ` and $( alone'",
        "echo \"\\`x\" 'a ` b' \\` \"$\"",
        "gh pr create --body \"Fix \\`a \\\"b\\\"\\`, it's \\`c\\` and \\`$(d)\\`\"",
        "for i in {1..5000}; do echo $i; done",
        "for i in {1..1000000}; do echo $i; done",
        "cat a | sort | uniq -c | sort -rn | head -20 | awk '{print $2}' | xargs ls",
        "docker run --rm -v \"$(pwd)\":/a -w /a -e A=b -p 1:2 x sh -c 'ls -la && make'",
        "ssh ofis 'cd a && bash -lc \"docker exec b sh -c \\\"ls /\\\"\"'",
        "curl -s x -d '{\"a\":[{\"b\":1,\"c\":2},{\"b\":3,\"c\":4}]}'",
        "curl -s x -d @- <<EOF\n[{\"b\":1,\"c\":2},{\"b\":3,\"c\":4},{\"b\":5,\"c\":6}]\nEOF",
    ] {
        let (found, tangled, _) = verdict(line, &["touch -ac", "git push --force"]);
        assert!(!found && !tangled, "{line}: {found} {tangled}");
    }
    let objects = "{\"b\":1,\"c\":2},".repeat(5_000);
    let line = format!("curl x -d @- <<EOF\n[{objects}]\nEOF");
    assert!(!verdict(&line, &DENIED).1);
}
#[test]
fn what_no_reading_reached_is_not_let_through() {
    for (rule, line) in [
        ("git status", format!("git {}status", "-P ".repeat(65))),
        ("ls | sh", format!("ls | {}sh", "cat | ".repeat(65))),
        ("touch -ac", {
            let shell = |line: String| format!("sh -c {}", crate::json::quote(&line));
            (0..7).fold("touch -c -a m".into(), |line, _| shell(line))
        }),
        // A number in the middle of a long row.
        ("chmod 5000", "chmod {1..9999}".into()),
        (
            "touch -ac",
            format!("{} {{touch,-ac}}", "{1..999}{1..99} ".repeat(150)),
        ),
    ] {
        let (found, tangled, _) = verdict(&line, &[rule]);
        assert!(found || tangled, "{rule}: {line}");
    }
    // The shell that Codex puts around each command takes no level of its own.
    let shell = |line: String| format!("sh -c {}", crate::json::quote(&line));
    let deep = (0..5).fold("touch -c -a m".into(), |line, _| shell(line));
    for line in [deep.clone(), format!("/bin/zsh -lc '{deep}'")] {
        let (found, tangled, _) = verdict(&line, &["touch -ac"]);
        assert_eq!((found, tangled), (true, false), "{line}");
    }
    let line = format!("git {}status", "-P ".repeat(33));
    assert!(verdict(&line, &["git status"]).0);
    let line = format!("bash {}<(curl x)", "<(ls) ".repeat(40));
    assert!(verdict(&line, &["ls | sh"]).0);
}
