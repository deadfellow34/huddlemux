//! The look that starts by itself after a turn on another computer costs the user nothing.
use super::{
    far::{far, from},
    *,
};
use crate::{ssh::Link, worker::Output};
use huddlemux_core::connection::{Connection, Profile};
use serde_json::json;
use std::cell::Cell;

fn own(msg: &Msg) -> bool {
    matches!(msg, Msg::Worked(..) | Msg::Ssh(_))
}
/// A computer with one change and one staged file.
fn changed() -> Project {
    let p = Project::shared();
    p.write("alt/b.txt", "hazır\n");
    p.git(&["add", "alt/b.txt"]);
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p
}
fn page(a: &App) -> &Repo {
    &a.current().far
}
fn working(a: &App) -> bool {
    a.current().ssh.as_ref().unwrap().working
}
/// The messages that were sent in all chats.
fn sent(a: &App) -> Vec<&str> {
    let docs = a.tabs.iter().flat_map(|t| &t.docs).filter(|d| d.user);
    docs.map(|d| d.raw.trim()).collect()
}
fn write(a: &mut App, words: &str) {
    a.tab().draft = Content::with_text(words);
    let _ = a.update(Msg::Minute);
}
/// Enter in the chat, with these words in the box.
fn enter(a: &mut App, words: &str) {
    let _ = a.update(Msg::Page(Page::Chat));
    write(a, words);
    let _ = a.update(Msg::Send);
}

#[test]
fn what_was_pressed_when_a_turn_ends_is_shown() {
    let p = Project::shared();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.commit("Yazıyı düzelt");
    let mut a = far(&p);
    super::there::knows_less(&mut a);
    send(&mut a, Call::Pane(Pane::Past));
    let id = page(&a).past[1].id.clone();
    let shown = a.update(Call::Commit(id).into());
    p.write("a.txt", "dört\n");
    p.commit("Dördü ekle");
    let _ = a.far_ends();
    run(&mut a, shown, own);
    assert!(sees(&a, "b.txt") && !sees(&a, "Okunuyor…"));
    assert_eq!(page(&a).past.len(), 3, "the page has looked after that");
    // Neither does the button that reads again take the lines away.
    let id = page(&a).past[1].id.clone();
    let shown = a.update(Call::Commit(id).into());
    let _ = a.update(Call::Look.into());
    run(&mut a, shown, own);
    assert!(sees(&a, "iki buçuk") && !sees(&a, "Okunuyor…"));
    // What waits for the answer before it is not forgotten.
    p.write("a.txt", "beş\n");
    send(&mut a, Call::Pane(Pane::Changes));
    let first = a.update(Msg::Work("/diff -- a.txt".into()));
    let _ = a.update(Msg::Work("/review codex --select --all".into()));
    let _ = a.far_ends();
    run(&mut a, first, own);
    assert!(sees(&a, "Codex için satır seç") && !working(&a));
}

#[test]
fn an_answer_stays_while_somebody_reads_it() {
    let p = changed();
    let mut a = far(&p);
    send(&mut a, Msg::Work("/diff --all".into()));
    assert!(sees(&a, "iki buçuk") && sees(&a, "hazır"));
    p.write("a.txt", "dört\n");
    p.write("c.js", "let c;\n");
    let look = a.far_ends();
    run(&mut a, look, own);
    assert!(sees(&a, "iki buçuk") && !sees(&a, "dört"));
    assert!(sees(&a, "c.js"), "the list is renewed all the same");
    // The lines of a file are those of the look and not of the old answer.
    let _ = a.update(Call::Open("a.txt".into()).into());
    assert!(sees(&a, "dört") && !sees(&a, "iki buçuk") && !working(&a));
    // It is there as well when the page was closed meanwhile.
    send(&mut a, Msg::Work("/diff --staged".into()));
    let _ = a.update(Msg::Page(Page::Chat));
    open(&mut a);
    assert!(sees(&a, "Hazırlananlar") && !sees(&a, "dört"));
    // A list that is newer than the lines of the last look asks for them again.
    let _ = a.update(Msg::Page(Page::Chat));
    p.write("a.txt", "beş\n");
    send(&mut a, Msg::Work("/diff --staged".into()));
    send(&mut a, Call::Open("a.txt".into()));
    assert!(sees(&a, "beş") && !sees(&a, "dört"));
}

