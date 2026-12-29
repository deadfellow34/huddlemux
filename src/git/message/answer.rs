//! Finds the message in what a program printed and makes sure that it is one.
use crate::{
    failure::Failure,
    json::{self, Value},
    model::{clean, safe},
    stream::unseen,
};

/// Longer first lines are cut in most lists of commits.
const SUBJECT: usize = 72;
const BODY: usize = 4000;
/// Braces that lead nowhere. Each costs a look at the rest of the text.
const TRIES: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Message {
    pub subject: String,
    pub body: String,
}

/// Takes what is wanted out of an object that has the right shape.
pub(super) type Take<'a, T> = &'a dyn Fn(&Value<'_>) -> Option<T>;

/// The last object with the right shape. What comes before it can be a draft, and an assistant
/// may put words or a frame around it.
pub(super) fn find<T>(text: &str, read: Take<'_, T>) -> Option<T> {
    let mut found = None;
    objects(text, &mut |v| found = read(v).or(found.take()));
    found
}
pub(super) fn message(v: &Value<'_>) -> Option<Message> {
    match (&v["subject"], &v["body"]) {
        (Value::String(subject), Value::String(body)) => tidy(subject, body),
        _ => None,
    }
}

/// How a run of Claude Code ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Report<T> {
    Written(T),
    /// It came to an end, but not with a message.
    Unclear,
    /// Holds what it said about the reason. That is only for finding out the kind of trouble.
    Failed(Failure, String),
}
/// Claude Code prints one object about the whole run. With some settings it prints everything
/// that happened as a list, and the last result counts.
pub(super) fn report<T>(text: &str, read: Take<'_, T>) -> Option<Report<T>> {
    let mut last = None;
    objects(text, &mut |v| {
        if v["type"].text() != "result" {
            return;
        }
        let subtype = v["subtype"].text();
        last = Some(
            if v["is_error"].yes() || !matches!(subtype, "" | "success") {
                let errors = v["errors"].items().iter().map(Value::text);
                let words = [v["result"].text()].into_iter().chain(errors);
                Report::Failed(Failure::provider(v), words.collect::<Vec<_>>().join("\n"))
            } else {
                let told = read(&v["structured_output"]);
                let told = told.or_else(|| find(v["result"].text(), read));
                told.map_or(Report::Unclear, Report::Written)
            },
        );
    });
    last
}

