use super::*;
use crate::{
    app::Doc,
    probes::Probes,
    testing::{WINDOW, Window},
};
use huddlemux_core::connection::Profile;

mod summary;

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
    a.notes.file(&source, "İş", 2);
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
    // Its folder and its colour go along.
    assert_eq!((a.chat_folder(&key), a.chat_tint(&key)), (Some("İş"), 2));
}

#[test]
fn an_earlier_session_that_was_used_again_stands_in_the_list() {
    let mut a = App::new().0;
    a.notes.link("Codex:b", "Claude:a");
    let folds = |first: i64, second: i64| {
        let listed = [("Claude:a", first), ("Codex:b", second)];
        a.handoff_sources(listed.into_iter()).contains("Claude:a")
    };
    assert!(folds(1000, 2000) && folds(1000, i64::MAX));
    // Its last lines may be written just after the change.
    assert!(folds(2030, 2000));
    assert!(!folds(9000, 2000));
    // One that is not listed takes no row away.
    assert!(a.handoff_sources([("Claude:a", 1)].into_iter()).is_empty());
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
fn a_project_copy_keeps_reviewed_quotes_after_the_first_send_fails() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("original".into());
    continue_with(&mut a, Connection::Claude);
    act(&mut a, Act::Review);
    act(&mut a, Act::Toggle(1));
    act(&mut a, Act::Go(true));
    let first = sends(&mut a, "Yeni soru");
    assert!(!first.contains(TALK[1].1));
    let chat = a.current().chat.clone();
    a.tab().apply_output(crate::worker::Output::Done(
        Box::new(chat),
        Err("Offline".into()),
    ));
    assert!(a.current().carry.is_some());
    let preview = a.quotes().unwrap().plan;
    assert!(preview.prefix.contains(TALK[2].1));
    assert!(!preview.prefix.contains(TALK[1].1));
    let original = a.current().id;
    let _ = a.branch_into("/copy".into(), None);
    assert_ne!(a.current().id, original);
    assert_eq!(a.current().chat.connection, Connection::Claude);
    assert!(!a.current().docs.iter().any(|d| d.raw == TALK[1].1));
    let sent = sends(&mut a, "Devam et.");
    assert_eq!(sent.matches(TALK[2].1).count(), 1);
    assert!(!sent.contains(TALK[1].1));
}

#[test]
fn an_earlier_branch_only_includes_reviewed_quotes_before_the_cut() {
    let mut a = app(&TALK);
    continue_with(&mut a, Connection::Claude);
    act(&mut a, Act::Review);
    act(&mut a, Act::Toggle(1));
    act(&mut a, Act::Go(true));
    let _ = a.update(crate::branch::Act::From(2, true).into());
    let plan = &a.current().transfer.as_ref().unwrap().plan;
    assert_eq!(plan.count, 1);
    assert!(plan.prefix.contains("Önbellek"));
    assert!(!plan.prefix.contains(TALK[1].1));
    assert!(!plan.prefix.contains(TALK[2].1));
}

#[test]
fn third_provider_gets_one_copy_and_the_names_of_changed_files() {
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
    let prefix = |a: &App| a.current().transfer.as_ref().unwrap().plan.prefix.clone();
    assert!(prefix(&a).contains("değişen dosyalar: «local-only.rs»."));
    // Its events are gone with the change, but the one after it hears of the file as well.
    act(&mut a, Act::Go(true));
    a.tab().add_doc(Doc::new(false, "Tamam.".into()));
    continue_with(&mut a, Connection::Codex);
    act(&mut a, Act::Review);
    assert!(prefix(&a).contains("local-only.rs"));
}