#[test]
fn an_answer_that_is_gone_makes_room_for_the_page() {
    let p = changed();
    let mut a = far(&p);
    send(&mut a, Msg::Work("/diff --staged".into()));
    let _ = a.update(Msg::Page(Page::Chat));
    // A new connection begins without the answers of the one before.
    (a.tab().git, a.tab().patch) = Default::default();
    open(&mut a);
    assert!(sees(&a, "iki buçuk") && !sees(&a, "Commit edilecek değişiklik yok."));
    // A chat with another assistant takes the answer along, and this one stays.
    send(&mut a, Msg::Work("/diff --staged".into()));
    let _ = a.update(Msg::Page(Page::Chat));
    let queue = &mut a.tab().followups.queue;
    queue.add("Testleri de çalıştır".into(), 0).unwrap();
    let id = a.current().id;
    a.ssh_offers(&["claude", "codex"]);
    use crate::transfer::Act;
    let _ = a.update(Msg::Transfer(id, Act::Continue(Connection::Codex)));
    let _ = a.update(Msg::Transfer(id, Act::LeaveQueue));
    let _ = a.update(Msg::Transfer(id, Act::Go(false)));
    assert_ne!(a.current().id, id);
    let _ = a.update(Msg::Focus(id));
    assert!(a.current().followups.queue.paused);
    open(&mut a);
    assert!(sees(&a, "iki buçuk") && !sees(&a, "Commit edilecek değişiklik yok."));
}

#[test]
fn an_older_ortak_there_leaves_an_answer_as_well() {
    let p = changed();
    let mut a = from(&p, true);
    send(&mut a, Call::Pane(Pane::Past));
    assert!(sees(&a, "Git çıktısı"));
    send(&mut a, Msg::Work("/diff --staged".into()));
    let look = a.far_ends();
    run(&mut a, look, own);
    assert!(sees(&a, "Hazırlananlar") && !sees(&a, "Git çıktısı"));
}

#[test]
fn what_was_pressed_during_the_look_comes_before_a_waiting_message() {
    let p = changed();
    let mut a = far(&p);
    let queue = &mut a.tab().followups.queue;
    queue.add("Testleri de çalıştır".into(), 0).unwrap();
    let look = a.far_ends();
    a.tab().followups.ready = true;
    let _ = a.update(Msg::Work("/diff --staged".into()));
    // Only the answer to the look is here.
    let more = Cell::new(true);
    run(&mut a, look, |msg| own(msg) && more.replace(false));
    assert!(working(&a) && sent(&a).is_empty());
    a.tab().ssh.as_mut().unwrap().working = false;
    let _ = a.update(Msg::Minute);
    assert_eq!(sent(&a), ["Testleri de çalıştır"]);
}

#[test]
fn a_message_written_during_the_look_goes_out_after_it() {
    let p = changed();
    let mut a = far(&p);
    let look = a.far_ends();
    enter(&mut a, "Testleri");
    let _ = a.update(Msg::Send);
    assert!(sent(&a).is_empty() && a.current().error.is_empty());
    assert!(sees(&a, "Git bilgisi okunuyor, bitince mesajın gidecek"));
    // It goes as it stands in the box by then, and once.
    write(&mut a, "Testleri de çalıştır");
    run(&mut a, look, own);
    assert_eq!(sent(&a), ["Testleri de çalıştır"]);
    assert!(a.current().draft.text().trim().is_empty());
    let _ = a.update(Msg::Minute);
    assert_eq!(sent(&a).len(), 1);
    assert!(!sees(&a, "Git bilgisi okunuyor"));

    // The same for one that is tried again.
    let (id, turn) = (a.current().id, a.current().turn);
    assert!(a.current().retries(turn), "the computer there takes none");
    let _ = a.update(Msg::Page(Page::Git));
    a.tab().ssh.as_mut().unwrap().working = false;
    let look = a.far_ends();
    let _ = a.update(Msg::Page(Page::Chat));
    write(&mut a, "Sonraki iş");
    let _ = a.update(Msg::Retry(id, turn));
    assert_eq!(a.current().turn, turn);
    run(&mut a, look, own);
    assert_eq!(a.current().turn, turn + 1);
    assert_eq!(sent(&a), ["Testleri de çalıştır"]);
    assert_eq!(a.current().draft.text().trim(), "Sonraki iş");
}

