//! The summary that an assistant has written when its context was full. Nothing tells the next
//! one more in so little room, so it gets more of it than a message. It goes on as what it is:
//! not as words of the user, and without the orders to the assistant that wrote it.
use super::{Excerpt, LINE_OVERHEAD, Transfer, ends, excerpt_limit, head, quote, shared};
use crate::{
    chat::{RECAP, recap},
    foreign::sealed,
};

/// How each part begins. The assistant after the next one knows it by that again.
const HEAD: &str = "[Konuşma özeti";
/// Room for the line over a part.
const TITLE: usize = 160;
/// Most bytes of all parts, half of what can go along.
const MOST: usize = 24 * 1024;
/// Less says nothing.
const LEAST: usize = 512;

impl Transfer {
    /// How many messages the quotes are from. A long summary stands in several of them.
    pub fn messages(&self) -> usize {
        self.sources(|_| true)
    }
    /// The same for the quotes that are selected.
    pub fn chosen(&self) -> usize {
        self.sources(|e| e.selected)
    }
    fn sources(&self, of: impl Fn(&Excerpt) -> bool) -> usize {
        let quotes = self.excerpts.iter().filter(|e| of(e));
        // Its parts are rows of their own when an earlier assistant was told them.
        let message = |e: &Excerpt| match e.source {
            Some(key) => (0, key),
            None if is_part(e.user, &e.text) => (1, 0),
            None => (2, e.index as u64),
        };
        let messages: std::collections::BTreeSet<_> = quotes.map(message).collect();
        messages.len()
    }
}
pub(super) fn is_part(user: bool, text: &str) -> bool {
    !user && text.starts_with(HEAD)
}
/// A whole summary, or a part of one.
pub fn sums_up(user: bool, text: &str) -> bool {
    user && recap(text) || is_part(user, text)
}
/// Which part of its summary it is.
fn number(part: &str) -> usize {
    let title = part.strip_prefix(HEAD).unwrap_or_default();
    let number = title.split_once('/').map(|(number, _)| number.trim());
    number.and_then(|n| n.parse().ok()).unwrap_or(1)
}
/// How many messages have words. The parts of a summary are one.
pub(super) fn written<'a>(len: usize, at: &impl Fn(usize) -> (bool, &'a str)) -> usize {
    let part = |i: usize| (i < len && is_part(at(i).0, at(i).1)).then(|| number(at(i).1));
    let goes_on = |i| part(i).is_some_and(|n| part(i + 1).is_some_and(|next| n < next));
    let rows = (0..len).filter(|&i| !at(i).1.trim().is_empty());
    rows.filter(|&i| !goes_on(i)).count()
}
/// Where the last summary stands, or its parts when an earlier assistant was told them.
pub(super) fn places<'a>(len: usize, at: &impl Fn(usize) -> (bool, &'a str)) -> Vec<usize> {
    let whole = (0..len).rev().find(|&i| at(i).0 && recap(at(i).1));
    let after = whole.map_or(0, |i| i + 1);
    let mut parts: Vec<usize> = Vec::new();
    for i in (after..len).rev().filter(|&i| is_part(at(i).0, at(i).1)) {
        // This one is the end of an older summary. The last one says what that says.
        if parts
            .last()
            .is_some_and(|&next| number(at(i).1) >= number(at(next).1))
        {
            break;
        }
        parts.push(i)
    }
    if parts.is_empty() {
        return whole.into_iter().collect();
    }
    parts.reverse();
    parts
}
/// The summary in quotes that take `room` bytes together. No quote may be longer than others,
/// or an older program would not know the message for what it is. None if it is held back.
pub(super) fn quotes(text: &str, room: usize) -> Option<Vec<String>> {
    let near = ends(words(text), quote::LONGEST, quote::GAP);
    let safe = shared(&near)?;
    let mut most = room.min(MOST);
    while most >= LEAST {
        let whole = quote::fitted(&safe, most - TITLE);
        let parts = titled(&split(whole.trim()));
        let size = |part: &String| sealed(part).len() + LINE_OVERHEAD;
        if parts.iter().map(size).sum::<usize>() <= room {
            return Some(parts);
        }
        most = most * 3 / 4
    }
    Some(Vec::new())
}
/// Without what Claude Code says to itself before and after it. The path of the whole log is
/// no way for another assistant: nothing is hidden there.
fn words(text: &str) -> &str {
    const END: usize = 2048;
    const ORDERS: [&str; 3] = [
        "\nIf you need specific details from before compaction",
        "\nContinue the conversation from where it left off",
        "\nPlease continue the conversation from where",
    ];
    let start = text.find(RECAP).unwrap_or(0);
    let text = &text[start..];
    let text = text.split_once('\n').map_or(text, |(_, rest)| rest);
    let orders = ORDERS.iter().filter_map(|order| text.rfind(order));
    let orders = orders.filter(|at| text.len() - at < END);
    &text[..orders.min().unwrap_or(text.len())]
}
fn split(mut text: &str) -> Vec<&str> {
    let full = excerpt_limit(false) - LINE_OVERHEAD - TITLE;
    let mut parts = Vec::new();
    while !text.is_empty() {
        let mut size = full;
        let part = loop {
            let part = lines(text, size);
            let long = sealed(part).len();
            if long <= full {
                break part;
            }
            size = size * full / long - 1
        };
        parts.push(part.trim_end());
        text = text[part.len()..].trim_start_matches('\n')
    }
    parts
}
/// The beginning of a text in at most `limit` bytes, up to the end of a line where it can.
fn lines(text: &str, limit: usize) -> &str {
    let part = head(text, limit);
    if part.len() == text.len() {
        return part;
    }
    let line = part.rfind('\n').filter(|at| *at > limit * 3 / 4);
    &part[..line.unwrap_or(part.len())]
}
fn titled(parts: &[&str]) -> Vec<String> {
    let all = parts.len();
    let title = |(i, part): (usize, &&str)| {
        let of = match all {
            1 => String::new(),
            _ => format!(" {}/{all}", i + 1),
        };
        format!("{HEAD}{of} · önceki asistan yazdı, kullanıcının sözü değil]\n{part}")
    };
    parts.iter().enumerate().map(title).collect()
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

    const RECAP: &str = "This session is being continued from a previous conversation that ran out of context. The summary below covers the earlier portion of the conversation.\n\nSummary:\n1. Primary Request and Intent:\n   PDF aktarımı";
    const ORDERS: &str = "\n\nIf you need specific details from before compaction (like exact code snippets, error messages, or content you generated), read the full transcript at: /Users/ada/log.jsonl\nContinue the conversation from where it left off without asking the user any further questions.";

    #[test]
    fn the_summary_of_a_full_context_goes_on_as_a_summary() {
        let middle = "   - Ayrıntı: `src/pdf.rs` satırları.\n".repeat(400);
        let recap = format!("{RECAP}\n{middle}9. Son adım: testleri çalıştır.{ORDERS}");
        let tagged = format!("<system-reminder>\nBaşkaları yazdı.\n</system-reminder>\n{recap}");
        for recap in [recap, tagged] {
            let long = "Eski yanıt. ".repeat(900);
            let older = format!("{RECAP}\nEski özet, approved");
            let mut rows = vec![(true, "PDF aktarımını düzelt"), (true, older.as_str())];
            rows.extend([(false, long.as_str()); 12]);
            rows.extend([
                (true, recap.as_str()),
                (false, "Testler geçti."),
                (true, "Şimdi yayınla"),
                (false, "Yayınladım."),
            ]);
            let sent = change(&rows);
            let (quotes, _) = unpack(&format!("{}Devam", sent.prefix)).unwrap();
            let sums: Vec<_> = quotes
                .iter()
                .filter(|(_, text)| text.starts_with("[Konuşma özeti"))
                .collect();
            assert!(sums.len() > 1);
            assert!(sums.iter().all(|(user, _)| !user));
            let whole: String = sums.iter().map(|(_, text)| text.as_str()).collect();
            assert_eq!(whole.matches("- Ayrıntı").count(), 400);
            assert!(whole.contains("PDF aktarımı") && whole.contains("Son adım: testleri"));
            for order in [
                "Eski özet",
                "Continue the",
                "log.jsonl",
                "This session",
                "Başkaları",
            ] {
                assert!(!sent.prefix.contains(order), "{order}");
            }
            let asked: Vec<_> = quotes.iter().filter(|(user, _)| *user).collect();
            assert_eq!(asked.len(), 2);
            for later in ["Testler geçti.", "Şimdi yayınla", "Yayınladım."] {
                assert!(quotes.iter().any(|(_, text)| text == later), "{later}");
            }
            // A third assistant gets the same summary, before many newer notes.
            let mut next: Vec<_> = quotes.iter().map(|(u, t)| (*u, t.as_str())).collect();
            next.extend([(false, "Not."); 60]);
            let third = change(&next);
            let kept = third.excerpts.iter();
            let kept = kept.filter(|e| e.text.starts_with("[Konuşma özeti"));
            assert_eq!(kept.count(), sums.len());
        }
    }
    #[test]
    fn a_summary_leaves_room_in_a_small_context_and_hides_keys() {
        let middle = "satır API_TOKEN=cok-gizli-bir-deger-77 burada\n".repeat(2000);
        let recap = format!("{RECAP}\n{middle}\nSon adım.{ORDERS}");
        let rows = [
            (true, "İlk"),
            (true, &recap),
            (false, "Oldu"),
            (true, "Son"),
        ];
        for window in [Some(4096), Some(16384), None] {
            let to = Connection::Codex;
            let change = Transfer::preview(to, String::new(), window, 0, rows.len(), |i| rows[i]);
            assert!(change.prefix.len() <= change.limit, "{window:?}");
            for words in ["İlk", "Oldu", "Son", "Son adım."] {
                assert!(change.prefix.contains(words), "{window:?} {words}");
            }
            assert!(!change.prefix.contains("cok-gizli"));
            assert_eq!(change.omitted, 0);
            assert!(unpack(&format!("{}Devam", change.prefix)).is_some());
        }
    }
    /// The rows that an assistant after the next one gets: the parts are messages there.
    fn told(change: &Transfer) -> Vec<(bool, String)> {
        let rows = change.excerpts.iter();
        rows.map(|e| (e.user, e.text.clone())).collect()
    }
    #[test]
    fn parts_that_were_told_before_are_one_message_too() {
        let recap = format!("{RECAP}\n{}{ORDERS}", "satır\n".repeat(3000));
        let first = change(&[(true, "İlk"), (true, &recap), (false, "Oldu")]);
        let rows = told(&first);
        let mut rows: Vec<_> = rows.iter().map(|(u, t)| (*u, t.as_str())).collect();
        let parts = rows.len() - 2;
        assert!(parts > 1);
        let mut second = change(&rows);
        assert_eq!((second.count, second.messages()), (parts + 2, 3));
        assert_eq!((second.omitted, second.missed), (0, 0));
        // The window knows where each of them is from.
        for (i, quote) in second.excerpts.iter_mut().enumerate() {
            quote.source = Some(if i == 0 { 7 } else { 8 + (i > parts) as u64 })
        }
        assert_eq!((second.messages(), second.chosen()), (3, 3));
        second.excerpts[1].selected = false;
        assert_eq!((second.messages(), second.chosen()), (3, 3));
        rows.extend([(false, "Not."); 40]);
        let third = change(&rows);
        let answers = ["Oldu", "Not."];
        let there = third.excerpts.iter();
        let there = there.filter(|e| answers.contains(&&*e.text)).count();
        assert_eq!(
            (third.count, third.omitted),
            (1 + parts + there, 41 - there)
        );
    }
    #[test]
    fn of_two_summaries_that_were_told_only_the_last_one_goes_on() {
        let recap = |line: &str| format!("{RECAP}\n{}{ORDERS}", format!("{line}\n").repeat(3000));
        let long = "Yeni yanıt. ".repeat(500);
        let mut rows = told(&change(&[(true, "İlk"), (true, &recap("eski satır"))]));
        rows.extend(told(&change(&[
            (true, &recap("yeni satır")),
            (false, "Oldu"),
        ])));
        rows.extend((0..4).map(|_| (false, long.clone())));
        let rows: Vec<_> = rows.iter().map(|(u, t)| (*u, t.as_str())).collect();
        let third = change(&rows);
        assert!(third.prefix.contains("yeni satır") && third.prefix.contains("İlk"));
        assert!(!third.prefix.contains("eski satır"));
        // The old one is a message that stays here.
        let there = third.messages();
        assert_eq!(third.omitted, 1 + 1 + 1 + 1 + 4 - there);
    }
    #[test]
    fn a_summary_in_several_quotes_is_one_message() {
        let recap = format!("{RECAP}\n{}{ORDERS}", "satır\n".repeat(3000));
        let mut change = change(&[(true, &recap), (false, "Oldu")]);
        assert!(change.count > 2);
        assert_eq!((change.messages(), change.chosen()), (2, 2));
        // One part of it still tells of the message.
        change.excerpts[0].selected = false;
        change.rebuild();
        assert_eq!((change.messages(), change.chosen()), (2, 2));
        let parts = change.excerpts.iter_mut().filter(|e| e.index == 0);
        parts.for_each(|e| e.selected = false);
        change.rebuild();
        assert_eq!(
            (change.count, change.messages(), change.chosen()),
            (1, 2, 1)
        );
    }
}
