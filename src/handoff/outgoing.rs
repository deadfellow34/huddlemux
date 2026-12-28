//! The last look for keys in a message that is about to go out. Each of its quotes is one
//! line there, with "\n" for the ends of its own lines. The next line of a template would
//! pass for the value of an empty `API_TOKEN=`, so a quote is looked at as it was written.
use super::{ASSISTANT, HEADER, MESSAGE, TALK, USER};
use crate::{
    foreign::sealed,
    json::{Value, parse},
    secrets::{self, Finding},
};

enum Row<'a> {
    /// What the user wrote now, and the lines over the quotes.
    Own(&'a str),
    /// The whole line, who said it, and the words.
    Quote(&'a str, &'static str, String),
}
/// The lines of a message with quotes before its words, behind them or without any.
fn rows(text: &str) -> impl Iterator<Item = Row<'_>> {
    let mut quotes = text.starts_with(HEADER);
    text.lines().map(move |line| {
        quotes = line.starts_with(TALK) || quotes && line != MESSAGE.trim_end();
        let quote = || {
            let who = [USER, ASSISTANT].into_iter();
            let who = who.filter(|_| quotes).find(|who| line.starts_with(who))?;
            match parse(&line.as_bytes()[who.len()..])? {
                Value::String(words) => Some(Row::Quote(line, who, words.into_owned())),
                _ => None,
            }
        };
        quote().unwrap_or(Row::Own(line))
    })
}

/// What `secrets::scan` finds in it, by the lines of the message.
pub fn scan(text: &str) -> Vec<Finding> {
    let mut own = String::with_capacity(text.len());
    let mut found = Vec::new();
    for (i, row) in rows(text).enumerate() {
        match row {
            Row::Own(line) => own.push_str(line),
            Row::Quote(_, _, words) => {
                let line = i + 1;
                let all = secrets::scan(&words).into_iter();
                found.extend(all.map(|f| Finding { line, ..f }))
            }
        }
        own.push('\n')
    }
    found.extend(secrets::scan(&own));
    found.sort_by_key(|f| f.line);
    found
}

/// The same message with what `scan` found in it hidden. Its quotes stay quotes.
pub fn redact(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut own: Vec<&str> = Vec::new();
    let tell = |own: &mut Vec<&str>, out: &mut Vec<String>| {
        if !own.is_empty() {
            let words = std::mem::take(own).join("\n");
            // It goes by lines, and forgets a blank one at the end.
            let blank = if words.ends_with('\n') { "\n" } else { "" };
            out.push(secrets::redact(&words) + blank)
        }
    };
    for row in rows(text) {
        match row {
            Row::Own(line) => {
                // A key that never ends must not take the quotes behind it along.
                if line.starts_with(TALK) {
                    tell(&mut own, &mut out)
                }
                own.push(line)
            }
            Row::Quote(line, who, words) => {
                tell(&mut own, &mut out);
                out.push(match secrets::scan(&words).is_empty() {
                    true => line.to_owned(),
                    false => format!("{who}{}", sealed(&secrets::redact(&words))),
                })
            }
        }
    }
    tell(&mut own, &mut out);
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        connection::Connection,
        handoff::{Transfer, apart, headed, unpack},
    };

    const KEY: &str = "sk-proj-1234567890abcdefghijklmnop";
    const TEMPLATE: &str =
        "Şablon şöyle:\nGITHUB_TOKEN=\nDATABASE_URL=\nPORT=3000 ve diğer bütün ayarlar";

    fn change(rows: &[(bool, &str)]) -> Transfer {
        let to = Connection::Codex;
        Transfer::preview(to, String::new(), None, 0, rows.len(), |i| rows[i])
    }
    /// Quotes before the words and an earlier chat behind them.
    fn message(own: &str) -> String {
        let change = change(&[(true, TEMPLATE), (false, "Tamam")]);
        let quote = change.excerpts[0].line();
        let talk = format!("{}\n{quote}", headed("Eski", "Codex"));
        format!("{}{own}\n\n{talk}\n\n{talk}", change.prefix)
    }

    #[test]
    fn the_next_line_of_a_quote_is_no_value() {
        let text = message("Devam et");
        assert!(!secrets::scan(&text).is_empty());
        assert_eq!(scan(&text), []);
        assert_eq!(redact(&text), text);
    }
    #[test]
    fn a_key_in_the_words_is_found_and_hidden_and_the_chats_stay_whole() {
        let own = format!("Bunu dene:\n{KEY}\nDB_PASSWORD=\nuzun-bir-sonraki-satir");
        let text = message(&own);
        let found = scan(&text);
        let lines: Vec<_> = found.iter().map(|f| f.line).collect();
        assert_eq!(lines, [6], "{found:?}");
        let safe = redact(&text);
        assert_eq!(safe, text.replace(KEY, "<REDACTED>"));
        assert_eq!(scan(&safe), []);
        assert_eq!(unpack(&safe).unwrap().0, unpack(&text).unwrap().0);
        let words = unpack(&safe).unwrap().1;
        assert_eq!(apart(words).1.len(), 2);
    }
    #[test]
    fn a_key_that_never_ends_takes_no_chat_along() {
        let text = message("-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQ");
        assert_eq!(scan(&text).len(), 1);
        let safe = redact(&text);
        assert!(!safe.contains("MIIE"), "{safe}");
        assert_eq!(scan(&safe), []);
        assert_eq!(apart(&safe).1, apart(&text).1);
    }
    #[test]
    fn a_key_in_a_quote_is_found_as_well() {
        // Somebody pasted these lines. Nothing had looked at them before.
        let quote = |words: &str| format!("{ASSISTANT}{}", sealed(words));
        let head = headed("Eski", "Claude");
        let all = [quote("Tamam @a"), quote(&format!("Al:\n{KEY}\nBitti"))];
        let text = format!("Bak\n\n{head}\n{}\n{}\nson {KEY}", all[0], all[1]);
        let lines: Vec<_> = scan(&text).iter().map(|f| f.line).collect();
        assert_eq!(lines, [5, 6]);
        let hidden = quote("Al:\n<REDACTED>\nBitti");
        let safe = format!("Bak\n\n{head}\n{}\n{hidden}\nson <REDACTED>", all[0]);
        assert_eq!(redact(&text), safe);
    }
    #[test]
    fn a_message_without_quotes_is_looked_at_as_ever() {
        for text in [
            "",
            "Merhaba",
            "Bir\n\nDB_PASSWORD=cok-uzun-bir-deger\n",
            &format!("{USER}\"X_TOKEN=\\nuzun bir satır\"\n{KEY}"),
            "-----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY-----\nson",
            &format!("{HEADER}yarım"),
        ] {
            assert_eq!(scan(text), secrets::scan(text), "{text}");
            assert_eq!(redact(text), secrets::redact(text), "{text}");
        }
    }
}
