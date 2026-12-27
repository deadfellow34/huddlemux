use super::*;
use crate::{
    app::Doc,
    probes::Probes,
    testing::{WINDOW, Window},
};
use huddlemux_core::connection::Profile;

fn app(rows: &[(bool, &str)]) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    let t = a.tab();
    t.chat.connection = Connection::Codex;
    t.chat.cwd = "/proje".into();
    for (user, text) in rows {
        t.add_doc(Doc::new(*user, (*text).into()))
    }
    a
}
fn act(a: &mut App, act: Act) {
    let _ = a.update(Msg::Transfer(a.current().id, act));
}
fn count(a: &App) -> usize {
    a.current().transfer.as_ref().unwrap().plan.count
}
const TALK: [(bool, &str); 3] = [
    (true, "Önbellek\nekle"),
    (false, "Ekledim."),
    (true, "Teşekkürler"),
];

fn continue_with(a: &mut App, to: Connection) {
    a.menu = Some(crate::app::Menu::Model);
    let row = a
        .picker()
        .unwrap()
        .into_iter()
        .find(|r| r.title == to.label())
        .unwrap();
    let _ = a.update(row.msg);
}

#[test]
fn switching_from_the_model_picker_keeps_history_and_only_shares_reviewed_text() {
    let mut a = app(&TALK);
    let t = a.tab();
    t.chat.id = Some("original".into());
    t.title = "Cache".into();
    t.draft = iced::widget::text_editor::Content::with_text("Continue");
    t.docs[0].at = Some(42);
    t.docs[0].input = Some(3);
    t.docs[0].mark = Some(huddlemux_core::fork::Fork {
        id: "original".into(),
        at: None,
    });
    t.add_doc(Doc::new(true, "password=private".into()));
    t.add_doc(Doc::new(false, "x".repeat(18000)));
    continue_with(&mut a, Connection::Claude);
    let t = a.current();
    assert_eq!(a.tabs.len(), 1);
    assert_eq!(t.chat.connection, Connection::Claude);
    assert!(t.transfer.is_none() && t.chat.id.is_none() && !t.busy);
    assert_eq!(t.title, "Cache");
    assert_eq!(t.docs.len(), 5);
    assert_eq!(t.docs[4].raw.len(), 18000);
    assert_eq!(t.docs[0].at, Some(42));
    assert!(t.docs[0].mark.is_none() && t.docs[0].input.is_none());
    assert_eq!(t.draft.text().trim(), "Continue");
    let carry = t.carry.as_ref().unwrap();
    assert!(!carry.prefix.contains("private"));
    assert_eq!(carry.count, 4);
    let id = t.id;
    let mut w = Window::new();
    w.settle_on(&mut a, "İncele");
    act(&mut a, Act::Toggle(1));
    act(&mut a, Act::Go(true));
    assert!(
        !a.current()
            .carry
            .as_ref()
            .unwrap()
            .prefix
            .contains("Ekledim")
    );
    assert_eq!(a.current().id, id);
    let _ = a.update(Msg::RemoveContext);
    assert!(a.current().carry.is_none());
    assert_eq!(a.current().title, "Cache");
    assert_eq!(a.current().docs.len(), 5);
    let _ = a.update(Msg::BringContext(id));
    assert_eq!(a.current().docs.len(), 5);
    assert_eq!(a.current().carry.as_ref().unwrap().count, 3);
}

#[test]
fn switching_never_drops_a_running_turn() {
    let mut a = app(&TALK);
    a.tab().busy = true;
    continue_with(&mut a, Connection::Claude);
    assert_eq!(a.current().chat.connection, Connection::Codex);
    assert!(!a.current().error.is_empty());
    assert_eq!(a.current().docs.len(), TALK.len());
}

