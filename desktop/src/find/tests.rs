//! The bar against real chats: what is drawn is what was counted, and every
//! place can be reached.
use super::*;
use crate::{
    prose::{Page, Place as At},
    testing::Window,
    worker::Output,
};
use huddlemux_core::{chat::Message, model::Provider};
use iced::keyboard::key::Named;

fn app(messages: &[(bool, &str)]) -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    for &(user, text) in messages {
        t.add_doc(Doc::new(user, text.into()))
    }
    let _ = a.update(Ask::Open.into());
    a
}
fn look_for(a: &mut App, text: &str) {
    let _ = a.update(Ask::Text(text.into()).into());
}
fn step(a: &mut App, older: bool) {
    let _ = a.update(Ask::Step(older).into());
}
fn bar(a: &App) -> &Find {
    a.current().find.as_ref().expect("an open bar")
}
/// Which place of how many, and the message it is in.
fn at(a: &App) -> (usize, usize, usize) {
    let (find, docs) = (bar(a), &a.current().docs);
    let here = find.here.expect("a place");
    let doc = docs.iter().position(|d| d.key == here.key).unwrap();
    (find.number().unwrap(), find.total(), doc)
}

#[test]
fn what_is_drawn_is_what_was_counted() {
    let text = "# Kargo başlığı\n\nBir **kar**go ve `kargo.py` ile [kargo](https://ornek.dev).\n\n\
        - kargo\n  1. iç kargo\n\n  ```sh\n  kargo\n  ```\n- [x] KARGO\n\n\
        > alıntı kargo\n\n\
        | kargo | b |\n|---|---|\n| 1 | kargo |\n| kargo kargo | 2 |\n\n\
        ![kargo resmi](a.png)\n\n---\n\n```py\nkargo = 1  # kargo\n```\n";
    let doc = Doc::new(false, text.into());
    let items = doc.pieces[0].items(&doc.raw);
    let words = Words::new("kargo");
    let counted = words.count(&joined(&prose::read(items, Ink::new(true))));
    assert_eq!(counted, 16);
    for here in [None, Some(0), Some(counted - 1)] {
        let sought = Sought::new(&words, here);
        let page = Page::new(Ink::new(true), 16., 736., At::Chat(0), &doc);
        let _: El = page.seek(Some(sought.clone())).view(items);
        assert_eq!(sought.met(), counted);
    }
}

#[test]
fn the_newest_place_comes_first() {
    let mut a = app(&[
        (true, "Ödeme sorusu"),
        (false, "Ödeme alındı. ödeme!"),
        (true, "Başka soru"),
        (false, "Son ODEME yanıtı"),
    ]);
    assert!(bar(&a).number().is_none());
    look_for(&mut a, "ödeme");
    assert_eq!(at(&a), (1, 4, 3));
    let mut seen = Vec::new();
    for _ in 0..4 {
        step(&mut a, true);
        seen.push(at(&a))
    }
    assert_eq!(seen, [(2, 4, 1), (3, 4, 1), (4, 4, 0), (1, 4, 3)]);
    step(&mut a, false);
    assert_eq!(at(&a), (4, 4, 0));
    step(&mut a, false);
    assert_eq!(at(&a), (3, 4, 1));
    // More letters keep the reader near the place.
    look_for(&mut a, "ödeme!");
    assert_eq!(at(&a), (1, 1, 1));
    look_for(&mut a, "yok");
    assert!(bar(&a).here.is_none() && bar(&a).total() == 0);
    step(&mut a, true);
    look_for(&mut a, " ");
    assert_eq!(bar(&a).total(), 0);
}

#[test]
fn new_messages_change_the_count_but_not_the_place() {
    let mut a = app(&[(true, "liman"), (false, "liman limanı")]);
    look_for(&mut a, "liman");
    step(&mut a, true);
    assert_eq!(at(&a), (2, 3, 1));
    let t = a.tab();
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("Hangi liman?".into(), None);
    t.apply_output(Output::Delta("Büyük lim".into()));
    let _ = a.update(Msg::Minute);
    assert_eq!(at(&a), (3, 4, 1));
    a.tab().apply_output(Output::Delta("an.".into()));
    let _ = a.update(Msg::Minute);
    assert_eq!(at(&a), (4, 5, 1));
}