#[test]
fn quota_recovery_names_changed_files_even_when_the_turn_has_no_prose() {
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
    assert!(t.carry.as_ref().unwrap().prefix.contains("private.rs"));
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
    for words in ["Claude’a geç", "Önbellek ekle", "Codex"] {
        assert!(texts.contains(&words.into()), "{words}: {texts:?}");
    }
    let count_of = |t: &String| t.starts_with("3 / 3 seçili · ~") && t.ends_with(" token");
    assert!(texts.iter().any(count_of), "{texts:?}");
    // The ticks are enough for a short talk.
    assert!(!texts.iter().any(|t| t.starts_with("Hedef")), "{texts:?}");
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
    let why = "17 mesaj sınıra sığmadı. 1 mesaj yalnızca gizli bilgi içeriyor, listeye alınmadı.";
    assert!(texts.contains(&why.into()), "{texts:?}");
}
#[test]
fn the_form_says_that_a_password_in_a_quote_is_hidden() {
    let mut a = app(&TALK);
    let words = "Şifre: hunter2. Sonra https://docs.rs/iced sayfasına bak.";
    a.tab().add_doc(Doc::new(true, words.into()));
    let _ = a.update(Msg::Switch(Connection::Claude));
    let mut w = Window::new();
    let note = "1 alıntıdaki parola ve anahtarlar [REDACTED] olarak gizlendi.";
    assert!(w.texts(&a).contains(&note.into()));
    let shown = "Şifre: [REDACTED]. Sonra https://docs.rs/iced sayfasına bak.";
    assert!(w.texts(&a).contains(&shown.into()), "{:?}", w.texts(&a));
    // It says so of the list, whatever is picked in it.
    act(&mut a, Act::All(false));
    assert!(w.texts(&a).contains(&note.into()));
}
#[test]
fn all_reasons_leave_room_for_the_buttons() {
    let mut rows: Vec<_> = (0..40)
        .map(|n| (n % 2 == 0, format!("Mesaj {n}")))
        .collect();
    rows.push((true, "password=PRIVATE".into()));
    rows.push((true, "Şifre: hunter2. Sonra devam et.".into()));
    let rows: Vec<_> = rows.iter().map(|(u, t)| (*u, t.as_str())).collect();
    let mut a = app(&rows);
    let _ = a.update(Msg::Switch(Connection::Claude));
    for zoom in [100, 125] {
        a.prefs.zoom = zoom;
        let size = crate::preferences::minimum_size(a.prefs.zoomed());
        let _ = a.update(Msg::Size(size));
        for language in [
            crate::lang::Language::Turkish,
            crate::lang::Language::English,
        ] {
            a.prefs.language = language;
            let mut w = Window::of(size);
            let (last, leave) = match language {
                crate::lang::Language::Turkish => ("[REDACTED] olarak gizlendi.", "Vazgeç"),
                crate::lang::Language::English => ("hidden as [REDACTED].", "Cancel"),
            };
            let reasons = w.spot(&a, last).unwrap();
            let bar = w.spot(&a, leave).unwrap();
            assert!(reasons.y + reasons.height <= bar.y, "{reasons:?} {bar:?}");
            assert!(bar.y + bar.height <= size.height, "{bar:?} {size:?}");
        }
    }
    crate::lang::choose(crate::lang::Language::Turkish);
}
#[test]
fn the_line_over_the_box_counts_what_stays_out() {
    // What goes along, and beside it what does not.
    let line = |a: &App| {
        let texts = Window::new().texts(a);
        let mut texts = texts.into_iter();
        let goes = texts.find(|t| t.contains("alıntı eklenecek"))?;
        let stays = texts.next().filter(|t| t.contains("dışarıda kalıyor"));
        Some(
            [Some(goes), stays]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
        )
    };
    let mut a = app(&TALK);
    continue_with(&mut a, Connection::Claude);
    let all = "Codex → Claude · İlk mesaja 3 alıntı eklenecek";
    assert_eq!(line(&a).unwrap(), [all]);
    let rows: Vec<_> = (0..30)
        .map(|n| (n % 2 == 0, format!("Mesaj {n}")))
        .collect();
    let mut rows: Vec<_> = rows.iter().map(|(u, t)| (*u, t.as_str())).collect();
    rows.push((false, "password=PRIVATE"));
    // A turn without any text is nobody's loss.
    rows.push((false, " "));
    let mut a = app(&rows);
    continue_with(&mut a, Connection::Claude);
    let goes = "Codex → Claude · İlk mesaja 23 alıntı eklenecek";
    assert_eq!(line(&a).unwrap(), [goes, "8 mesaj dışarıda kalıyor"]);
    // The assistant hears it as well.
    let told = &a.current().carry.as_ref().unwrap().prefix;
    assert!(told.contains("tamamı değil, 8 mesaj burada yok."), "{told}");
    a.prefs.language = crate::lang::Language::English;
    let english = Window::new().texts(&a);
    a.prefs.language = crate::lang::Language::Turkish;
    for most in [
        "Codex → Claude · 23 quotes will accompany your first message",
        "8 messages are left out",
    ] {
        assert!(english.contains(&most.into()), "{english:?}");
    }
    act(&mut a, Act::Review);
    let why = "7 mesaj sınıra sığmadı. 1 mesaj yalnızca gizli bilgi içeriyor, listeye alınmadı.";
    assert!(Window::new().texts(&a).contains(&why.into()));
    // What the user leaves out stays out as well.
    act(&mut a, Act::Toggle(3));
    act(&mut a, Act::Go(true));
    let goes = "Codex → Claude · İlk mesaja 22 alıntı eklenecek";
    assert_eq!(line(&a).unwrap(), [goes, "9 mesaj dışarıda kalıyor"]);
    // The next assistant only gets what this one was told, and what came after it.
    a.tab().add_doc(Doc::new(true, "Yeni soru".into()));
    a.tab().add_doc(Doc::new(false, "Yeni yanıt".into()));
    continue_with(&mut a, Connection::LocalAcp(Profile::OpenCode));
    let now = line(&a).unwrap();
    let goes = "İlk mesaja 23 alıntı eklenecek";
    assert!(now[0].ends_with(goes), "{now:?}");
    assert_eq!(now[1..], ["10 mesaj dışarıda kalıyor"]);
    act(&mut a, Act::Review);
    assert!(
        Window::new()
            .texts(&a)
            .contains(&"1 mesaj sınıra sığmadı.".into())
    );
    // The quotes of a copy or a branch have no such change.
    let mut a = app(&rows);
    let _ = a.update(Msg::Switch(Connection::Claude));
    act(&mut a, Act::Go(true));
    let goes = "İlk mesaja önceki sohbetten 23 alıntı eklenecek";
    assert_eq!(line(&a).unwrap(), [goes, "8 mesaj dışarıda kalıyor"]);
    // Nobody knows how many there are over the page that was read.
    for (rows, most) in [
        (&rows[..], "en az 8 mesaj dışarıda kalıyor"),
        (&TALK, "daha eski mesajlar dışarıda kalıyor"),
    ] {
        let mut a = app(rows);
        a.tab().chat.id = Some("original".into());
        a.tab().end = Some(2048);
        continue_with(&mut a, Connection::Claude);
        assert_eq!(line(&a).unwrap()[1..], [most]);
        let told = &a.current().carry.as_ref().unwrap().prefix;
        let most = most.replace("dışarıda kalıyor", "burada yok.]");
        assert!(told.contains(&most), "{told}");
    }
}
#[test]
fn a_summary_in_several_quotes_counts_as_one_message() {
    let begin = "This session is being continued from a previous conversation";
    let recap = format!("{begin}.\n{}", "satır\n".repeat(3000));
    let rows = [(true, recap.as_str()), (false, "Oldu"), (true, "Devam")];
    let mut a = app(&rows);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let plan = &a.current().transfer.as_ref().unwrap().plan;
    let (quotes, parts) = (plan.count, plan.count - 2);
    assert!(parts > 1);
    let sees = |a: &App, words: &str| Window::new().texts(a).iter().any(|t| t.starts_with(words));
    assert!(sees(&a, "3 mesajla geç"));
    // Each row of the list has a tick of its own.
    assert!(sees(&a, &format!("{quotes} / {quotes} seçili")));
    for part in 0..parts {
        act(&mut a, Act::Toggle(part));
        let left = if part + 1 < parts { 3 } else { 2 };
        assert!(sees(&a, &format!("{left} mesajla geç")), "{part}");
    }
    act(&mut a, Act::Go(true));
    assert!(sees(&a, "İlk mesaja önceki sohbetten 2 alıntı eklenecek"));
    assert!(sees(&a, "1 mesaj dışarıda kalıyor"));
}
#[test]
fn the_number_over_the_box_is_whole_in_the_smallest_window() {
    use crate::lang::Language::{English, Turkish};
    let rows: Vec<_> = (0..40)
        .map(|n| (n % 2 == 0, format!("Mesaj {n}")))
        .collect();
    let rows: Vec<_> = rows.iter().map(|(u, t)| (*u, t.as_str())).collect();
    let mut a = app(&rows);
    a.tab().chat.id = Some("original".into());
    a.tab().end = Some(2048);
    continue_with(&mut a, Connection::Claude);
    for (zoom, language) in [
        (100, Turkish),
        (100, English),
        (125, Turkish),
        (125, English),
    ] {
        a.prefs.zoom = zoom;
        a.prefs.language = language;
        let size = crate::preferences::minimum_size(a.prefs.zoomed());
        let _ = a.update(Msg::Size(size));
        let mut w = Window::of(size);
        let (goes, stays, remove) = match language {
            Turkish => (
                "Codex → Claude",
                "en az 17 mesaj dışarıda",
                "Alıntıları çıkar",
            ),
            English => ("Codex → Claude", "at least 17 messages", "Remove quotes"),
        };
        let goes = w.spot(&a, goes).unwrap();
        let words = w.texts(&a);
        let words = words.iter().find(|t| t.contains(stays)).unwrap();
        let stays = w.spot(&a, stays).unwrap();
        let remove = w.spot(&a, remove).unwrap();
        let whole = crate::fit::measure_raw(words, 13., crate::theme::weight(Default::default()));
        assert!(stays.width >= whole - 1., "{stays:?} {whole}");
        assert!(stays.x + stays.width <= remove.x, "{stays:?} {remove:?}");
        // On a line of its own where both have no room, never one over the other.
        let below = stays.y >= goes.y + goes.height;
        assert!(
            below || stays.x >= goes.x + goes.width,
            "{goes:?} {stays:?}"
        );
    }
    crate::lang::choose(Turkish);
}
#[test]
fn an_assistant_that_comes_back_only_misses_what_was_said_since() {
    let long: Vec<_> = (0..40).map(|n| (n % 2 == 0, format!("Eski {n}"))).collect();
    let long: Vec<_> = long.iter().map(|(u, t)| (*u, t.as_str())).collect();
    let mut a = app(&long);
    a.tab().chat.id = Some("original".into());
    a.tab().end = Some(2048);
    continue_with(&mut a, Connection::Claude);
    let carry = a.current().carry.as_ref().unwrap();
    assert_eq!((carry.missed, carry.older), (17, true));
    a.tab().chat.id = Some("second".into());
    a.tab().carry = None;
    a.tab().add_doc(Doc::new(true, "Yeni soru".into()));
    a.tab().add_doc(Doc::new(false, "Yeni yanıt".into()));
    a.tab().add_doc(Doc::new(true, "password=PRIVATE".into()));
    continue_with(&mut a, Connection::Codex);
    assert_eq!(a.current().chat.id.as_deref(), Some("original"));
    // It knows the older messages itself.
    let carry = a.current().carry.as_ref().unwrap();
    assert_eq!((carry.count, carry.missed, carry.older), (2, 1, false));
    assert_eq!((carry.guarded, carry.unfit()), (1, 0));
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
        // Nobody goes on with an assistant that is not there. Its setup is one press away.
        assert_eq!(warns(&a, "Mesajsız geç"), !gone, "{to:?}");
        assert_eq!(warns(&a, "Kurulumu aç"), gone, "{to:?}");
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
        ends: true,
        ..huddlemux_core::chores::Chore::new("s1", "npm run dev")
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

#[test]
fn switching_back_before_a_reply_reuses_the_local_session_without_quoting_it() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("original".into());
    continue_with(&mut a, Connection::Claude);
    continue_with(&mut a, Connection::Codex);
    assert_eq!(a.current().chat.id.as_deref(), Some("original"));
    assert_eq!(a.current().docs.len(), TALK.len());
    assert!(a.current().carry.is_none());
    assert_eq!(a.tabs.len(), 1);
}