#[test]
fn handoff_links_the_previous_session_after_the_new_id_arrives() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("first".into());
    let source = a.chat_key(a.current()).unwrap();
    continue_with(&mut a, Connection::Claude);
    assert_eq!(a.previous_chat(), Some(source.as_str()));
    let _ = a.update(Msg::RemoveContext);
    a.tab().turn += 1;
    a.tab().begin_attempt("Hello".into(), None);
    assert!(a.current().docs[3].continued);
    a.tab().chat.id = Some("second".into());
    let _ = a.settle_names();
    let key = a.chat_key(a.current()).unwrap();
    a.tab().continuation = None;
    assert_eq!(a.previous_chat(), Some(source.as_str()));
    let label = a.handoff_label(None, Some(&key), Connection::Claude);
    assert_eq!(label.as_deref(), Some("Codex → Claude"));
}

#[test]
fn handoff_never_resends_removed_excerpts_after_a_failed_first_send() {
    use crate::worker::{Command, Output};
    let mut a = app(&TALK);
    continue_with(&mut a, Connection::Claude);
    let (worker, inbox) = crate::worker::Handle::idle();
    a.tab().worker = Some(worker);
    a.tab().chat.cwd = std::env::temp_dir();
    let _ = a.dispatch(Command::Send("Hello".into()), None);
    let Command::Send(request) = inbox.try_recv().unwrap().cmd else {
        panic!()
    };
    assert!(request.text.contains("Ekledim"));
    assert_eq!(a.current().docs[3].raw, "Hello");
    let chat = a.current().chat.clone();
    a.tab()
        .apply_output(Output::Done(Box::new(chat), Err("Offline".into())));
    let _ = a.update(Msg::RemoveContext);
    continue_with(&mut a, Connection::Codex);
    let carry = a.current().carry.as_ref().unwrap();
    assert!(!carry.prefix.contains("Ekledim"));
    assert!(carry.prefix.contains("Hello"));
}

#[test]
fn third_provider_gets_one_copy_and_a_local_delta() {
    let mut a = app(&TALK);
    continue_with(&mut a, Connection::Claude);
    let mut d = Doc::new(false, "Ekledim.".into());
    let mut a1 = crate::turn::Attempt::queued(1, 1, Connection::Claude, String::new(), None, None);
    a1.step(&huddlemux_core::stream::Tool {
        id: "edit".into(),
        ..Default::default()
    });
    a1.steps[0].files.push(crate::diff::File::new(
        "local-only.rs",
        crate::diff::Change::Edited,
    ));
    a1.finish(false, false, false);
    d.attempt = Some(Box::new(a1));
    a.tab().add_doc(d);
    a.tab().add_doc(Doc::new(true, "Yeni not".into()));
    continue_with(&mut a, Connection::LocalAcp(Profile::OpenCode));
    assert_eq!(
        a.current()
            .carry
            .as_ref()
            .unwrap()
            .prefix
            .matches("Ekledim.")
            .count(),
        1
    );
    act(&mut a, Act::Review);
    let delta = a
        .current()
        .transfer
        .as_ref()
        .unwrap()
        .delta
        .as_ref()
        .unwrap();
    assert_eq!((delta.repeated, delta.fresh), (1, 2));
    assert!(delta.files.contains("local-only.rs"));
    assert!(
        !a.current()
            .transfer
            .as_ref()
            .unwrap()
            .plan
            .prefix
            .contains("local-only.rs")
    );
}

#[test]
fn quota_recovery_keeps_file_names_local_even_when_the_turn_has_no_prose() {
    use huddlemux_core::failure::{Failure, Kind};
    let mut app = app(&TALK);
    continue_with(&mut app, Connection::Claude);
    let t = app.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("finish it".into(), None);
    let attempt = t.attempt().unwrap();
    attempt.step(&huddlemux_core::stream::Tool {
        id: "edit".into(),
        ..Default::default()
    });
    attempt.steps[0].files.push(crate::diff::File::new(
        "private.rs",
        crate::diff::Change::Edited,
    ));
    attempt.finish(true, false, false);
    attempt.failure = Some(Failure::of(Kind::Quota));
    t.busy = false;
    continue_with(&mut app, Connection::Codex);
    let t = app.current();
    assert_eq!(t.draft.text().trim(), "finish it");
    assert!(
        t.continuation
            .as_ref()
            .unwrap()
            .delta
            .as_ref()
            .unwrap()
            .files
            .contains("private.rs")
    );
    assert!(!t.carry.as_ref().unwrap().prefix.contains("private.rs"));
}