#[test]
fn a_message_that_was_given_up_during_the_look_does_not_go_out() {
    let p = changed();
    let begun = |words: &str| {
        let mut a = far(&p);
        let look = a.far_ends();
        enter(&mut a, words);
        (a, look)
    };
    // Its words were deleted, and new ones are not finished yet.
    let (mut a, look) = begun("Testleri çalıştır");
    write(&mut a, "");
    assert!(!sees(&a, "Git bilgisi okunuyor"));
    write(&mut a, "Yarım");
    run(&mut a, look, own);
    assert!(sent(&a).is_empty() && a.current().error.is_empty());
    assert_eq!(a.current().draft.text().trim(), "Yarım");
    // It has become a command.
    let (mut a, look) = begun("Testleri çalıştır");
    write(&mut a, "/hud");
    run(&mut a, look, own);
    assert!(sent(&a).is_empty() && sees(&a, "Mesajın gönderilmedi"));
    // Another chat is open.
    let (mut a, look) = begun("Testleri çalıştır");
    let id = a.current().id;
    let _ = a.update(Msg::New(Connection::Claude));
    assert_ne!(a.current().id, id);
    run(&mut a, look, own);
    assert!(sent(&a).is_empty() && a.current().error.is_empty());
    let _ = a.update(Msg::Focus(id));
    assert_eq!(a.current().draft.text().trim(), "Testleri çalıştır");
    assert!(sees(&a, "Mesajın gönderilmedi"));
    // The connection has ended.
    let (mut a, look) = begun("Testleri çalıştır");
    assert!(sees(&a, "Git bilgisi okunuyor"));
    a.ssh.links.values().for_each(|l| l.pipe.close());
    run(&mut a, look, own);
    let _ = a.update(Msg::Minute);
    assert!(sent(&a).is_empty() && a.current().ssh.as_ref().unwrap().lost);
    assert!(!sees(&a, "Git bilgisi okunuyor"));
    assert_eq!(a.current().draft.text().trim(), "Testleri çalıştır");
}

#[test]
fn an_answer_from_a_card_that_cannot_wait_for_git_any_more_comes_into_the_box() {
    let p = changed();
    let begun = |words: &str| {
        let mut a = far(&p);
        let look = a.far_ends();
        let _ = a.update(Msg::Page(Page::Chat));
        write(&mut a, "Yarım");
        // The card is gone by now, so these words stand nowhere else.
        let (waits, _) = a.say(words.into());
        assert!(waits && sent(&a).is_empty() && a.current().error.is_empty());
        assert_eq!(a.current().draft.text().trim(), "Yarım");
        (a, look)
    };
    let kept = "Rust olsun\n\nYarım";
    // Another chat is open.
    let (mut a, look) = begun("Rust olsun");
    let id = a.current().id;
    let _ = a.update(Msg::New(Connection::Claude));
    run(&mut a, look, own);
    let _ = a.update(Msg::Focus(id));
    assert_eq!(a.current().draft.text().trim(), kept);
    // The connection has ended.
    let (mut a, look) = begun("Rust olsun");
    a.ssh.links.values().for_each(|l| l.pipe.close());
    run(&mut a, look, own);
    let _ = a.update(Msg::Minute);
    assert!(sent(&a).is_empty() && a.current().ssh.as_ref().unwrap().lost);
    assert_eq!(a.current().draft.text().trim(), kept);
    // The message in the box is sent as well: they go together, and once.
    let (mut a, look) = begun("Rust olsun");
    let _ = a.update(Msg::Send);
    run(&mut a, look, own);
    assert_eq!(sent(&a), [kept]);
    // Two answers, one after the other.
    let (mut a, look) = begun("Rust olsun");
    assert!(a.say("Test de yaz".into()).0);
    run(&mut a, look, own);
    assert_eq!(sent(&a), ["Rust olsun\n\nTest de yaz"]);
    assert_eq!(a.current().draft.text().trim(), "Yarım");
}