fn sends(a: &mut App, words: &str) -> String {
    use crate::worker::{Command, Handle};
    let (worker, inbox) = Handle::idle();
    let t = a.tab();
    t.worker = Some(worker);
    t.chat.cwd = std::env::temp_dir();
    let _ = a.dispatch(Command::Send(words.into()), None);
    match inbox.try_recv().unwrap().cmd {
        Command::Send(message) => message.text,
        _ => String::new(),
    }
}
fn ends(a: &mut App, id: &str, result: Result<(), String>) {
    let mut chat = a.current().chat.clone();
    chat.id = Some(id.into());
    let done = crate::worker::Output::Done(Box::new(chat), result);
    a.tab().apply_output(done)
}

#[test]
fn a_returning_assistant_gets_all_answers_it_has_missed_and_a_third_one_the_rest() {
    let old: Vec<_> = (0..24).map(|n| (n % 2 == 0, format!("Eski {n}"))).collect();
    let old: Vec<_> = old.iter().map(|(u, t)| (*u, t.as_str())).collect();
    let mut a = app(&old);
    a.tab().chat.id = Some("original".into());
    continue_with(&mut a, Connection::Claude);
    assert!(sends(&mut a, "Yeni soru 0").contains("Eski 23"));
    ends(&mut a, "second", Ok(()));
    a.tab().chat.cwd = "/proje".into();
    for n in 1..10 {
        a.tab().add_doc(Doc::new(true, format!("Yeni soru {n}")));
        a.tab().add_doc(Doc::new(false, format!("Yeni yanıt {n}")));
    }
    a.tab().continuation.as_mut().unwrap().sessions[0].chat.cwd = "/proje".into();
    continue_with(&mut a, Connection::Codex);
    assert_eq!(a.current().chat.id.as_deref(), Some("original"));
    let carry = a.current().carry.as_ref().unwrap();
    for n in 1..10 {
        assert!(carry.prefix.contains(&format!("Yeni yanıt {n}\"")), "{n}")
    }
    assert!(!carry.prefix.contains("Eski") && carry.omitted == 0);
    // The third one knows nothing of either.
    continue_with(&mut a, Connection::LocalAcp(Profile::OpenCode));
    let prefix = &a.current().carry.as_ref().unwrap().prefix;
    assert!(prefix.contains("Eski 0") && prefix.contains("Yeni yanıt 9"));
}