#[test]
fn handoff_respects_removed_quotes_and_preserves_public_speakers() {
    let mut a = app(&TALK);
    let mut response = Doc::new(false, "Starting".into());
    response.think("hidden", None);
    response.word("Also run tests");
    response.append("Done");
    a.tab().add_doc(response);
    continue_with(&mut a, Connection::Claude);
    let t = a.current();
    assert_eq!(t.docs.len(), 6);
    assert!(t.docs[4].user && t.docs[4].raw == "Also run tests");
    let body = &t.carry.as_ref().unwrap().prefix;
    assert!(!body.contains("hidden") && body.contains("Also run tests"));
    act(&mut a, Act::Review);
    act(&mut a, Act::Toggle(1));
    act(&mut a, Act::Go(true));
    continue_with(&mut a, Connection::LocalAcp(Profile::OpenCode));
    let t = a.current();
    assert_eq!(t.continuation.as_ref().unwrap().from, Connection::Codex);
    assert_eq!(t.docs[1].raw, "Ekledim.");
    assert!(!t.carry.as_ref().unwrap().prefix.contains("Ekledim"));
    let _ = a.update(Msg::RemoveContext);
    continue_with(&mut a, Connection::Claude);
    assert!(a.current().carry.is_none());
    assert_eq!(a.current().docs.len(), 6);
}

#[test]
fn ssh_picker_handoff_stays_on_the_host_with_a_fresh_session() {
    let mut a = App::new().0;
    a.far("Ofis", "/srv/proje".into());
    let t = a.tab();
    t.chat.connection = Connection::Codex;
    let cwd = t.chat.cwd.clone();
    t.add_doc(Doc::new(true, "Start".into()));
    t.add_doc(Doc::new(false, "Ready".into()));
    let far = t.ssh.as_mut().unwrap();
    far.key = 123;
    far.modes = true;
    let space = far.space.clone();
    a.ssh.links.get_mut(&space).unwrap().providers = serde_json::json!([
        {"bin":"codex","installed":true}, {"bin":"claude","installed":true}
    ]);
    continue_with(&mut a, Connection::Claude);
    let t = a.current();
    assert_eq!(t.chat.connection, Connection::Claude, "{}", t.error);
    let far = t.ssh.as_ref().unwrap();
    assert_eq!((&far.space, far.key, &t.chat.cwd), (&space, 0, &cwd));
    assert!(far.modes && !t.busy && t.chat.id.is_none());
    assert_eq!(t.carry.as_ref().unwrap().count, 2);
    assert_eq!(t.docs[1].raw, "Ready");
}