#[test]
fn enter_says_why_a_message_cannot_wait_for_git() {
    let p = changed();
    let mut a = far(&p);
    // What was asked for changes something there.
    let undo = a.update(Msg::Work("/undo a.txt".into()));
    enter(&mut a, "Testleri çalıştır");
    assert!(sees(&a, "Önceki istek sürüyor. Bitince yeniden gönder"));
    run(&mut a, undo, own);
    assert!(sent(&a).is_empty() && a.current().approval.is_some());
    // Another message comes first.
    let mut a = far(&p);
    let queue = &mut a.tab().followups.queue;
    queue.add("Sıradaki".into(), 0).unwrap();
    let look = a.far_ends();
    a.tab().followups.ready = true;
    enter(&mut a, "Testleri çalıştır");
    assert!(sees(&a, "Önce sıradaki mesaj gidecek."));
    run(&mut a, look, own);
    assert_eq!(sent(&a), ["Sıradaki"]);
    assert_eq!(a.current().draft.text().trim(), "Testleri çalıştır");
}

#[test]
fn a_model_picked_during_the_look_does_not_hold_the_queue() {
    let p = changed();
    let mut a = far(&p);
    let queue = &mut a.tab().followups.queue;
    queue.add("Sıradaki".into(), 0).unwrap();
    let look = a.far_ends();
    a.tab().followups.ready = true;
    let _ = a.update(Msg::Page(Page::Chat));
    let _ = a.update(Msg::Pick("model".into(), "opus".into()));
    run(&mut a, look, own);
    assert_eq!(a.current().chat.model.as_deref(), Some("opus"));
    assert_eq!(sent(&a), ["Sıradaki"]);
}

#[test]
fn a_message_stays_when_the_model_picked_for_it_was_refused_or_stopped() {
    let p = changed();
    for (stopped, end) in [
        (false, Err(String::new())),
        (true, Err(String::new())),
        (true, Ok(())),
    ] {
        let mut a = far(&p);
        a.tab().chat.connection = Connection::LocalAcp(Profile::OpenCode);
        let there = |l: &mut Link| l.providers = json!([{"bin":"opencode","installed":true}]);
        a.ssh.links.values_mut().for_each(there);
        let look = a.far_ends();
        let _ = a.update(Msg::Page(Page::Chat));
        let _ = a.update(Msg::Pick("model".into(), "hizli".into()));
        enter(&mut a, "Testleri çalıştır");
        assert!(sees(&a, "bitince mesajın gidecek"));
        // The choice is on its way after the answer to the look.
        let more = Cell::new(true);
        run(&mut a, look, |msg| own(msg) && more.replace(false));
        assert!(a.current().busy && sent(&a).is_empty());
        a.tab().cancelled = stopped;
        let chat = Box::new(a.current().chat.clone());
        a.tab().apply_output(Output::Done(chat, end));
        let _ = a.update(Msg::Minute);
        assert!(sent(&a).is_empty() && !sees(&a, "bitince mesajın gidecek"));
        assert_eq!(a.current().draft.text().trim(), "Testleri çalıştır");
        assert_eq!(sees(&a, "Asistana ulaşılamadı."), !stopped);
        assert_eq!(sees(&a, "Mesajın gönderilmedi"), stopped);
    }
}

#[test]
fn an_answer_about_git_counts_after_a_terminal_there_began_a_turn() {
    let p = changed();
    let mut a = far(&p);
    let look = a.far_ends();
    a.tab().turn += 1;
    run(&mut a, look, own);
    assert!(!working(&a));
}

#[test]
fn a_change_that_failed_there_is_told_in_the_chat() {
    let p = changed();
    let mut a = far(&p);
    send(&mut a, Msg::Work("/undo -h 1 a.txt".into()));
    let (id, key) = (
        a.current().id,
        a.current().approval.as_ref().expect("a question").0,
    );
    p.write("a.txt", "dört\n");
    let undo = a.update(Msg::Decide(id, key, true));
    let _ = a.update(Msg::Page(Page::Chat));
    run(&mut a, undo, own);
    assert_eq!(p.read("a.txt"), "dört\n");
    let why = a.current().error.clone();
    assert!(a.page == Page::Chat && !why.is_empty() && sees(&a, &why));
    // Whoever is still on the page reads it there.
    let _ = a.update(Msg::Dismiss);
    open(&mut a);
    send(&mut a, Msg::Work("/undo -h 1 a.txt".into()));
    let key = a.current().approval.as_ref().expect("a question").0;
    p.write("a.txt", "beş\n");
    send(&mut a, Msg::Decide(id, key, true));
    assert!(a.page == Page::Git && sees(&a, &why));
    assert!(a.current().error.is_empty());
}
