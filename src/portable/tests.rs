use super::*;
use huddlemux_core::connection::Profile;

const AGY: Connection = Connection::LocalAcp(Profile::Antigravity);

/// A log as each of them writes it.
struct Log(std::path::PathBuf, Chat);
impl Log {
    fn new(name: &str, with: Connection, rows: &[(bool, String)]) -> Self {
        let line = |(user, text): &(bool, String)| {
            let asks = format!("<USER_REQUEST>\n{text}\n</USER_REQUEST>");
            let said = quote(if with == AGY && *user { &asks } else { text });
            let kind = |asked: &'static str, told| if *user { asked } else { told };
            match with {
                Connection::Codex => format!(
                    r#"{{"type":"event_msg","payload":{{"type":"{}_message","message":{said}}}}}"#,
                    kind("user", "agent")
                ),
                AGY => format!(
                    r#"{{"step_index":0,"type":"{}","status":"DONE","content":{said}}}"#,
                    kind("USER_INPUT", "PLANNER_RESPONSE")
                ),
                _ => format!(
                    r#"{{"type":"{0}","message":{{"role":"{0}","content":[{{"type":"text","text":{said}}}]}}}}"#,
                    kind("user", "assistant")
                ),
            }
        };
        let lines: Vec<_> = rows.iter().map(line).collect();
        let bin = with.provider().bin();
        let name = format!("hmux-kept-{name}-{bin}-{}.jsonl", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        Self(path, Chat::at(with, std::env::temp_dir(), None).unwrap())
    }
    fn opened(&self) -> History {
        let mut history = History::default();
        let shown = history.open(&self.0, &self.1);
        assert!(!shown.is_empty() && shown.len() <= 12);
        history
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
/// What is kept of a log that begins with these messages and goes on for `more`.
fn kept(name: &str, first: &[(bool, &str)], more: usize) -> History {
    let first = first.iter().map(|(user, text)| (*user, (*text).to_owned()));
    let more = (0..more).map(|i| (i % 2 == 0, format!("Adım {i} {}", "iş ".repeat(400))));
    let rows: Vec<_> = first.chain(more).collect();
    Log::new(name, Connection::Codex, &rows).opened()
}

#[test]
fn a_long_chat_keeps_its_first_request() {
    let first = [(true, "Kargo paneli yap"), (false, "Başladım.")];
    let mut history = kept("long", &first, 1200);
    let long = &history.rows;
    assert_eq!((long.len(), &long[0]), (13, &(true, first[0].1.into())));
    assert!(long[1..].iter().all(|(_, text)| text.starts_with("Adım")));
    // More messages of this chat do not push it out.
    (0..60).for_each(|i| history.add(false, &format!("Yeni {i}")));
    assert_eq!(history.rows[0].1, first[0].1);
    assert_eq!(change(&history, "").total, 1202 + 60);
}
#[test]
fn of_a_very_long_chat_nobody_claims_to_know_all_messages() {
    let first = [(true, "Kargo paneli yap"), (false, "Başladım.")];
    let offer = change(&kept("huge", &first, 3000), "");
    assert!(offer.total > 100 && offer.total < 3002);
    assert_eq!(offer.stays(), format!("en az {} kayıt", offer.left_out()));
    assert!(offer.transfer.prefix.contains("değil, en az "));
}
#[test]
fn a_first_request_that_is_there_is_not_kept_twice() {
    let short = kept(
        "short",
        &[(true, "\nKargo paneli yap\n"), (false, "Tamam")],
        4,
    );
    assert_eq!(short.rows.len(), 6);
    let rows = [(true, "Kargo paneli yap"), (false, "Yaptım.")];
    let sent = Transfer::preview(Connection::Codex, String::new(), None, 0, 2, |i| rows[i]);
    let carried = format!("{}Rengi değiştir", sent.prefix);
    let short = kept("carried", &[(true, &carried), (false, "Tamam")], 4);
    let first = short.rows.iter().filter(|(_, text)| text == rows[0].1);
    assert_eq!(first.count(), 1);
}
#[test]
fn a_summary_in_several_quotes_is_one_entry_of_the_picker() {
    let mut history = History::default();
    history.add(true, &recap("satır"));
    let mut offer = change(&history, "");
    assert!(offer.transfer.count > 1);
    assert_eq!(offer.left_out(), 0);
    let quotes = offer.transfer.excerpts.iter_mut();
    quotes.for_each(|e| e.selected = false);
    offer.transfer.rebuild();
    assert_eq!(offer.left_out(), 1);
}

fn recap(line: &str) -> String {
    let begin = "This session is being continued from a previous conversation";
    format!("{begin}.\n{}", format!("{line}\n").repeat(1500))
}
fn change(history: &History, draft: &str) -> Offer {
    history.offer(Connection::Codex, String::new(), None, draft)
}
fn holds(history: &mut History, rows: &[(bool, String)]) {
    rows.iter()
        .for_each(|(user, text)| history.add(*user, text))
}
/// A long chat with a summary of Claude in it, 26 messages.
fn talk() -> Vec<(bool, String)> {
    let row = |n| (n % 2 == 0, format!("Mesaj {n:02}."));
    let mut rows: Vec<_> = (0..25).map(row).collect();
    rows[0].1 = "Kargo paneli yap.".into();
    rows.insert(9, (true, recap("özet satırı")));
    rows
}
/// Counts what the message really holds of all that was said, each once.
fn tells(offer: &Offer, all: &[(bool, String)]) {
    let text = &offer.transfer.prefix;
    let words = |text: &str| match text.starts_with("This session") {
        true => text.lines().nth(1).unwrap().to_owned(),
        false => quote(text),
    };
    let missing = all.iter().filter(|(_, said)| !text.contains(&words(said)));
    let missing = missing.count();
    assert_eq!(offer.left_out(), missing, "{text}");
    let note = format!("değil, {missing} mesaj burada yok.]");
    assert_eq!(text.contains(&note), missing > 0, "{note} {text}");
    assert_eq!(text.matches("Önceki konuşmadan alıntılar").count(), 1);
    for (_, said) in all.iter().filter(|(_, said)| !said.starts_with("This")) {
        assert!(text.matches(&quote(said)).count() <= 1, "{said}")
    }
}

#[test]
fn a_third_assistant_hears_what_was_said_before_the_first_change() {
    let mut all = talk();
    let mut history = History::default();
    holds(&mut history, &all);
    for words in ["Rengi değiştir.", "Testleri çalıştır.", "Yayınla."] {
        let offer = change(&history, words);
        tells(&offer, &all);
        let (sent, after) = offer.taken(false).unwrap();
        assert!(sent.ends_with(&format!("Yeni mesajım\n{words}")));
        history = after;
        history.add(true, &sent);
        history.add(false, &format!("Oldu: {words}"));
        all.extend([(true, words.into()), (false, format!("Oldu: {words}"))]);
        let offer = change(&history, "");
        tells(&offer, &all);
        for there in ["Kargo paneli yap.", "özet satırı", words, "Oldu: "] {
            assert!(offer.transfer.prefix.contains(there), "{there}")
        }
    }
}
#[test]
fn every_assistant_can_take_over() {
    let names = ["claude", "codex", "agy", "opencode"].map(|name| target(name).unwrap());
    let own = Connection::LocalAcp(Profile::OpenCode);
    assert_eq!(names, [Connection::Claude, Connection::Codex, AGY, own]);
    assert!(target("yok").is_err());
}
#[test]
fn quotes_that_were_sent_without_a_word_go_on_too() {
    let mut all = talk();
    let mut history = History::default();
    holds(&mut history, &all);
    let (sent, after) = change(&history, "").taken(false).unwrap();
    history = after;
    history.add(true, sent.trim());
    history.add(false, "Ne yapayım?");
    all.push((false, "Ne yapayım?".into()));
    tells(&change(&history, ""), &all);
}
#[test]
fn a_draft_whose_quotes_were_deleted_by_hand_leaves_only_the_words() {
    let mut history = History::default();
    let all = talk();
    holds(&mut history, &all);
    let (sent, mut history) = change(&history, "Devam.").taken(false).unwrap();
    // The line that says what is missing stayed.
    let quote = |line: &&str| line.contains(" · \"") && !line.contains("Huddlemux notu");
    let left: Vec<_> = sent.lines().filter(|line| !quote(line)).collect();
    assert_eq!(left.len(), 4);
    let offer = change(&history, &left.join("\n"));
    assert_eq!(
        (offer.words.as_str(), offer.left_out()),
        ("Devam.", all.len())
    );
    history.add(true, &left.join("\n"));
    assert_eq!(history.rows, [(true, "Devam.".into())]);
    assert_eq!(change(&history, "").left_out(), all.len());
}
#[test]
fn a_second_change_before_the_first_message_keeps_the_quotes_and_the_draft() {
    let all = talk();
    let mut first = History::default();
    holds(&mut first, &all);
    for words in ["", "Rengi değiştir.\nSonra dur."] {
        let (mut draft, mut history) = change(&first, words).taken(false).unwrap();
        for _ in 0..3 {
            let offer = change(&history, &draft);
            tells(&offer, &all);
            assert!(offer.transfer.prefix.contains("özet satırı"));
            // Who goes on without the history takes only the own words along.
            assert_eq!(offer.taken(true).unwrap().0, words);
            (draft, history) = offer.taken(false).unwrap();
            assert!(draft.ends_with(&format!("Yeni mesajım\n{words}")));
        }
        // The quotes were deleted by hand. Nobody has heard of the messages then.
        let offer = change(&history, "Baştan.");
        assert_eq!((offer.transfer.count, offer.left_out()), (0, all.len()));
        assert_eq!(offer.taken(false).unwrap().0, "Baştan.");
    }
}
#[test]
fn a_chat_with_quotes_that_was_opened_again_hands_them_on() {
    let old = talk();
    for with in [Connection::Codex, Connection::Claude, AGY] {
        for more in [1, 5, 40] {
            let mut first = History::default();
            holds(&mut first, &old);
            let (sent, _) = change(&first, "Rengi değiştir.").taken(false).unwrap();
            let row = |n| (n % 2 == 0, format!("Sonra {n:02}."));
            let later = (1..=more).map(row);
            let log: Vec<_> = [(true, sent)].into_iter().chain(later.clone()).collect();
            let history = Log::new(&format!("again-{more}"), with, &log).opened();
            let words = [(true, "Rengi değiştir.".to_owned())];
            let all: Vec<_> = old.iter().cloned().chain(words).chain(later).collect();
            let offer = change(&history, "");
            tells(&offer, &all);
            let last = format!("Sonra {more:02}.");
            for there in ["Kargo paneli yap.", "özet satırı", "Rengi değiştir.", &last] {
                let text = &offer.transfer.prefix;
                assert!(text.contains(there), "{} {more} {there}", with.label())
            }
        }
    }
}
#[test]
fn what_was_held_back_or_taken_out_does_not_come_back_by_itself() {
    let mut history = History::default();
    let mut all = vec![
        (true, "Kargo paneli yap.".to_owned()),
        (false, "password=PRIVATE".into()),
        (true, "Bunu kimse duymasın.".into()),
        (false, "Tamam.".into()),
    ];
    holds(&mut history, &all);
    let mut offer = change(&history, "Devam.");
    let quotes = offer.transfer.excerpts.iter_mut();
    let own = quotes.filter(|e| e.text.contains("duymasın"));
    own.for_each(|e| e.selected = false);
    offer.transfer.rebuild();
    assert_eq!(offer.left_out(), 2);
    let (sent, unasked) = offer.taken(false).unwrap();
    let mut asked = unasked.clone();
    asked.add(true, &sent);
    all.push((true, "Devam.".into()));
    for (history, draft, all) in [(&unasked, &*sent, &all[..4]), (&asked, "", &all[..])] {
        let offer = change(history, draft);
        tells(&offer, all);
        let quotes = &offer.transfer.excerpts;
        let held = |text: &str| text.contains("PRIVATE") || text.contains("duymasın");
        assert!(quotes.len() >= 2 && !quotes.iter().any(|e| held(&e.text)));
    }
}
#[test]
fn a_message_that_is_sent_again_after_an_error_is_there_once() {
    let mut all = talk();
    let mut history = History::default();
    holds(&mut history, &all);
    let (sent, after) = change(&history, "Rengi değiştir.").taken(false).unwrap();
    history = after;
    history.add(true, &sent);
    // The quota was used up. The message is back in the box, and somebody else shall do it.
    let offer = change(&history, &sent);
    tells(&offer, &all);
    let (again, _) = offer.taken(false).unwrap();
    assert_eq!(again.matches("Rengi değiştir.").count(), 1);
    // Or the same one after a while.
    history.add(true, &sent);
    history.add(false, "Oldu.");
    all.extend([(true, "Rengi değiştir.".into()), (false, "Oldu.".into())]);
    tells(&change(&history, ""), &all);
}
#[test]
fn a_long_talk_after_a_change_leaves_the_summary_and_counts_all_messages() {
    let mut all = talk();
    let mut history = History::default();
    holds(&mut history, &all);
    let (sent, after) = change(&history, "Rengi değiştir.").taken(false).unwrap();
    history = after;
    history.add(true, &sent);
    all.push((true, "Rengi değiştir.".into()));
    let later: Vec<_> = (0..90)
        .map(|n| (n % 2 == 1, format!("Sonra {n:02}.")))
        .collect();
    holds(&mut history, &later);
    all.extend(later);
    let offer = change(&history, "");
    tells(&offer, &all);
    for there in ["Kargo paneli yap.", "özet satırı", "Sonra 89."] {
        assert!(offer.transfer.prefix.contains(there), "{there}")
    }
}