#[test]
fn the_messages_are_picked_by_pressing_them() {
    let mut a = app(&TALK);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let mut w = Window::new();
    let texts = w.texts(&a);
    for words in ["Claude’a geç", "Önbellek ekle", "Codex", "3 / 3 seçili"] {
        assert!(texts.contains(&words.into()), "{words}: {texts:?}");
    }
    w.settle_on(&mut a, "Ekledim.");
    assert_eq!(count(&a), 2);
    w.settle_on(&mut a, "Hepsini seç");
    assert_eq!(count(&a), 3);
    w.settle_on(&mut a, "Seçimi kaldır");
    assert_eq!(count(&a), 0);
    // Nothing to go on with: the button does nothing.
    let without = w.spot(&a, "Mesajsız geç");
    w.settle_on(&mut a, "Mesajlarla geç");
    act(&mut a, Act::Go(true));
    assert!(a.current().transfer.is_some());
    act(&mut a, Act::Toggle(0));
    act(&mut a, Act::Toggle(9));
    // The buttons stay where they are, whatever is picked.
    assert_eq!(w.spot(&a, "Mesajsız geç"), without);
    w.settle_on(&mut a, "1 mesajla geç");
    let t = a.current();
    assert!(t.transfer.is_none() && t.chat.connection == Connection::Claude);
    let carry = t.carry.as_ref().unwrap();
    assert!(carry.prefix.contains("Önbellek") && !carry.prefix.contains("Ekledim"));
}
#[test]
fn the_exact_text_is_shown_before_it_is_sent() {
    let mut a = app(&TALK);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let mut w = Window::new();
    w.settle_on(&mut a, "Eklenecek metin");
    let prefix = a.current().transfer.as_ref().unwrap().plan.prefix.clone();
    let texts = w.texts(&a);
    assert!(texts.contains(&prefix.trim_end().into()), "{texts:?}");
    assert!(!texts.contains(&"Önbellek ekle".into()));
    act(&mut a, Act::All(false));
    let texts = w.texts(&a);
    let none = "Hiç mesaj seçili değil. Yalnızca kendi mesajın gider.";
    assert!(texts.contains(&none.into()), "{texts:?}");
}
#[test]
fn the_form_says_why_messages_are_missing() {
    let many: Vec<_> = (0..40)
        .map(|n| (n % 2 == 0, format!("Mesaj {n}")))
        .collect();
    let mut rows: Vec<_> = many.iter().map(|(u, t)| (*u, t.as_str())).collect();
    rows.push((false, "parola: password=1"));
    // A turn without any text is nobody's loss.
    rows.push((false, " "));
    let mut a = app(&rows);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let texts = Window::new().texts(&a);
    let why = "16 mesaj sınıra sığmadı. 1 mesaj parola veya adres içerebilir, listeye alınmadı.";
    assert!(texts.contains(&why.into()), "{texts:?}");
}
#[test]
fn the_form_warns_of_a_paid_connection_and_of_a_missing_program() {
    let warns = |a: &App, words: &str| {
        let texts = Window::new().texts(a);
        texts.iter().any(|t| t.contains(words))
    };
    for (to, paid) in [(Connection::OpenAI, true), (Connection::Claude, false)] {
        let mut a = app(&TALK);
        let _ = a.update(Msg::Switch(to));
        assert_eq!(warns(&a, "ayrı ücretlendirilir"), paid, "{to:?}");
    }
    let absent = Connection::LocalAcp(Profile::OpenCode);
    for (to, gone) in [(absent, true), (Connection::Claude, false)] {
        let mut a = app(&TALK);
        let dir = a.current().chat.cwd.clone();
        a.diagnostics = Probes::sample(&dir, huddlemux_core::time::now());
        let _ = a.update(Msg::Switch(to));
        assert_eq!(warns(&a, "bu bilgisayarda bulunamadı"), gone, "{to:?}");
    }
}
#[test]
fn another_computer_names_itself_and_its_model() {
    let mut a = app(&TALK);
    a.far("Ofis", "/srv/proje".into());
    let t = a.tab();
    t.busy = false;
    t.loading = false;
    t.add_doc(Doc::new(true, "Merhaba".into()));
    // What is missing here says nothing about the programs over there.
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = Probes::sample(&dir, huddlemux_core::time::now());
    let _ = a.update(Msg::Switch(Connection::LocalAcp(Profile::OpenCode)));
    let texts = Window::new().texts(&a);
    let facts =
        "Yeni sohbet Ofis bilgisayarında, varsayılan modelle açılır. Bu sohbet listede kalır.";
    assert!(texts.contains(&facts.into()), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("bulunamadı")), "{texts:?}");
}
#[test]
fn a_chat_without_messages_to_pass_on_can_still_go() {
    let mut a = app(&[(false, "  ")]);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let mut w = Window::new();
    let texts = w.texts(&a);
    assert!(texts.contains(&"Bu sohbette aktarılabilecek mesaj yok.".into()));
    assert!(!texts.contains(&"Geçmişle devam et".into()));
    w.settle_on(&mut a, "Mesajsız geç");
    assert_eq!(a.current().chat.connection, Connection::Claude);
    assert!(a.current().carry.is_none());
}
#[test]
fn a_plan_goes_along_with_the_answer_around_it() {
    let mut d = Doc::new(false, String::new());
    d.propose("# Plan");
    assert_eq!(d.handed(), "# Plan");
    d.append("Hazır.");
    assert_eq!(d.handed(), "Hazır.\n\n# Plan");
    assert_eq!(
        Doc::new(false, "Yalnız yanıt".into()).handed(),
        "Yalnız yanıt"
    );
}
#[test]
fn an_answer_of_a_form_that_is_gone_does_nothing() {
    let mut a = app(&TALK);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let id = a.current().id;
    let _ = a.update(Msg::Transfer(id + 1, Act::Go(false)));
    assert!(a.current().transfer.is_some());
    let _ = a.update(Msg::Escape);
    act(&mut a, Act::Go(true));
    assert_eq!(a.current().chat.connection, Connection::Codex);
    // It cannot be opened over a running answer either.
    a.tab().busy = true;
    let _ = a.update(Msg::Switch(Connection::Claude));
    assert!(a.current().transfer.is_none() && !a.current().error.is_empty());
}
#[test]
fn a_chat_whose_command_still_runs_stays_beside_the_new_one() {
    let mut a = app(&TALK);
    let (worker, _inbox) = crate::worker::Handle::idle();
    let t = a.tab();
    t.worker = Some(worker);
    t.left_running(vec![huddlemux_core::chores::Chore {
        id: "s1".into(),
        title: "npm run dev".into(),
        since: std::time::Instant::now(),
        ends: true,
    }]);
    let _ = a.update(Msg::Switch(Connection::Claude));
    act(&mut a, Act::Go(false));
    assert_eq!((a.tabs.len(), a.active), (2, 1));
    assert!(a.tabs[0].worker.is_some() && a.tabs[0].chores().len() == 1);
}
#[test]
fn the_quotes_go_along_again_when_nobody_got_them() {
    use crate::worker::{Command, Output};
    let mut a = app(&TALK);
    let _ = a.update(Msg::Switch(Connection::Claude));
    act(&mut a, Act::Go(true));
    let (worker, inbox) = crate::worker::Handle::idle();
    let t = a.tab();
    t.worker = Some(worker);
    t.chat.cwd = std::env::temp_dir();
    let said = |a: &mut App| {
        let _ = a.dispatch(Command::Send("Devam".into()), None);
        match inbox.try_recv().unwrap().cmd {
            Command::Send(message) => message.text,
            _ => String::new(),
        }
    };
    assert!(said(&mut a).contains("Önbellek"));
    assert!(a.current().carry.is_none());
    let mut chat = a.current().chat.clone();
    let end = Output::Done(Box::new(chat.clone()), Err("Yok".into()));
    a.tab().apply_output(end);
    assert!(a.current().carry.is_some());
    assert!(said(&mut a).contains("Önbellek"));
    // Now the assistant has them.
    chat.id = Some("s1".into());
    a.tab()
        .apply_output(Output::Done(Box::new(chat), Err("Koptu".into())));
    assert!(a.current().carry.is_none() && said(&mut a) == "Devam");
}

