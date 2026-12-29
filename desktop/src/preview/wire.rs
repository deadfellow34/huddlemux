//! The words of the DevTools protocol: what is asked, and what comes back.
use serde_json::{Value, json};

pub fn call(id: u64, session: Option<&str>, method: &str, params: Value) -> String {
    let mut ask = json!({"id": id, "method": method, "params": params});
    if let Some(session) = session {
        ask["sessionId"] = session.into()
    }
    ask.to_string()
}
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// The answer to a call. An error is only a word for the log.
    Reply(u64, Result<Value, String>),
    Event {
        method: String,
        params: Value,
        /// The page it is about. None for the browser as a whole.
        session: Option<String>,
    },
}
/// A page can cut a sign such as an emoji in two. Half of one is no text, so another sign
/// takes its place.
fn mended(text: &str) -> String {
    let code = |at: usize| {
        let hex = text.get(at..at + 6)?.strip_prefix("\\u")?;
        u32::from_str_radix(hex, 16).ok()
    };
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    while let Some(next) = text[at..].find('\\').map(|next| at + next) {
        out.push_str(&text[at..next]);
        let whole = match code(next) {
            Some(0xd800..=0xdbff) if matches!(code(next + 6), Some(0xdc00..=0xdfff)) => 12,
            Some(0xd800..=0xdfff) => {
                out.push_str("\\ufffd");
                at = next + 6;
                continue;
            }
            _ => 2,
        };
        // A sign after the backslash may have more than one byte only in broken words.
        let end = text.ceil_char_boundary((next + whole).min(text.len()));
        out.push_str(&text[next..end]);
        at = end
    }
    out.push_str(&text[at..]);
    out
}
pub fn read(text: &str) -> Option<Heard> {
    let read = |text: &str| serde_json::from_str::<Value>(text).ok();
    let mut all = read(text).or_else(|| read(&mended(text)))?;
    if let Some(id) = all["id"].as_u64() {
        let result = match all.get("error") {
            Some(error) => Err(error["message"].as_str().unwrap_or_default().to_owned()),
            None => Ok(all["result"].take()),
        };
        return Some(Heard::Reply(id, result));
    }
    Some(Heard::Event {
        method: all["method"].as_str()?.to_owned(),
        params: all["params"].take(),
        session: all["sessionId"].as_str().map(str::to_owned),
    })
}
/// The bytes of a picture or a page.
pub fn bytes(text: &str) -> Option<Vec<u8>> {
    const NONE: u8 = 0xff;
    const VALUES: [u8; 256] = {
        let signs = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut values = [NONE; 256];
        let mut i = 0;
        while i < 64 {
            values[signs[i] as usize] = i as u8;
            i += 1
        }
        values
    };
    let text = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 3);
    for four in text.chunks(4) {
        let mut bits = 0u32;
        for (i, sign) in four.iter().enumerate() {
            let value = VALUES[*sign as usize];
            if value == NONE {
                return None;
            }
            bits |= u32::from(value) << (18 - 6 * i)
        }
        match four.len() {
            1 => return None,
            n => out.extend(&bits.to_be_bytes()[1..n]),
        }
    }
    Some(out)
}
/// Text of a page for one line or a few: no signs that steer a terminal or turn the
/// direction of writing, and not longer than `most`.
pub fn clean(text: &str, most: usize) -> String {
    let odd = |c: char| {
        c.is_control() && !matches!(c, '\n' | '\t')
            // Those that take no room: words could stand there that only a program sees.
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180b}'..='\u{180f}' | '\u{3164}' | '\u{ffa0}' | '\u{fe00}'..='\u{fe0f}' | '\u{1d173}'..='\u{1d17a}')
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
    };
    let mut out = String::new();
    for (i, c) in text.chars().filter(|c| !odd(*c)).enumerate() {
        if i == most {
            out.push('…');
            break;
        }
        out.push(c)
    }
    out
}
/// The same on one line, with single spaces.
pub fn line(text: &str, most: usize) -> String {
    let words: Vec<_> = text.split_whitespace().take(most).collect();
    clean(&words.join(" "), most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_names_its_page() {
        let all: Value =
            serde_json::from_str(&call(7, Some("S"), "Page.enable", json!({"a": 1}))).unwrap();
        let want = json!({"id": 7, "sessionId": "S", "method": "Page.enable", "params": {"a": 1}});
        assert_eq!(all, want);
        assert!(!call(1, None, "Browser.close", json!({})).contains("sessionId"));
    }

    #[test]
    fn half_a_sign_does_not_take_the_answer_away() {
        let said = |text: &str| match read(text) {
            Some(Heard::Reply(1, Ok(all))) => all["x"].as_str().unwrap().to_owned(),
            other => panic!("{text}: {other:?}"),
        };
        let whole = r#"{"id":1,"result":{"x":"a\ud83d\ude00 \\ud83d \u015f"}}"#;
        assert_eq!(said(whole), "a😀 \\ud83d ş");
        let half = r#"{"id":1,"result":{"x":"ş\ud83d… \ude00 \ud83d\ud83d\ude00 \\ud83d\n\""}}"#;
        assert_eq!(said(half), "ş\u{fffd}… \u{fffd} \u{fffd}😀 \\ud83d\n\"");
        assert_eq!(read(r#"{"id":1,"result":"\ud83d"#), None);
    }

    #[test]
    fn answers_and_events_are_told_apart() {
        let said = read(r#"{"id":3,"result":{"x":1},"sessionId":"S"}"#);
        assert_eq!(said, Some(Heard::Reply(3, Ok(json!({"x": 1})))));
        let said = read(r#"{"id":3,"error":{"code":-32000,"message":"yok"}}"#);
        assert_eq!(said, Some(Heard::Reply(3, Err("yok".into()))));
        let said = read(r#"{"method":"Page.a","params":{"b":2},"sessionId":"S"}"#);
        let event = Heard::Event {
            method: "Page.a".into(),
            params: json!({"b": 2}),
            session: Some("S".into()),
        };
        assert_eq!(said, Some(event));
        for text in ["", "{", "[]", "{}", r#"{"params":{}}"#] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn bytes_come_back_as_they_were() {
        for n in 0..300usize {
            let own: Vec<u8> = (0..n).map(|i| (i * 7) as u8).collect();
            let mut text = String::new();
            huddlemux_core::picture::encode(&own, &mut text);
            assert_eq!(bytes(&text), Some(own));
        }
        for text in ["A", "AB*C", "ş", "AAAAA"] {
            assert_eq!(bytes(text), None, "{text}");
        }
    }

    #[test]
    fn a_page_cannot_hide_words_in_a_line() {
        assert_eq!(line(" Kay\u{202e}det \n\t şimdi\u{0} ", 99), "Kaydet şimdi");
        assert_eq!(line("bir iki üç", 5), "bir i…");
        assert_eq!(clean("a\nb\u{1b}[31m", 99), "a\nb[31m");
    }
}
