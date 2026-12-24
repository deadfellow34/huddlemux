//! The command line and the environment of a new process, as Windows reads them.
const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// The words of a command line, quoted as the standard library does it. Ends with a zero.
pub(super) fn command(program: &[u16], args: &[Vec<u16>]) -> Vec<u16> {
    let mut line = vec![QUOTE];
    line.extend(program);
    line.push(QUOTE);
    for arg in args {
        line.push(b' '.into());
        add(&mut line, arg)
    }
    line.push(0);
    line
}
fn add(line: &mut Vec<u16>, arg: &[u16]) {
    let blank = |c: &u16| *c == u16::from(b' ') || *c == u16::from(b'\t');
    let quoted = arg.is_empty() || arg.iter().any(blank);
    if quoted {
        line.push(QUOTE)
    }
    // Backslashes count only in front of a quotation mark, and are doubled there.
    let mut slashes = 0;
    for &c in arg {
        if c == BACKSLASH {
            slashes += 1
        } else {
            if c == QUOTE {
                line.extend((0..=slashes).map(|_| BACKSLASH))
            }
            slashes = 0
        }
        line.push(c)
    }
    if quoted {
        line.extend((0..slashes).map(|_| BACKSLASH));
        line.push(QUOTE)
    }
}
/// The environment `old` with the changes of a command. The case of a name does not count.
pub(super) fn environment(
    old: impl Iterator<Item = (Vec<u16>, Vec<u16>)>,
    changes: impl Iterator<Item = (Vec<u16>, Option<Vec<u16>>)>,
) -> Vec<u16> {
    let mut all = std::collections::BTreeMap::new();
    for (name, value) in old {
        all.insert(upper(&name), (name, value));
    }
    for (name, value) in changes {
        match value {
            Some(value) => all.insert(upper(&name), (name, value)),
            None => all.remove(&upper(&name)),
        };
    }
    let mut block = Vec::new();
    for (name, value) in all.values() {
        block.extend(name);
        block.push(b'='.into());
        block.extend(value);
        block.push(0)
    }
    if block.is_empty() {
        block.push(0)
    }
    block.push(0);
    block
}
fn upper(name: &[u16]) -> Vec<u16> {
    let one = |c: &u16| {
        let small = char::from_u32((*c).into())?;
        let mut big = small.to_uppercase();
        let only = big.next().filter(|_| big.len() == 0)?;
        // To Windows "ı" and "I" are two letters.
        let same = only.to_lowercase().eq([small]);
        same.then(|| u16::try_from(u32::from(only)).ok()).flatten()
    };
    name.iter().map(|c| one(c).unwrap_or(*c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn words_are_quoted_as_windows_takes_them_apart() {
        let args = [
            "usage",
            "",
            "iki söz",
            r#"{"a":1}"#,
            r"C:\son\",
            r"C:\bir yer\",
            r#"a\"b"#,
        ];
        let line = command(&wide(r"C:\Program Files\agy.exe"), &args.map(wide));
        assert_eq!(
            String::from_utf16(&line).unwrap(),
            concat!(
                r#""C:\Program Files\agy.exe" usage "" "iki söz" {\"a\":1} C:\son\ "#,
                r#""C:\bir yer\\" a\\\"b"#,
                "\0"
            )
        );
    }
    #[test]
    fn changes_reach_the_environment_whatever_the_case_of_a_name() {
        let pair = |(name, value)| (wide(name), wide(value));
        let old = [
            ("Path", "eski"),
            ("ışık", "1"),
            ("IŞIK", "2"),
            ("X_API_KEY", "gizli"),
        ];
        let changes = [("PATH", Some("yeni")), ("x_api_key", None), ("yok", None)];
        let changes = changes.map(|(name, value)| (wide(name), value.map(wide)));
        let block = environment(old.map(pair).into_iter(), changes.into_iter());
        assert_eq!(
            String::from_utf16(&block).unwrap(),
            "IŞIK=2\0PATH=yeni\0ışık=1\0\0"
        );
        let nothing = environment([].into_iter(), [].into_iter());
        assert_eq!(nothing, [0, 0])
    }
}