fn queued(a: &mut App) {
    let t = a.tab();
    t.followups.queue.add("last".into(), 8).unwrap();
    t.followups.queue.add("first".into(), 9).unwrap();
    t.followups.queue.earlier(2);
    let image = std::env::temp_dir().join("queued.png");
    t.followups
        .insert_pictures(2, crate::pictures::kept(vec![image]));
    t.followups.queue.pause();
}

fn check_queue(t: &Tab) {
    let f = &t.followups;
    let rows = f.queue.rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].id, rows[0].text.as_str(), rows[0].turn),
        (2, "first", 9)
    );
    assert_eq!(
        (rows[1].id, rows[1].text.as_str(), rows[1].turn),
        (1, "last", 8)
    );
    assert_eq!(
        crate::pictures::paths(f.pictures(2)),
        [std::env::temp_dir().join("queued.png")]
    );
    assert!(f.pictures(1).is_empty());
    assert!(f.queue.paused && !f.ready && !t.busy);
}

#[test]
fn the_picker_requires_a_separate_choice_before_moving_the_queue() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("source".into());
    a.tab().draft = iced::widget::text_editor::Content::with_text("unsent");
    queued(&mut a);
    let old = a.current().id;
    continue_with(&mut a, Connection::Claude);
    let mut window = Window::new();
    let words = window.texts(&a);
    for text in ["Burada bırak", "Sırayı taşı", "2 mesaj · 1 ek"] {
        assert!(words.contains(&text.to_owned()), "{words:?}");
    }
    act(&mut a, Act::Go(true));
    assert_eq!(a.current().id, old);
    let _ = a.update(Msg::Escape);
    assert!(a.current().transfer.is_none());
    assert_eq!(a.current().chat.id.as_deref(), Some("source"));
    assert_eq!(a.current().draft.text(), "unsent");
    check_queue(a.current());
    continue_with(&mut a, Connection::Claude);
    window.settle_on(&mut a, "Sırayı taşı");
    let t = a.current();
    assert_eq!(a.tabs.len(), 1);
    assert_eq!(t.chat.connection, Connection::Claude);
    assert!(t.chat.id.is_none() && !t.followups.staged && t.followups.show);
    assert_eq!(t.draft.text(), "unsent");
    let prefix = &t.carry.as_ref().unwrap().prefix;
    assert!(!prefix.contains("first") && !prefix.contains("last"));
    check_queue(t);
    let _ = a.update(Msg::Transfer(old, Act::MoveQueue));
    let _ = a.dequeue();
    check_queue(a.current());
}

