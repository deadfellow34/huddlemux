use super::*;

fn lines(line: &str) -> Vec<String> {
    let all = commands(line, 2).into_iter();
    let all = all.map(|c| {
        let words: Vec<_> = c.words.into_iter().map(|w| w.raw).collect();
        words.join(" ")
    });
    all.filter(|line| !line.is_empty()).collect()
}

#[test]
fn a_line_falls_into_its_commands() {
    for (line, wanted) in [
        ("a b; c&&d||e|f", &["a b", "c", "d", "e", "f"][..]),
        ("a $(b c) d", &["a $ d", "b c"]),
        ("a `b c` d", &["a d", "b c"]),
        ("(a; b) && c", &["c", "a", "b"]),
        ("a 2>&1 b &>c d", &["a 2 > 1 b > c d"]),
        ("a \\\r\n  b", &["a b"]),
        ("a `\n  b", &["a b"]),
        ("a 'b c' \"d \\\" e\" $'f\\'g'", &["a b c d \" e f'g"]),
        ("a # b'\nc", &["a", "c"]),
        ("a#b $#", &["a#b $#"]),
        ("don't a; b", &["don't a", "b"]),
        ("a)b", &["a", "b"]),
        (r"a C:\b\ /s", &["a C:\\b\\ /s"]),
        (r"a ..\b\ /s \\c\ d", &["a ..\\b\\ /s \\\\c\\ d"]),
        (r"a b\ c\'d", &["a b c'd"]),
        ("a \"$(b \"c; d\")\"; e", &["a $(b \"c; d\")", "e"]),
        (
            "a \"$(b ')\"' \"$(c \"d\")\")\"; e",
            &["a $(b ')\"' \"$(c \"d\")\")", "e"],
        ),
        ("a \"$(b\"; c", &["a $(b", "c"]),
    ] {
        assert_eq!(lines(line), wanted, "{line}");
    }
    assert!(lines("").is_empty());
}
#[test]
fn the_input_of_a_program_is_a_script_or_a_text() {
    let after = "\ndon't b\nEND\nc 'd'";
    assert_eq!(lines(&format!("cat <<END >x{after}")), ["cat > x", "c d"]);
    let shell = lines(&format!("cat <<'END' | sh{after}"));
    assert_eq!(shell, ["cat", "sh", "don't b", "c d"]);
    assert_eq!(lines(&format!("x <<-END{after}")), ["x", "don't b", "c d"]);
    assert_eq!(lines("a $((1<<2))\nb"), ["a $", "1", "b"]);
    assert_eq!(lines("sh <<< 'a b'"), ["sh <<< a b"]);
    assert_eq!(lines("cat <<A <<B\na\nA\nb\nB\nc"), ["cat", "c"]);
}
#[test]
fn a_text_within_a_quoted_command_ends_no_quote() {
    let text = "a 5\" b (c\nit's; d\n";
    let line = format!("git commit -m \"$(cat <<'EOF'\n{text}EOF\n)\" && e");
    let whole = format!("git commit -m $(cat <<'EOF'\n{text}EOF\n)");
    assert_eq!(lines(&line), [&*whole, "e"]);
    assert_eq!(lines("a \"$(b $((1<<2)) <<<c)\" d").len(), 1);
}
#[test]
fn a_command_knows_who_is_given_what_it_writes() {
    let all = commands("a <(b | c) `d` && e (f; g)", 0);
    let of = |name: &str| {
        let at = all
            .iter()
            .position(|c| c.words.iter().any(|w| w.raw == name));
        let place = all[at.unwrap()].inside?;
        Some((&*all[place.of].words[0].raw, place.after, place.how))
    };
    for (name, wanted) in [
        ("b", ("a", 1, How::File)),
        ("c", ("a", 1, How::File)),
        ("d", ("a", 2, How::Output)),
        ("f", ("e", 1, How::Part)),
        ("g", ("e", 1, How::Part)),
    ] {
        assert_eq!(of(name), Some(wanted), "{name}");
    }
    assert_eq!((of("a"), of("e")), (None, None));
    let how = |line: &str| commands(line, 0)[1].inside.map(|p| (p.after, p.how));
    for (line, wanted) in [
        ("$(b)", (0, How::Output)),
        ("a -c $(b)", (2, How::Output)),
        ("a=$(b)", (1, How::Part)),
        ("(b) | c", (0, How::Group)),
        ("{ b; } | c", (0, How::Group)),
    ] {
        assert_eq!(how(line), Some(wanted), "{line}");
    }
}
#[test]
fn a_group_takes_part_in_a_pipe() {
    let all = commands("x; { a || b; } | c", 0);
    let at = |name: &str| {
        all.iter()
            .position(|c| c.words.iter().any(|w| w.raw == name))
    };
    let of = |name: &str| &all[at(name).unwrap()];
    assert_eq!((of("c").from, of("c").piped), (None, true));
    assert_eq!(of("b").inside.map(|p| p.of), at("c"));
    let all = commands("a | (b; c)", 0);
    assert_eq!((all[2].from, all[2].piped), (Some(0), true));
    assert_eq!(lines("a {b} { c; }"), ["a {b} { c", "}"]);
}
#[test]
fn a_pipe_joins_two_commands() {
    let all = commands("a | b |& c && d || e", 0);
    let joined: Vec<_> = all.iter().map(|c| (c.from, c.piped)).collect();
    let wanted = [
        (None, false),
        (Some(0), true),
        (Some(1), true),
        (Some(2), false),
        (Some(3), false),
    ];
    assert_eq!(joined, wanted);
}
#[test]
fn a_long_line_takes_no_long_time() {
    let start = std::time::Instant::now();
    for part in [
        "'\"",
        "<<a\n",
        "(",
        "`a",
        "\\\"",
        "sh <<a\nb\na\n",
        "$'\\'",
        "\"$(",
        "\"$(' ",
        "\"$(\"",
        "\"$(<<a\n",
    ] {
        commands(&part.repeat(40_000), 4);
    }
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}
