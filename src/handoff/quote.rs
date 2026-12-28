//! A message as a quote. What is too long goes along with its beginning and its end: an
//! answer says at its end what came of the work.
use super::{LINE_OVERHEAD, ends, shared};
use crate::{foreign::sealed, secrets::agreed, stream::visible};

/// Stands on a line of its own where a part was left out, or the words behind it would be the
/// value of an `API_TOKEN=` before it.
pub(super) const GAP: &str = "\n[… ortası kısaltıldı …]\n";
/// Nobody writes a longer message. Of one that is, not all is looked at.
pub(super) const LONGEST: usize = 256 * 1024;

/// A message as a quote that takes at most `max` bytes. None if it is held back.
pub(super) fn quoted(body: &str, max: usize) -> Option<String> {
    // Keys are hidden before anything is cut, because nobody knows the half of one.
    let near = ends(body, LONGEST, GAP);
    let safe = shared(&near)?;
    // One that was shortened for the last assistant goes on to the next as it is.
    Some(fitted(&safe, max - LINE_OVERHEAD))
}
/// The words as they are shown, so shortened that they take at most `max` bytes in a line.
pub(super) fn fitted(safe: &str, max: usize) -> String {
    let mut room = safe.len();
    loop {
        // A tab is several letters from here on, so that a short value can seem to be a long one.
        let text = agreed(visible(&ends(safe, room, GAP)).into()).into_owned();
        let size = sealed(&text).len();
        if size <= max || room == 0 {
            return text;
        }
        room = (room * max / size).saturating_sub(8)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        connection::Connection,
        handoff::{Transfer, unpack},
    };

    fn change(rows: &[(bool, &str)]) -> Transfer {
        let to = Connection::Codex;
        Transfer::preview(to, String::new(), None, 0, rows.len(), |i| rows[i])
    }

    #[test]
    fn a_long_answer_goes_on_with_its_beginning_and_its_end() {
        for middle in ["Uzun açıklama. ", "🌍 ığüşöçİ ", "@a \"b\"\n\t", "ş"] {
            let middle = middle.repeat(6000);
            let text = format!("Önce şunu buldum.\n{middle}\nSonuç: sürüm 3 doğru.");
            for user in [false, true] {
                let change = change(&[(user, &text)]);
                let quote = &change.excerpts[0].text;
                assert!(quote.starts_with("Önce şunu buldum."), "{quote}");
                assert!(quote.ends_with("Sonuç: sürüm 3 doğru."), "{quote}");
                assert_eq!(quote.matches("kısaltıldı").count(), 1);
                // Older programs on the other side take it as well.
                let limit = if user { 4096 } else { 8192 };
                assert!(crate::foreign::sealed(quote).len() <= limit);
                let sent = format!("{}Devam", change.prefix);
                assert_eq!(unpack(&sent).unwrap().0, [(user, quote.clone())]);
            }
        }
    }
    #[test]
    fn no_half_of_a_key_stands_at_the_cut_before_the_end() {
        let key = format!("sk-proj-{}", "7Kd".repeat(20));
        let block = format!(
            "-----BEGIN PRIVATE KEY-----\n{}-----END PRIVATE KEY-----",
            "MIIEvQIBADANBgkqhkiG9w0BAQ7Kd\n".repeat(40)
        );
        for secret in [key, block] {
            for after in (1000..5000).step_by(37) {
                let (words, rest) = ("a ".repeat(6000), " b".repeat(after / 2));
                let text = format!("{words}{secret}{rest}");
                let change = change(&[(false, &text)]);
                assert!(!change.prefix.contains("7Kd"), "{after}");
            }
        }
    }
    #[test]
    fn the_next_assistant_hears_that_messages_are_missing() {
        let long = "Uzun yanıt. ".repeat(700);
        let mut rows = vec![(true, "Soru")];
        rows.extend([(false, long.as_str()); 9]);
        let mut all = change(&rows);
        let missing = rows.len() - all.excerpts.len();
        assert!(missing > 0);
        let told = format!("konuşmanın tamamı değil, {missing} mesaj burada yok");
        assert!(all.prefix.contains(&told), "{}", all.prefix);
        // Also by an older program, and here it does not stand among the messages.
        let sent = format!("{}Devam", all.prefix);
        let (quotes, words) = unpack(&sent).unwrap();
        assert_eq!((quotes.len(), words), (all.count, "Devam"));
        // The next one after it gets a new count, not this one.
        all.excerpts.iter_mut().for_each(|e| e.selected = false);
        all.rebuild();
        assert!(!all.prefix.contains("burada yok"));
        assert!(!change(&rows[..2]).prefix.contains("burada yok"));
    }
}