#[test]
fn remaining_with_the_old_assistant_and_stale_choices_preserve_the_queue() {
    let mut a = app(&TALK);
    queued(&mut a);
    continue_with(&mut a, Connection::Claude);
    a.tab().followups.queue.edit(2, "changed".into()).unwrap();
    act(&mut a, Act::MoveQueue);
    assert_eq!(a.current().chat.connection, Connection::Codex);
    assert_eq!(a.current().followups.queue.rows()[0].text, "changed");
    assert!(!a.current().error.is_empty());
    a.tab().followups.queue.edit(2, "first".into()).unwrap();
    continue_with(&mut a, Connection::Claude);
    act(&mut a, Act::LeaveQueue);
    act(&mut a, Act::Go(true));
    assert_eq!(a.tabs.len(), 2);
    assert_eq!(a.current().chat.connection, Connection::Claude);
    assert!(a.current().followups.queue.rows().is_empty());
    check_queue(&a.tabs[0]);
}

#[test]
fn a_text_only_destination_cannot_consume_queued_pictures() {
    let mut a = app(&TALK);
    queued(&mut a);
    let _ = a.continue_with(Connection::OpenAI);
    act(&mut a, Act::MoveQueue);
    assert_eq!(a.current().chat.connection, Connection::Codex);
    assert!(a.current().transfer.is_some());
    check_queue(a.current());
}

fn ssh_queued() -> (App, impl Drop) {
    let (mut a, home) = crate::keep::saved_app();
    let _ = a.update(Msg::Size(WINDOW));
    a.far("Ofis", "/srv/proje".into());
    a.ssh_offers(&["claude", "codex"]);
    let t = a.tab();
    t.chat.id = Some("source".into());
    t.chat.connection = Connection::Codex;
    t.add_doc(Doc::new(true, "history".into()));
    let s = t.ssh.as_mut().unwrap();
    s.key = 7;
    s.queue_version = "before".into();
    queued(&mut a);
    (a, home)
}

#[test]
fn ssh_handoff_rejects_stale_and_unconfirmed_replies_without_losing_the_source() {
    for response in [
        serde_json::json!({}),
        serde_json::json!({"rows":[],"serial":2,"version":"before"}),
    ] {
        let (mut a, _home) = ssh_queued();
        let heard = a.far_tells_back(move |_| response.clone());
        continue_with(&mut a, Connection::Claude);
        let task = a.update(Msg::Transfer(a.current().id, Act::MoveQueue));
        assert_eq!(a.current().chat.id.as_deref(), Some("source"));
        crate::testing::run(&mut a, task, |m| matches!(m, Msg::Ssh(_)));
        let t = a.current();
        assert_eq!(t.chat.connection, Connection::Codex);
        assert_eq!(t.docs[0].raw, "history");
        assert!(!t.error.is_empty());
        check_queue(t);
        assert_eq!(heard.lock().unwrap().len(), 1);
    }
}