#[test]
fn quotes_stay_when_the_returning_assistant_was_never_asked() {
    use huddlemux_core::failure::{Failure, Kind};
    let mut a = app(&TALK);
    a.tab().chat.id = Some("original".into());
    continue_with(&mut a, Connection::Claude);
    a.tab().chat.id = Some("second".into());
    a.tab().carry = None;
    a.tab().add_doc(Doc::new(false, "Claude yaptı.".into()));
    continue_with(&mut a, Connection::Codex);
    assert!(sends(&mut a, "Devam").contains("Claude yaptı."));
    ends(&mut a, "original", Err("Proje dizini bulunamadı.".into()));
    assert!(a.current().carry.is_some());
    let _ = sends(&mut a, "Devam");
    a.tab().apply_output(crate::worker::Output::Notice(
        huddlemux_core::stream::Event::Failure(Failure::of(Kind::Interrupted)),
    ));
    ends(&mut a, "original", Err(String::new()));
    assert!(a.current().carry.is_none(), "it may have read them");
}

#[test]
fn a_message_that_nobody_answered_goes_along_when_switching_back() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("original".into());
    continue_with(&mut a, Connection::Claude);
    a.tab().add_doc(Doc::new(true, "Sunucuyu kapat".into()));
    continue_with(&mut a, Connection::Codex);
    let t = a.current();
    assert_eq!(t.chat.id.as_deref(), Some("original"));
    let carry = t.carry.as_ref().unwrap();
    assert!(carry.count == 1 && carry.prefix.contains("Sunucuyu kapat"));
    let previous = t.continuation.as_ref().unwrap();
    assert_eq!(
        (previous.from, &previous.source),
        (Connection::Claude, &None)
    );
}