/// Passes on every JSON object in a text that is not part of another one.
fn objects(text: &str, each: &mut dyn FnMut(&Value<'_>)) {
    let (mut rest, mut tries) = (text, 0);
    while let Some(at) = rest.find('{') {
        rest = &rest[at..];
        // Code in the words around it has braces too, but rarely a quote behind them.
        let promising = rest[1..].trim_start().starts_with('"');
        let end = promising.then(|| end(rest)).flatten();
        if let Some(end) = end
            && let Some(v) = json::parse(&rest.as_bytes()[..end])
        {
            each(&v);
            rest = &rest[end..];
            continue;
        }
        tries += usize::from(promising);
        if tries >= TRIES {
            return;
        }
        rest = &rest[1..];
    }
}
/// Where the object ends that starts the text.
fn end(text: &str) -> Option<usize> {
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for (i, b) in text.bytes().enumerate() {
        match b {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// None when nothing useful is left.
fn tidy(subject: &str, body: &str) -> Option<Message> {
    let subject = shorten(&clean(&seen(subject)));
    if !subject.contains(char::is_alphanumeric) {
        return None;
    }
    let body = paragraphs(body);
    Some(Message {
        body: if body == subject { String::new() } else { body },
        subject,
    })
}
/// Without what nobody would see in the field for the message, because a patch could ask for it.
/// Control characters are left to those who know what stands in their place.
pub(super) fn seen(text: &str) -> String {
    // One of these gives a sign another look. More of them in a row only hide something.
    let shapes = |c| matches!(c, '\u{fe00}'..='\u{fe0f}');
    let (mut out, mut last) = (text.to_owned(), ' ');
    out.retain(|c| {
        let stays = (c.is_control() || !unseen(c)) && !(shapes(c) && shapes(last));
        if stays {
            last = c
        }
        stays
    });
    out
}
/// Ends with a whole word and without a full stop.
fn shorten(line: &str) -> String {
    let end = match line.char_indices().nth(SUBJECT) {
        None => line.len(),
        // The last word just fits.
        Some((most, ' ')) => most,
        Some((most, _)) => line[..most].rfind(' ').unwrap_or(most),
    };
    let marks: &[char] = if end < line.len() {
        &['.', '。', ' ', ',', ';', ':', '(', '-', '–']
    } else {
        &['.', '。', ' ']
    };
    line[..end].trim_end_matches(marks).into()
}
/// Lines stay as they are: each one is a thought, and no width is forced on it.
fn paragraphs(text: &str) -> String {
    let text = seen(text).replace("\r\n", "\n").replace('\r', "\n");
    let text = safe(&text).replace('\t', "    ");
    let (mut out, mut left, mut gap) = (String::new(), BODY, false);
    for line in text.trim().lines().map(str::trim_end) {
        if line.is_empty() {
            gap = !out.is_empty();
            continue;
        }
        let need = line.chars().count() + 1 + usize::from(gap);
        if need > left {
            break;
        }
        left -= need;
        if gap {
            out.push('\n');
        }
        gap = false;
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(text: &str) -> Option<Message> {
        super::find(text, &message)
    }
    fn report(text: &str) -> Option<Report<Message>> {
        super::report(text, &message)
    }
    use crate::{failure::Kind, json::quote};

    fn object(subject: &str, body: &str) -> String {
        format!(r#"{{"subject":{},"body":{}}}"#, quote(subject), quote(body))
    }
    fn found(text: &str) -> (String, String) {
        let m = find(text).unwrap_or_else(|| panic!("nothing in {text}"));
        (m.subject, m.body)
    }

    #[test]
    fn a_message_is_found_between_other_words() {
        let good = object("Kargo takibini ekle", "Neden: \"{ışık}\" \\ istendi.");
        let want = found(&good);
        assert_eq!(want.0, "Kargo takibini ekle");
        assert_eq!(want.1, "Neden: \"{ışık}\" \\ istendi.");
        for text in [
            format!("Tabii, it's here:\n```json\n{good}\n```\nBaşka {{bir}} şey {{\"var\"}} mı?"),
            format!("fn f() {{ let x = 1; }} {{ \"subject\" }} {good}"),
            // A draft first, then what counts.
            format!("{}\n{good}", object("Taslak", "")),
            format!("{good}\n{{\"note\":1}}"),
        ] {
            assert_eq!(found(&text), want, "{text}");
        }
    }

    #[test]
    fn another_shape_is_no_message() {
        for text in [
            "",
            "Kargo takibini ekle",
            r#"{"title":"Kargo"}"#,
            r#"{"subject":5,"body":""}"#,
            r#"{"subject":"Kargo"}"#,
            r#"{"subject":"Kargo","body":null}"#,
            r#"["subject","Kargo"]"#,
            r#"{"answer":{"subject":"Kargo","body":""}}"#,
            r#"{"subject":"Kargo","body":"#,
            r#"{"subject":"","body":"dolu"}"#,
            r#"{"subject":" .. \u0007 ","body":"dolu"}"#,
        ] {
            assert_eq!(find(text), None, "{text}");
        }
        // Many beginnings without an end cost no minute.
        let good = object("Kargo", "");
        let open = "{\"".repeat(100_000);
        let start = std::time::Instant::now();
        assert_eq!(find(&(open + &good)), None);
        assert!(start.elapsed().as_secs() < 20);
    }

    #[test]
    fn a_subject_is_one_short_line() {
        let subject = |s: &str| found(&object(s, "")).0;
        assert_eq!(
            subject("  Kargo\n takibini\tekle\u{7}. "),
            "Kargo takibini ekle"
        );
        assert_eq!(subject("Bekle..."), "Bekle");
        assert_eq!(subject("a\u{202e}b"), "ab");
        let exact = "ş".repeat(72);
        assert_eq!(subject(&exact), exact);
        // Words stay whole.
        let long = format!("{}, sonra başka bir şey daha ekle", "ş".repeat(64));
        assert_eq!(subject(&long), format!("{}, sonra", "ş".repeat(64)));
        let long = format!("{} (ayrıntı burada durur)", "ş".repeat(70));
        assert_eq!(subject(&long), "ş".repeat(70));
        let fits = format!("{} bitti", "ş".repeat(66));
        assert_eq!(subject(&format!("{fits} gitti")), fits);
        assert_eq!(subject(&"x".repeat(500)), "x".repeat(72));
        assert_eq!(subject(&"ş".repeat(500)), exact);
    }

    #[test]
    fn a_body_keeps_its_lines_and_has_an_end() {
        let body = |s: &str| found(&object("Kargo", s)).1;
        assert_eq!(
            body("\n\n- bir  \r\n- iki\u{1b}[31m\n\n\n\tson\n"),
            "- bir\n- iki[31m\n\n    son"
        );
        assert_eq!(body("Kargo"), "");
        let row = "satır ışık ".repeat(9);
        let long = body(&format!("{row}\n\n").repeat(200));
        assert!((3800..=4000).contains(&long.chars().count()));
        assert!(long.lines().all(|l| l.is_empty() || l == row.trim_end()));
    }

    #[test]
    fn nothing_hides_in_a_message() {
        // Zero width, letters that no font shows, and bytes behind a sign.
        let tags = "\u{e0068}\u{e0069}";
        let subject =
            format!("Kargo\u{200b} takibini{tags} ekle ✨\u{fe0f}\u{fe01}\u{200b}\u{fe02}");
        let (subject, body) = found(&object(&subject, "\u{feff}- bir\u{2060}\n- iki\n"));
        assert_eq!(subject, "Kargo takibini ekle ✨\u{fe0f}");
        assert_eq!(body, "- bir\n- iki");
        assert_eq!(find(&object(tags, "dolu")), None);
    }

    #[test]
    fn the_last_result_of_claude_counts() {
        let done = |inner: &str| {
            format!(r#"{{"type":"result","subtype":"success","is_error":false,{inner}}}"#)
        };
        let good = object("Kargo", "Neden");
        let written = Report::Written(find(&good).unwrap());
        let plain = done(&format!(r#""result":"","structured_output":{good}"#));
        assert_eq!(report(&plain).unwrap(), written);
        // Everything that happened, with a warning above it.
        let list = format!(
            r#"Uyarı: {{x}}
[{{"type":"system","subtype":"init"}},{{"type":"assistant","message":{{"a":{good}}}}},{plain}]"#
        );
        assert_eq!(report(&list).unwrap(), written);
        // Without the structured part the words are looked at.
        let words = done(&format!(
            r#""result":{}"#,
            quote(&format!("```json\n{good}\n```"))
        ));
        assert_eq!(report(&words).unwrap(), written);
        assert_eq!(
            report(&done(r#""result":"Bilmiyorum""#)),
            Some(Report::Unclear)
        );
        assert_eq!(report("Bilmiyorum"), None);
        assert_eq!(report(&good), None);

        let failed = r#"{"type":"result","subtype":"success","is_error":true,"result":"You've hit your limit"}"#;
        let Some(Report::Failed(why, words)) = report(failed) else {
            panic!("a failure is none");
        };
        assert_eq!(
            (why.kind, &*words),
            (Kind::Unknown, "You've hit your limit")
        );
        let failed =
            r#"{"type":"result","subtype":"error_during_execution","errors":["Not logged in"]}"#;
        assert!(
            matches!(report(failed), Some(Report::Failed(_, w)) if w.contains("Not logged in"))
        );
    }
}