#[test]
fn ssh_handoff_moves_only_confirmed_rows_and_imports_paused_after_the_first_reply() {
    use serde_json::json;
    let (mut a, _home) = ssh_queued();
    let heard = a.far_tells_back(|req| match req["change"].as_str() {
        Some("handoff") => json!({"serial":2,"version":"detached","rows":[]}),
        Some("import") => json!({"serial":2,"version":"imported","rows":req["rows"],"paused":true}),
        _ => json!({}),
    });
    continue_with(&mut a, Connection::Claude);
    assert!(heard.lock().unwrap().is_empty());
    let task = a.update(Msg::Transfer(a.current().id, Act::MoveQueue));
    crate::testing::run(&mut a, task, |m| matches!(m, Msg::Ssh(_)));
    let t = a.current();
    assert_eq!(t.chat.connection, Connection::Claude, "{}", t.error);
    assert!(t.followups.staged && t.chat.id.is_none());
    check_queue(t);
    {
        let requests = heard.lock().unwrap();
        assert_eq!(requests[0]["change"], "handoff");
        assert_eq!(requests[0]["session"], "source");
        assert_eq!(requests[0]["version"], "before");
        assert!(!requests[0].to_string().contains("queued.png"));
        assert!(requests.iter().all(|v| v["op"] != "send"));
    }
    // The target provider has given its new session a name.
    let t = a.tab();
    t.chat.id = Some("destination".into());
    t.ssh.as_mut().unwrap().key = 8;
    t.carry = None;
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("start".into(), None);
    let task = a.far_ends();
    crate::testing::run(&mut a, task, |m| matches!(m, Msg::Ssh(_)));
    let t = a.current();
    check_queue(t);
    assert!(!t.followups.staged, "{}", t.error);
    assert_eq!(t.ssh.as_ref().unwrap().queue_version, "imported");
    let requests = heard.lock().unwrap();
    let import = requests.iter().find(|v| v["change"] == "import").unwrap();
    assert_eq!(import["rows"], requests[0]["rows"]);
    assert_eq!(import["session"], "destination");
    assert!(requests.iter().all(|v| v["op"] != "send"));
}

#[test]
fn starting_with_a_queued_message_moves_it_to_a_draft_only_once() {
    use crate::follow::Action;
    let mut a = app(&TALK);
    queued(&mut a);
    continue_with(&mut a, Connection::Claude);
    act(&mut a, Act::MoveQueue);
    let id = a.current().id;
    let _ = a.update(Msg::Queue(Action::DraftHead(id, 2)));
    let _ = a.update(Msg::Queue(Action::DraftHead(id, 2)));
    let t = a.current();
    assert_eq!(t.draft.text(), "first");
    assert_eq!(
        crate::pictures::paths(&t.pictures),
        [std::env::temp_dir().join("queued.png")]
    );
    assert!(t.followups.pictures(2).is_empty() && !t.busy);
    assert_eq!(t.followups.queue.rows().len(), 1);
    assert_eq!(t.followups.queue.rows()[0].text, "last");
    assert!(t.followups.queue.paused && !t.followups.ready);
}

#[test]
fn ssh_handoff_does_not_detach_when_session_saving_is_disabled() {
    let (mut a, _home) = ssh_queued();
    a.prefs.resume = false;
    let heard = a.far_hears();
    continue_with(&mut a, Connection::Claude);
    let task = a.update(Msg::Transfer(a.current().id, Act::MoveQueue));
    crate::testing::run(&mut a, task, |m| matches!(m, Msg::Ssh(_)));
    assert!(a.current().error.contains("Kaldığım yerden devam et"));
    assert!(heard.lock().unwrap().is_empty());
    assert_eq!(a.current().chat.id.as_deref(), Some("source"));
    assert!(a.queue_checkpoint()().is_err());
    check_queue(a.current());
}