#[test]
fn a_third_assistant_gets_the_history_after_a_switch_there_and_back() {
    let third = Connection::LocalAcp(Profile::OpenCode);
    // Nothing was sent to the second one, or it failed before it had a session.
    for asked in [false, true] {
        let mut a = app(&TALK);
        a.tab().chat.id = Some("original".into());
        continue_with(&mut a, Connection::Claude);
        act(&mut a, Act::Review);
        let hidden = a.current().transfer.as_ref().unwrap().plan.excerpts[1]
            .text
            .clone();
        act(&mut a, Act::Toggle(1));
        act(&mut a, Act::Go(true));
        if asked {
            a.tab().add_doc(Doc::new(true, "Sunucuyu kapat".into()));
        }
        continue_with(&mut a, Connection::Codex);
        assert_eq!(a.current().carry.is_some(), asked);
        continue_with(&mut a, third);
        let prefix = &a.current().carry.as_ref().unwrap().prefix;
        assert!(
            prefix.contains(TALK[2].1) && !prefix.contains(&hidden),
            "{asked}"
        );
        assert_eq!(prefix.contains("Sunucuyu kapat"), asked);
    }
}

#[test]
fn a_third_assistant_is_not_held_to_the_room_of_one_that_was_never_asked() {
    let third = Connection::LocalAcp(Profile::OpenCode);
    let mut a = app(&TALK);
    a.tab().add_doc(Doc::new(false, "Gizli yanıt".into()));
    a.tab().chat.id = Some("original".into());
    continue_with(&mut a, Connection::Claude);
    act(&mut a, Act::Review);
    act(&mut a, Act::Toggle(3));
    act(&mut a, Act::Go(true));
    // Only the end had room there.
    let carry = a.tab().carry.as_mut().unwrap();
    carry.excerpts.drain(..2);
    carry.rebuild();
    assert!(!carry.prefix.contains(TALK[1].1));
    continue_with(&mut a, third);
    let carry = a.current().carry.as_ref().unwrap();
    for (_, text) in &TALK[1..] {
        assert_eq!(carry.prefix.matches(text).count(), 1, "{text}");
    }
    assert!(!carry.prefix.contains("Gizli yanıt"));
    // Without any of it the user has said no to all of them.
    let _ = a.update(Msg::RemoveContext);
    continue_with(&mut a, Connection::Claude);
    let carry = a.current().carry.as_ref();
    assert!(carry.is_none_or(|c| !c.prefix.contains(TALK[1].1)));
}

