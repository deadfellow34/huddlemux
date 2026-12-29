//! Where words can stand in a log, without reading its JSON. The core has it, for a
//! computer over SSH looks for them itself. What a page shows is compared here.
pub use huddlemux_core::seek::Raw;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find::words::{Words, plain};

    /// A text as it stands in a log, plain and with every letter beyond ASCII
    /// written as an escape.
    fn lines(text: &str) -> [String; 2] {
        let line = serde_json::json!({ "type": "x", "text": text }).to_string();
        let units = line.encode_utf16().map(|unit| match unit {
            0..=127 => char::from(unit as u8).to_string(),
            _ => format!("\\u{unit:04x}"),
        });
        [line.clone(), units.collect()]
    }
    fn raw(words: &str) -> Raw {
        Raw::new(&Words::new(words))
    }

    #[test]
    fn words_are_found_through_escapes_marks_and_letters() {
        for (words, text) in [
            ("ödeme", "Bir ODEME geldi"),
            ("odeme akisi", "**Ödeme** `akışı`"),
            ("bir iki", "bir\niki"),
            ("bir iki", "- bir\n  iki"),
            ("bir  iki", "bir iki"),
            ("de \"tırnak\" i", "içinde \"tırnak\" işareti"),
            ("a\\b", "C:\\a\\b"),
            // A backslash that only looks like the start of an escape.
            ("new liman", "C:\\new liman"),
            ("f6k", "C:\\u00f6k"),
            ("snake_case", "bir snake_case adı"),
            ("🚚 kargo", "yeni 🚚 kargo"),
            ("aab", "aaab"),
            ("kagit", "ka\u{302}g\u{306}ıt"),
            ("ababac", "abababac"),
            // No letter of these has only one spelling.
            ("saç", "Uzun SAÇ"),
            ("ağaç", "bir agac"),
            ("ya", "ya"),
            ("🚚", "🚚"),
            ("...", "ve..."),
        ] {
            for line in lines(text) {
                assert!(
                    raw(words).last(line.as_bytes()).is_some(),
                    "{words:?} in {line}"
                );
            }
        }
        for (words, text) in [
            ("ödeme", "Bir ödem"),
            ("bir iki", "biriki"),
            ("birden", "bir den"),
            ("saç", "kaç sa ç"),
            ("", "her şey"),
        ] {
            for line in lines(text) {
                assert_eq!(
                    raw(words).last(line.as_bytes()),
                    None,
                    "{words:?} in {line}"
                );
            }
        }
    }

    #[test]
    fn it_points_into_the_last_line_that_may_have_them() {
        for word in ["liman", "saç"] {
            let log = [word, "gemi", word, "gemi", ""].join("\n");
            let at = raw(word).last(log.as_bytes()).unwrap();
            assert_eq!(log[..at].matches('\n').count(), 2);
            let before = log[..at].rfind('\n').unwrap();
            assert_eq!(
                raw(word)
                    .last(&log.as_bytes()[..before])
                    .map(|i| i < word.len()),
                Some(true)
            );
            assert_eq!(raw(word).last(b"\n\ngemi\n\n"), None);
            assert_eq!(raw(word).last(b""), None);
        }
    }

    /// Every text of three letters out of these against every word of two.
    #[test]
    fn it_never_passes_a_line_that_has_them() {
        let some = [
            "k", "K", "ı", "İ", "i\u{307}", "ğ", "e", " ", "\n", "*", "\\", "\"", "🚚",
        ];
        for a in some {
            for b in some {
                let words = Words::new(&format!("{a}{b}"));
                let raw = Raw::new(&words);
                for text in some
                    .iter()
                    .flat_map(|x| some.map(|y| [x, a, b, y].concat()))
                {
                    // How the text of a page is compared, with its blanks.
                    if words.count(&plain(&text)) == 0 {
                        continue;
                    }
                    for line in lines(&text) {
                        assert!(raw.last(line.as_bytes()).is_some(), "{words:?} in {line}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_damaged_line_is_no_trouble() {
        let raw = raw("liman");
        for line in [
            &b"\\"[..],
            b"m\\",
            b"m\\u12",
            b"\\ud83dm",
            b"m\\ud83d\\u",
            b"m\\ud83d\\u0041",
            b"m\xff\xc3",
            b"m\xe2\x82",
            b"li\xffman \\udc00",
        ] {
            raw.last(line);
        }
        assert!(raw.last(b"\xff\\ud83d liman").is_some());
    }
}