#[test]
fn recovered_import_reconciles_matching_rows_without_replaying_accepted_messages() {
    use crate::ssh::{Op, Ui, message};
    use serde_json::json;
    for accepted in [vec![], vec![2], vec![2, 1]] {
        let (mut a, _home) = ssh_queued();
        let heard = a.far_hears();
        let t = a.tab();
        t.followups.staged = true;
        let s = t.ssh.as_mut().unwrap();
        s.queue_version.clear();
        let space = s.space.clone();
        let rows = t
            .followups
            .queue
            .rows()
            .iter()
            .skip(accepted.len())
            .map(|e| json!({"id":e.id, "turn":e.turn, "text":e.text}))
            .collect::<Vec<_>>();
        let state =
            json!({"serial":2,"version":"imported","paused":true,"accepted":accepted,"rows":rows});
        let read = json!({"unchanged":true,"queue":state});
        for seq in 1..=2 {
            let t = a.current();
            let event = Ui::Result(
                0,
                space.clone(),
                t.id,
                t.turn,
                Op::Read(false),
                Ok((seq, read.clone())),
            );
            let task = a.update(message(event));
            let _ = crate::testing::answers(task);
            let t = a.current();
            assert!(!t.followups.staged && !t.followups.ready && !t.busy);
            assert_eq!(t.ssh.as_ref().unwrap().queue_version, "imported");
            assert_eq!(t.followups.queue.rows().len(), 2 - accepted.len());
            if accepted.is_empty() {
                check_queue(t);
            } else {
                assert!(t.followups.pictures(2).is_empty());
                assert_eq!(t.draft.text(), "first");
                assert_eq!(
                    crate::pictures::paths(&t.pictures),
                    [std::env::temp_dir().join("queued.png")]
                );
                if accepted.len() == 1 {
                    assert_eq!(t.followups.queue.rows()[0].text, "last");
                }
            }
        }
        assert!(
            heard
                .lock()
                .unwrap()
                .iter()
                .all(|v| v["op"] != "queue" && v["op"] != "send")
        );
    }
}

#[test]
fn an_unrelated_host_queue_leaves_unmatched_local_rows_in_the_draft_once() {
    use crate::ssh::{Op, Ui, message};
    use serde_json::json;
    let (mut a, _home) = ssh_queued();
    a.tab().followups.staged = true;
    let state = json!({"serial":3,"version":"changed","paused":false,"rows":[{"id":3,"turn":11,"text":"other"}]});
    for seq in 1..=2 {
        let t = a.current();
        let event = Ui::Result(
            0,
            t.ssh.as_ref().unwrap().space.clone(),
            t.id,
            t.turn,
            Op::Read(false),
            Ok((seq, json!({"unchanged":true,"queue":state}))),
        );
        let _ = crate::testing::answers(a.update(message(event)));
        let t = a.current();
        assert_eq!(t.followups.queue.rows().len(), 1);
        assert_eq!(t.followups.queue.rows()[0].text, "other");
        assert!(t.followups.queue.paused && !t.followups.staged && !t.busy);
        assert_eq!(
            t.draft.text().split_whitespace().collect::<Vec<_>>(),
            ["first", "last"]
        );
        assert_eq!(t.pictures.len(), 1);
    }
}

#[test]
fn groups_leave_out_removed_decisions_and_keep_a_local_source() {
    let mut a = app(&[
        (true, "Goal"),
        (true, "Decision: use UTF-8"),
        (false, "Test failed: roundtrip"),
        (false, "TODO: rerun"),
    ]);
    let key = a.current().docs[1].key;
    continue_with(&mut a, Connection::Claude);
    act(&mut a, Act::Review);
    let choice = a.current().transfer.as_ref().unwrap();
    assert_eq!(choice.plan.excerpts[1].source, Some(key));
    act(&mut a, Act::Group(Topic::Decision));
    act(&mut a, Act::Go(true));
    let outgoing = &a.current().carry.as_ref().unwrap().prefix;
    assert!(outgoing.contains("TODO: rerun"));
    assert!(outgoing.contains("roundtrip"));
    assert!(!outgoing.contains("UTF-8"));
    continue_with(&mut a, Connection::Codex);
    assert!(!a.current().carry.as_ref().unwrap().prefix.contains("UTF-8"));
}