#[test]
fn what_was_left_out_once_stays_out_for_every_later_assistant() {
    let (third, fourth) = (
        Connection::LocalAcp(Profile::OpenCode),
        Connection::LocalAcp(Profile::Antigravity),
    );
    for (asked, all) in [(true, false), (false, false), (true, true)] {
        let mut a = app(&TALK);
        a.tab().add_doc(Doc::new(false, "Gizli yanıt".into()));
        a.tab().chat.id = Some("original".into());
        continue_with(&mut a, Connection::Claude);
        if all {
            let _ = a.update(Msg::RemoveContext);
        } else {
            act(&mut a, Act::Review);
            act(&mut a, Act::Toggle(3));
            act(&mut a, Act::Go(true));
        }
        if asked {
            if let Some(sent) = a.tab().carry.take() {
                a.tab().quotes_told(sent)
            }
            a.tab().chat.id = Some("second".into());
            a.tab().add_doc(Doc::new(true, "Soru".into()));
            a.tab().add_doc(Doc::new(false, "İkincinin yanıtı".into()));
        }
        // Neither of these two is asked anything.
        for to in [third, fourth] {
            continue_with(&mut a, to);
            let carry = a.current().carry.as_ref();
            let text = carry.map(|c| c.prefix.as_str()).unwrap_or_default();
            assert!(!text.contains("Gizli yanıt"), "{asked} {all}: {text}");
            assert_eq!(text.contains(TALK[2].1), !all, "{asked} {all}: {text}");
            assert_eq!(text.contains("İkincinin yanıtı"), asked);
        }
    }
}