#[test]
fn an_answered_question_is_found_in_both_of_its_parts() {
    let mut a = app(&[]);
    let t = a.tab();
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("Başla".into(), None);
    let d = t.docs.last_mut().unwrap();
    d.replied("Hangi liman, iç liman mı?", "Dış liman");
    look_for(&mut a, "liman");
    assert_eq!(at(&a), (1, 3, 1));
    // The counted places are the ones that are drawn.
    let (mut w, mut marks) = (Window::new(), 0);
    w.texts(&a);
    for _ in 0..3 {
        step(&mut a, true);
        w.texts(&a);
        let sought = a.sought(1, 0).expect("words in the reply");
        marks = marks.max(sought.marks(&a.current().docs[1].pieces[0].text).len())
    }
    assert_eq!(marks, 3);
}

#[test]
fn what_is_folded_over_a_place_opens() {
    let mut long = "satır\n".repeat(30);
    long.push_str("iğne");
    // An old turn of three messages, a long question, and a turn of this
    // window whose remarks are folded away.
    let mut a = app(&[
        (true, "soru"),
        (false, "ilk iğne"),
        (false, "orta"),
        (false, "son"),
        (true, &long),
        (false, "yanıt"),
    ]);
    let t = a.tab();
    t.turn = 7;
    t.begin_attempt("işi yap".into(), None);
    let d = t.docs.last_mut().unwrap();
    d.append("Önce iğne ararım.");
    let read = huddlemux_core::stream::Tool {
        id: "1".into(),
        kind: "Read".into(),
        status: "completed".into(),
        ..Default::default()
    };
    d.attempt.as_mut().unwrap().step(&read);
    d.append("\n\nBitti.");
    t.attempt().unwrap().finish(false, false, false);
    let _ = a.update(Msg::Minute);
    assert!(a.current().hidden(1));
    let turn = |a: &App| {
        a.current()
            .docs
            .last()
            .unwrap()
            .attempt
            .as_ref()
            .unwrap()
            .expanded
    };
    look_for(&mut a, "iğne");
    assert_eq!(at(&a), (1, 3, 7));
    assert_eq!(turn(&a), Some(true));
    step(&mut a, true);
    assert_eq!(at(&a), (2, 3, 4));
    assert!(a.current().docs[4].open);
    step(&mut a, true);
    assert_eq!(at(&a), (3, 3, 1));
    assert!(!a.current().hidden(1));
    // A short question has nothing to unfold.
    look_for(&mut a, "soru");
    assert!(!a.current().docs[0].open);
}

#[test]
fn a_long_block_turns_to_the_page_with_the_words() {
    let code: String = (0..900).map(|n| format!("satir_{n}\n")).collect();
    let mut a = app(&[(false, &format!("Kod:\n\n```\na\n```\n\n```\n{code}```"))]);
    look_for(&mut a, "satir_500");
    let d = &a.current().docs[0];
    assert_eq!(d.code_offset.get(&(first_block(0) + 1)), Some(&480));
    look_for(&mut a, "satir_1");
    // The newest of them is satir_199.
    assert_eq!(at(&a).1, 111);
    let d = &a.current().docs[0];
    assert_eq!(d.code_offset.get(&(first_block(0) + 1)), Some(&160));
}