#[test]
fn quotes_that_were_never_sent_are_not_taken_for_known() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("original".into());
    let answers = |a: &mut App, id: &str, text: &str| {
        let t = a.tab();
        t.chat.id = Some(id.into());
        // What waited went along with the message.
        if let Some(sent) = t.carry.take() {
            t.quotes_told(sent)
        }
        t.add_doc(Doc::new(true, format!("{text}?")));
        t.add_doc(Doc::new(false, text.into()));
    };
    continue_with(&mut a, Connection::Claude);
    answers(&mut a, "second", "İlk yanıt");
    continue_with(&mut a, Connection::Codex);
    assert!(
        a.current()
            .carry
            .as_ref()
            .unwrap()
            .prefix
            .contains("İlk yanıt")
    );
    // Codex is asked nothing.
    continue_with(&mut a, Connection::Claude);
    assert!(a.current().carry.is_none(), "it said that itself");
    answers(&mut a, "second", "Son yanıt");
    continue_with(&mut a, Connection::Codex);
    let prefix = &a.current().carry.as_ref().unwrap().prefix;
    assert!(prefix.contains("İlk yanıt") && prefix.contains("Son yanıt"));
    assert!(!prefix.contains(TALK[2].1), "it knows its own messages");
    continue_with(&mut a, Connection::LocalAcp(Profile::OpenCode));
    let prefix = &a.current().carry.as_ref().unwrap().prefix;
    for text in [TALK[2].1, "İlk yanıt", "Son yanıt"] {
        assert_eq!(
            prefix.matches(text).count(),
            1 + usize::from(text != TALK[2].1),
            "{text}"
        );
    }
}

const REVIEW: &str = "/review src";

#[test]
fn a_command_right_after_a_change_runs_and_the_quotes_wait_for_the_first_message() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("original".into());
    continue_with(&mut a, Connection::Claude);
    a.tab().commands = vec![info("review")];
    assert_eq!(sends(&mut a, REVIEW), REVIEW);
    let t = a.current();
    let through = t.continuation.as_ref().unwrap().through;
    assert!(t.carry.is_some() && t.spent.is_none());
    // The heading stands over the message that they go with.
    assert!(!t.docs[through].continued);
    ends(&mut a, "second", Ok(()));
    let told = sends(&mut a, "Devam et");
    let (quotes, words) = huddlemux_core::handoff::unpack(&told).unwrap();
    assert_eq!((quotes.len(), words), (TALK.len(), "Devam et"));
    ends(&mut a, "second", Ok(()));
    let t = a.current();
    assert!(t.carry.is_none() && t.docs[through + 2].continued);
    assert_eq!(sends(&mut a, "Son"), "Son");
}
#[test]
fn a_path_and_an_unknown_name_are_no_commands() {
    for words in ["/tmp/a.txt oku", "/yok bunu", "Şunu yap: /review"] {
        let mut a = app(&TALK);
        continue_with(&mut a, Connection::Claude);
        a.tab().commands = vec![info("review")];
        let told = sends(&mut a, words);
        assert_eq!(huddlemux_core::handoff::unpack(&told).unwrap().1, words);
        assert!(a.current().carry.is_none());
    }
}
#[test]
fn a_message_that_waits_for_the_command_takes_the_quotes_along() {
    let mut a = app(&TALK);
    a.tab().chat.id = Some("original".into());
    continue_with(&mut a, Connection::Claude);
    a.tab().commands = vec![info("review")];
    let _ = sends(&mut a, REVIEW);
    a.tab().draft = iced::widget::text_editor::Content::with_text("Devam et");
    let _ = a.update(Msg::Send);
    assert_eq!(a.current().followups.queue.rows().len(), 1);
    ends(&mut a, "second", Ok(()));
    let (worker, inbox) = crate::worker::Handle::idle();
    a.tab().worker = Some(worker);
    let _ = a.dequeue();
    let Ok(crate::worker::Command::Send(message)) = inbox.try_recv().map(|input| input.cmd) else {
        panic!("it goes out by itself")
    };
    let (quotes, words) = huddlemux_core::handoff::unpack(&message.text).unwrap();
    assert_eq!((quotes.len(), words), (TALK.len(), "Devam et"));
    assert!(a.current().carry.is_none());
}
fn info(name: &str) -> huddlemux_core::stream::CommandInfo {
    huddlemux_core::stream::CommandInfo {
        name: name.into(),
        description: String::new(),
        hint: String::new(),
    }
}