#[test]
fn older_messages_are_read_until_the_words_stand_in_one() {
    let line = |kind: &str, text: &str| {
        format!(r#"{{"type":"event_msg","payload":{{"type":"{kind}","message":"{text}"}}}}"#)
    };
    let filler = format!(r#"{{"type":"tool","payload":"{}"}}"#, "x".repeat(4 << 20));
    let log = [
        line("user_message", "en eski iğne"),
        line("agent_message", "**iğ**ne burada"),
        filler.clone(),
        line("user_message", "ortadaki soru"),
        line("agent_message", "ortadaki yanıt"),
        filler,
        line("user_message", "son soru"),
        line("agent_message", "son yanıt"),
    ]
    .join("\n");
    let file = std::env::temp_dir().join(format!("ortak-find-{}.jsonl", std::process::id()));
    std::fs::write(&file, &log).unwrap();
    let mut chat = Chat::new(Provider::Codex, None).unwrap();
    chat.source = Some(file.clone());
    let (docs, end) = past::read(&file, &chat, None).unwrap();
    let end = end.expect("older messages");
    let mut a = app(&[]);
    let t = a.tab();
    (t.chat, t.end) = (chat.clone(), Some(end));
    t.put_before(docs);
    let here = t.docs.len();
    look_for(&mut a, "iğne");
    assert!(bar(&a).looking);
    // What the worker does.
    let words = Words::new("iğne");
    let id = a.current().id;
    let turn = bar(&a).turn.load(Ordering::Relaxed);
    let found = look_back(&chat, end, &words, || true).unwrap();
    let none = look_back(&chat, end, &Words::new("samanlık"), || true);
    let none = none.unwrap().unwrap();
    assert!(!none.found && none.end.is_none() && !none.skipped.is_empty());
    assert!(look_back(&chat, end, &words, || false).unwrap().is_none());
    std::fs::remove_file(&file).unwrap();
    // One that is no longer wanted changes nothing.
    let _ = a.update(Ask::Older(id, turn + 1, end, Ok(found.clone())).into());
    assert_eq!(a.current().docs.len(), here);
    let _ = a.update(Ask::Older(id, turn, end, Ok(found)).into());
    assert_eq!(a.current().docs.len(), here + 4);
    // Not in the raw text: the words are partly bold.
    assert_eq!(at(&a), (1, 2, 1));
    assert!(!bar(&a).looking);
    step(&mut a, true);
    assert_eq!(at(&a), (2, 2, 0));
    let message = |text: &str| Message {
        text: text.into(),
        ..Default::default()
    };
    let doc = Doc::from_message(message("**iğ**ne"));
    assert_eq!(text_of(&doc), format!("igne{BREAK}"));
}

#[test]
fn reopening_search_ignores_the_cancelled_workers_result() {
    let mut a = app(&[(true, "latest")]);
    let t = a.tab();
    t.end = Some(500);
    t.chat.source = Some("/proje/yok.jsonl".into());
    let id = t.id;
    look_for(&mut a, "old search");
    let old = bar(&a).turn.load(Ordering::Relaxed);
    let _ = a.update(Ask::Close.into());
    let _ = a.update(Ask::Open.into());
    look_for(&mut a, "new search");
    assert!(bar(&a).looking);
    a.popup = Some(crate::app::Popup::Message(0));
    let _ = a.update(Ask::Older(id, old, 500, Ok(None)).into());
    assert!(bar(&a).looking && !bar(&a).done);
    assert!(a.popup.is_some());
}

#[test]
fn nothing_older_is_said_once_and_then_the_way_goes_around() {
    let mut a = app(&[(true, "bir iğne"), (false, "iki iğne")]);
    let t = a.tab();
    t.end = Some(500);
    t.chat.source = Some("/proje/yok.jsonl".into());
    let id = t.id;
    look_for(&mut a, "iğne");
    step(&mut a, true);
    assert_eq!(at(&a), (2, 2, 0));
    step(&mut a, true);
    assert!(bar(&a).looking);
    let turn = bar(&a).turn.load(Ordering::Relaxed);
    let _ = a.update(Ask::Older(id, turn, 500, Ok(None)).into());
    assert_eq!(at(&a), (2, 2, 0));
    assert!(!bar(&a).looking && bar(&a).done);
    step(&mut a, true);
    assert_eq!(at(&a), (1, 2, 1));
}

#[test]
fn keys_in_the_field_go_from_place_to_place() {
    let mut a = app(&[(true, "bir iğne"), (false, "iki iğne"), (true, "üç iğne")]);
    look_for(&mut a, "iğne");
    let mut w = Window::new();
    let field = iced::widget::Id::new(FIELD);
    w.operate::<()>(
        &a,
        &mut iced::advanced::widget::operation::focusable::focus(field),
    );
    let mut press = |a: &mut App, key, held| {
        let messages = w.key(a, key, held);
        assert!(w.taken);
        for msg in messages {
            let _ = a.update(msg);
        }
        at(a).0
    };
    let none = Modifiers::empty();
    assert_eq!(press(&mut a, Named::Enter, none), 2);
    assert_eq!(press(&mut a, Named::ArrowUp, none), 3);
    assert_eq!(press(&mut a, Named::Enter, Modifiers::SHIFT), 2);
    assert_eq!(press(&mut a, Named::ArrowDown, none), 1);
    // In the message box they mean what they always mean.
    w.focus(&a);
    for msg in w.key(&a, Named::ArrowUp, none) {
        assert!(!matches!(msg, Msg::Find(_)));
        let _ = a.update(msg);
    }
    assert_eq!(at(&a).0, 1);
    // Escape closes the bar before it does anything else.
    let _ = a.update(Msg::Escape);
    assert!(a.current().find.is_none());
}

#[test]
fn source_search_selects_a_url_hidden_by_markdown() {
    let mut a = app(&[(false, "İlk satır\n\n[bağlantı](https://example.org/liman)")]);
    look_for(&mut a, "example.org");
    assert_eq!(bar(&a).total(), 0);
    let _ = a.update(Msg::Select(0));
    look_for(&mut a, "example.org");
    assert_eq!(at(&a), (1, 1, 0));
    assert_eq!(
        a.current().docs[0]
            .selection
            .as_ref()
            .unwrap()
            .selection()
            .as_deref(),
        Some("example.org")
    );
    let _ = a.update(Msg::Select(0));
    assert_eq!(bar(&a).total(), 0);
}

#[test]
fn replacing_a_piece_with_equal_length_refreshes_matches() {
    let mut a = app(&[(false, "metin")]);
    a.tab().docs[0].think("kargo", None);
    look_for(&mut a, "kargo");
    assert_eq!(bar(&a).total(), 1);
    a.tab().docs[0].think("liman", None);
    let _ = a.find_on();
    assert_eq!(bar(&a).total(), 0);
    look_for(&mut a, "liman");
    assert_eq!(bar(&a).total(), 1);
}

#[test]
fn an_expanded_block_stays_on_the_same_message_and_page() {
    let code: String = (0..500).map(|n| format!("satir_{n}\n")).collect();
    let mut a = app(&[(false, &format!("```\n{code}```"))]);
    let key = a.current().docs[0].key;
    look_for(&mut a, "satir_333");
    let _ = a.update(Msg::FullCode(Some((key, 0))));
    assert_eq!(a.current().block_find.at, 333);
    a.tab()
        .put_before(vec![Doc::new(false, "```\nother\n```".into())]);
    let _ = a.update(Ask::CopyBlock(key, 0).into());
    assert!(a.just_copied(crate::toast::Copied::Code(a.current().id, 1, 0)));
    let _ = a.update(Ask::BlockText("satir_381".into()).into());
    assert_eq!(a.current().block_find.at, 381);
    let _ = a.update(Msg::FullCode(None));
    assert_eq!(a.current().docs[1].code_offset[&0], 320);
    let _ = a.update(Msg::FullCode(Some((key, 0))));
    assert_eq!(a.current().block_find.at, 381);
    let _ = a.update(Ask::Line("11".into()).into());
    let _ = a.update(Ask::Jump.into());
    assert_eq!(a.current().block_find.at, 10);
}

#[test]
fn compact_history_keeps_the_same_anchor_across_a_hundred_pages() {
    let mut a = app(&[]);
    let t = a.tab();
    t.fold(false);
    for i in 0..500 {
        t.add_doc(Doc::new(i % 3 == 0, "satır".into()));
    }
    t.follow = false;
    t.scroll = 18000.;
    t.viewport = 600.;
    let first = |t: &Tab| t.docs[t.heights.first(t.scroll, t.viewport)].key;
    let anchor = first(t);
    t.density(true);
    assert_eq!(t.gap(1), 17.);
    assert_eq!(t.gap(2), 8.);
    assert_eq!(first(t), anchor);
    for _ in 0..100 {
        t.put_before(vec![
            Doc::new(true, "soru".into()),
            Doc::new(false, "yanıt".into()),
        ]);
        assert_eq!(first(t), anchor);
    }
    let range = t.visible(600.);
    t.reflow();
    assert_eq!(range, t.visible(600.));
}

#[test]
fn loading_a_skipped_page_splits_the_remaining_offsets() {
    let mut a = app(&[(true, "older"), (true, "newer")]);
    let t = a.tab();
    let key = t.docs[1].key;
    t.skipped_pages.insert(key, vec![900, 700, 500]);
    t.fill_gap(key, 1, vec![Doc::new(true, "middle".into())]);
    assert_eq!(t.skipped_pages[&key], [900]);
    assert_eq!(t.skipped_pages[&t.docs[1].key], [500]);
    assert_eq!(t.docs[1].raw, "middle");
}

#[test]
fn a_search_goes_on_in_the_chat_before_this_one() {
    let mut a = app(&[(true, "soru"), (false, "yanıt")]);
    let t = a.tab();
    t.end = Some(500);
    t.chat.source = Some("/proje/yok.jsonl".into());
    t.earlier = crate::earlier::Earlier::Next(Default::default());
    let id = t.id;
    look_for(&mut a, "iğne");
    let turn = bar(&a).turn.load(Ordering::Relaxed);
    a.popup = Some(crate::app::Popup::Message(0));
    let none = Older {
        docs: past::Page::new(Vec::new()),
        end: None,
        skipped: vec![500, 300],
        found: false,
    };
    let _ = a.update(Ask::Older(id, turn, 500, Ok(Some(none))).into());
    let t = a.current();
    assert!(t.end.is_none());
    assert_eq!(t.skipped_pages.get(&t.docs[0].key), Some(&vec![500, 300]));
    // The place of a message is another one now.
    assert!(a.popup.is_none());
}
