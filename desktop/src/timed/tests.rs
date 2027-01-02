use super::*;
use crate::testing::Window as Screen;

#[test]
fn a_rejected_edit_keeps_the_form_and_its_text() {
    let mut a = App::new().0;
    let _ = a.update(Act::New.into());
    let Some(Window::Form(form)) = &mut a.timed.open else {
        panic!()
    };
    form.text = Content::with_text("my unsaved job");
    form.saving = Some(42);
    let _ = a.update(Act::Saved(42, Err("changed".into())).into());
    let Some(Window::Form(form)) = &a.timed.open else {
        panic!()
    };
    assert_eq!(form.text.text().trim(), "my unsaved job");
    assert_eq!(form.wrong.as_deref(), Some("changed"));
    assert!(form.saving.is_none());
}

#[test]
fn an_order_is_written_down_and_goes_out_in_a_chat_of_its_own() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    let _ = a.update(Act::Open.into());
    let _ = a.update(Act::New.into());
    let _ = a.update(Act::Keep.into());
    let seen = Screen::new().texts(&a);
    assert!(seen.iter().any(|t| t == "Ne yapılacağını yaz."));
    let paste = |words: &str| {
        let words = std::sync::Arc::new(words.to_owned());
        Action::Edit(iced::widget::text_editor::Edit::Paste(words))
    };
    let _ = a.update(Act::Text(paste("Testleri çalıştır")).into());
    let _ = a.update(Act::At("25:00".into()).into());
    let _ = a.update(Act::Keep.into());
    assert!(a.timed.all.is_empty());
    let _ = a.update(Act::At("8:30".into()).into());
    let says = |a: &App, words: &str| Screen::new().texts(a).iter().any(|t| t == words);
    assert!(says(&a, "Her gün 08:30’da çalışır"));
    let _ = a.update(Act::How(How::Picked).into());
    for bit in 0..7 {
        // Only the day of today is marked at first.
        let on = |a: &App| match &a.timed.open {
            Some(Window::Form(f)) => f.days & (1 << bit) != 0,
            _ => false,
        };
        if on(&a) != (bit < 6) {
            let _ = a.update(Act::Day(1 << bit).into());
        }
    }
    assert!(says(
        &a,
        "Pzt, Sal, Çar, Per, Cum, Cmt günleri 08:30’da çalışır"
    ));
    let _ = a.update(Act::Keep.into());
    let order = a.timed.all[0].clone();
    assert_eq!((order.at, order.days, order.on), (510, 0b011_1111, true));
    let seen = Screen::new().texts(&a);
    assert!(
        seen.iter()
            .any(|t| t.contains("08:30") && t.contains("Cmt")),
        "{seen:?}"
    );
    let _ = a.update(Act::On(order.id, false).into());
    assert!(!a.timed.all[0].on);
    let _ = a.update(Act::Drop(order.id).into());
    assert!(a.timed.all.is_empty());

    // Its folder is gone, so nothing is opened.
    let tabs = a.tabs.len();
    let gone = Timed {
        dir: "/yok/boyle/klasor".into(),
        ..order
    };
    let _ = a.update(Act::Read(Ok((Vec::new(), vec![gone]))).into());
    assert_eq!(a.tabs.len(), tabs);
    assert!(a.toast.as_ref().unwrap().words().contains("yerinde yok"));
}
#[test]
fn days_are_named_shortly() {
    assert_eq!(when::days(ALL_DAYS), "Her gün");
    assert_eq!(when::days(0b11111), "Hafta içi");
    assert_eq!(when::days(0b101), "Pzt, Çar");
}
#[test]
fn a_job_can_go_out_only_once() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    let _ = a.update(Act::New.into());
    let paste = std::sync::Arc::new("Rapor yaz".to_owned());
    let paste = Action::Edit(iced::widget::text_editor::Edit::Paste(paste));
    let _ = a.update(Act::Text(paste).into());
    let _ = a.update(Act::How(How::Once).into());
    let seen = Screen::new().texts(&a);
    assert!(seen.iter().any(|t| t.starts_with("Bir kez, ")), "{seen:?}");
    assert!(!seen.iter().any(|t| t == "Pzt"), "no day is asked for");
    let _ = a.update(Act::Keep.into());
    let order = &a.timed.all[0];
    assert_eq!((order.once, order.days, order.on), (true, 0, true));
}
#[test]
fn an_older_program_over_there_is_not_asked_to_send_once() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let _ = a.update(Act::New.into());
    let paste = std::sync::Arc::new("Rapor yaz".to_owned());
    let paste = Action::Edit(iced::widget::text_editor::Edit::Paste(paste));
    let _ = a.update(Act::Text(paste).into());
    let _ = a.update(Act::How(How::Once).into());
    let _ = a.update(Act::Keep.into());
    let why = "“Bir kez” için önce uzak bilgisayardaki Huddlemux’u güncelle.";
    let seen = Screen::new().texts(&a);
    assert!(seen.iter().any(|t| t == why), "{seen:?}");
}
#[test]
fn an_order_for_another_computer_begins_a_chat_there() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.far("Ofis", std::env::temp_dir());
    let _ = a.update(Act::New.into());
    let paste = std::sync::Arc::new("Testleri çalıştır".to_owned());
    let paste = Action::Edit(iced::widget::text_editor::Edit::Paste(paste));
    let _ = a.update(Act::Text(paste).into());
    let _ = a.update(Act::To(Connection::Claude).into());
    let _ = a.update(Act::Where(false).into());
    let _ = a.update(Act::Keep.into());
    let order = a.timed.all[0].clone();
    assert_eq!(order.dir, "/home/deniz/magaza");
    assert_eq!(order.far.as_ref().unwrap().1, "Ofis");
    let seen = Screen::new().texts(&a);
    assert!(seen.iter().any(|t| t.contains("magaza · Ofis")), "{seen:?}");
    let (open, tabs) = (a.current().id, a.tabs.len());
    let send = |a: &mut App, task: Task<Msg>| {
        for msg in crate::testing::answers(task) {
            if matches!(msg, Msg::Timed(_)) {
                let _ = a.update(msg);
            }
        }
    };
    let task = a.update(Act::Read(Ok((Vec::new(), vec![order]))).into());
    send(&mut a, task);
    assert_eq!((a.current().id, a.tabs.len()), (open, tabs + 1));
    let new = a.tabs.last().unwrap();
    assert!(new.ssh.is_some() && new.busy);
    assert_eq!(new.docs[0].raw, "Testleri çalıştır");

    // The history knows it, and gets the answer and the chat.
    a.tabs.last_mut().unwrap().chat.id = Some("s9".into());
    let task = a.jobs_follow();
    send(&mut a, task);
    let first = a.timed.past.all.last().unwrap().clone();
    assert_eq!(first["state"], "runs", "{first}");
    assert!(first["key"].as_str().unwrap().ends_with("s9"));
    let t = a.tabs.last_mut().unwrap();
    t.add_doc(crate::app::Doc::new(false, "Hepsi geçti.".into()));
    t.busy = false;
    let task = a.jobs_follow();
    send(&mut a, task);
    let v = a.timed.past.all.last().unwrap().clone();
    assert_eq!(
        (&v["state"], &v["words"]),
        (&"done".into(), &"Hepsi geçti.".into())
    );
    assert!(a.extra.jobs.is_empty());
    let task = a.update(Act::Past.into());
    send(&mut a, task);
    let id = v["id"].as_u64().unwrap();
    let _ = a.update(Act::Show(id).into());
    let seen = Screen::new().texts(&a);
    assert!(seen.iter().any(|t| t == "Hepsi geçti."), "{seen:?}");
    let _ = a.update(Act::PastGo(id).into());
    assert!(a.timed.open.is_none() && a.current().chat.id.as_deref() == Some("s9"))
}
#[test]
fn remote_history_is_only_visible_in_the_project_that_sent_it() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let space = a.far_place().unwrap().0;
    let row =
        huddlemux_core::json::parse(br#"{"id":1,"title":"Old project","state":"done"}"#).unwrap();
    let run = huddlemux_core::remote::bridge::keeper::Run::read(&row).unwrap();
    let _ = a.there_act(there::To::Told(space, Ok((Vec::new(), vec![run]))));
    assert_eq!(a.past_rows().count(), 1);
    a.far("Ev", std::env::temp_dir());
    assert_eq!(a.past_rows().count(), 0);
}

#[test]
fn a_remote_order_never_follows_the_form_to_a_different_project() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let _ = a.update(Act::New.into());
    let Some(Window::Form(form)) = &mut a.timed.open else {
        panic!()
    };
    assert!(form.there);
    form.text = Content::with_text("keep this here");
    form.far.as_mut().unwrap().0.push_str("-other");
    let _ = a.update(Act::Keep.into());
    let Some(Window::Form(form)) = &a.timed.open else {
        panic!()
    };
    assert!(form.wrong.is_some());
    assert_eq!(form.text.text().trim(), "keep this here");
}

#[test]
fn the_other_computer_sends_by_itself_what_was_put_there() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let heard = a.far_tells_back(|v| {
        let mut order = v["order"].clone();
        if !order.is_object() {
            order = serde_json::json!({"id":1,"provider":"codex","text":"Eski iş","at":540,"days":127,"on":true})
        }
        serde_json::json!({"orders":[order],"runs":[{"id":5,"provider":"codex","title":"Gece işi",
            "at":1_700_000_000,"end":1_700_000_090,"state":"done","words":"Her şey yolunda.","session":"s4"}]})
    });
    let send = |a: &mut App, act: Act| {
        let task = a.update(act.into());
        for msg in crate::testing::answers(task) {
            if matches!(msg, Msg::Timed(_)) {
                let _ = a.update(msg);
            }
        }
    };
    let sees = |a: &App, words: &str| Screen::new().texts(a).iter().any(|t| t.contains(words));
    send(&mut a, Act::Open);
    assert!(sees(&a, "Eski iş") && sees(&a, "uzakta kendisi çalışır"));
    send(&mut a, Act::New);
    assert!(sees(&a, "Ben bağlı değilken de çalışsın"));
    let paste = std::sync::Arc::new("Testleri çalıştır".to_owned());
    let paste = Action::Edit(iced::widget::text_editor::Edit::Paste(paste));
    send(&mut a, Act::Text(paste));
    send(&mut a, Act::Edits(true));
    send(&mut a, Act::Keep);
    assert!(a.timed.all.is_empty(), "nothing is kept on this computer");
    let put = heard.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        (&put["op"], &put["action"]),
        (&"timed".into(), &"put".into())
    );
    assert_eq!(put["order"]["edits"], true);
    assert_eq!(
        put["order"]["id"], 0,
        "the host assigns a fresh ID for new orders"
    );
    assert!(sees(&a, "Testleri çalıştır"));
    send(&mut a, Act::Past);
    send(&mut a, Act::Show(5));
    assert!(sees(&a, "Gece işi") && sees(&a, "Her şey yolunda."));

    // An older Ortak over there cannot, and the user reads what to do.
    let mut a = App::new().0;
    a.far_from("Ofis", std::env::temp_dir(), true);
    let _ = a.update(Act::New.into());
    assert!(sees(&a, "uzak bilgisayardaki Huddlemux’u güncelle"))
}
#[test]
fn a_remote_edit_keeps_the_disabled_state_and_the_revision_from_when_it_opened() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let space = a.far_place().unwrap().0;
    let sent = a.far_says(|_| Err("offline".into()));
    let order = Order {
        id: 11,
        revision: 2,
        provider: "codex".into(),
        text: "draft".into(),
        days: ALL_DAYS,
        on: false,
        ..Order::default()
    };
    let refresh = |a: &mut App, o| {
        let _ = a.there_act(there::To::Told(space.clone(), Ok((vec![o], vec![]))));
    };
    refresh(&mut a, order.clone());
    let _ = a.there_act(there::To::Change(order.id));
    refresh(
        &mut a,
        Order {
            revision: 3,
            on: true,
            ..order
        },
    );
    let save = a.update(Act::Keep.into());
    let Some(Window::Form(f)) = &a.timed.open else {
        panic!()
    };
    assert!(f.saving.is_some());
    let _ = crate::testing::answers(a.update(Act::Keep.into()));
    let replies = crate::testing::answers(save);
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["order"]["revision"], 2);
    assert_eq!(sent[0]["order"]["on"], false);
    drop(sent);
    a.far("Ev", std::env::temp_dir());
    for msg in replies {
        if matches!(msg, Msg::Timed(_)) {
            let _ = a.update(msg);
        }
    }
    let Some(Window::Form(f)) = &a.timed.open else {
        panic!()
    };
    assert!(f.saving.is_none() && f.wrong.is_some());
    assert_eq!(f.text.text().trim(), "draft");
}

#[test]
fn audit_failed_remote_save_keeps_form() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let heard = a.far_says(|_| Err("offline".into()));
    let _ = a.update(Act::New.into());
    let Some(Window::Form(form)) = &mut a.timed.open else {
        panic!("form missing")
    };
    form.text = Content::with_text("my unsaved job");
    let task = a.update(Act::Keep.into());
    for msg in crate::testing::answers(task) {
        if matches!(msg, Msg::Timed(_)) {
            let _ = a.update(msg);
        }
    }
    assert!(heard.lock().unwrap().iter().any(|v| v["action"] == "put"));
    assert!(
        matches!(&a.timed.open,Some(Window::Form(f)) if f.text.text().trim()=="my unsaved job")
    );
}

#[test]
fn audit_edit_of_disabled_schedule_stays_disabled() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    let _ = a.update(Act::New.into());
    let Some(Window::Form(f)) = &mut a.timed.open else {
        panic!()
    };
    f.text = Content::with_text("draft");
    let _ = a.update(Act::Keep.into());
    let id = a.timed.all[0].id;
    let _ = a.update(Act::On(id, false).into());
    assert!(!a.timed.all[0].on);
    let _ = a.update(Act::Change(id).into());
    let Some(Window::Form(f)) = &mut a.timed.open else {
        panic!()
    };
    f.text = Content::with_text("changed");
    let _ = a.update(Act::Keep.into());
    assert_eq!(a.timed.all[0].text, "changed");
    assert!(!a.timed.all[0].on);
}

/// A form of a new job with these words in it.
fn typing(a: &mut App, words: &str) {
    let _ = a.update(Act::New.into());
    let words = std::sync::Arc::new(words.to_owned());
    let paste = Action::Edit(iced::widget::text_editor::Edit::Paste(words));
    let _ = a.update(Act::Text(paste).into());
}
fn form(a: &App) -> Option<&Form> {
    match &a.timed.open {
        Some(Window::Form(f)) => Some(f),
        _ => None,
    }
}
#[test]
fn a_form_with_words_in_it_is_not_lost_by_escape_or_a_click_beside_it() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    // In the field Escape takes only the caret away.
    typing(&mut a, "Rapor yaz");
    let mut w = Screen::new();
    w.texts(&a);
    w.carry(&a, operation::focus(FIELD));
    let escape = |w: &mut Screen, a: &App| {
        w.key(a, iced::keyboard::key::Named::Escape, Default::default());
        w.taken
    };
    assert!(escape(&mut w, &a), "the window hears that a field took it");
    assert!(!escape(&mut w, &a), "the caret is gone");
    let _ = a.update(Msg::Mild(Box::new(Msg::Escape)));
    assert!(form(&a).is_some());
    for leave in [Msg::Escape, Act::Back.into()] {
        let _ = a.update(leave);
        assert!(form(&a).is_none());
        let _ = a.update(Msg::ToastAction);
        assert_eq!(form(&a).unwrap().text.text().trim(), "Rapor yaz");
    }
    // It can still be saved, and then nothing is offered any more.
    let _ = a.update(Act::Keep.into());
    assert_eq!(a.timed.all[0].text, "Rapor yaz");
    // One that nobody has touched goes at once.
    let _ = a.update(Act::Change(a.timed.all[0].id).into());
    let _ = a.update(Msg::Mild(Box::new(Msg::Escape)));
    assert!(a.timed.open.is_none() && a.toast.is_none());
}
#[test]
fn a_form_that_was_left_while_it_was_saved_comes_back_when_that_fails() {
    let mut a = App::new().0;
    typing(&mut a, "Rapor yaz");
    let saves = |a: &mut App| match &mut a.timed.open {
        Some(Window::Form(f)) => f.saving = Some(7),
        _ => panic!(),
    };
    saves(&mut a);
    let _ = a.update(Msg::Escape);
    assert!(a.timed.open.is_none() && a.toast.is_none());
    let _ = a.update(Act::Saved(7, Err("Disk dolu.".into())).into());
    assert!(a.toast.as_ref().unwrap().words().contains("Disk dolu."));
    let _ = a.update(Msg::ToastAction);
    let f = form(&a).unwrap();
    assert!(f.saving.is_none() && f.text.text().trim() == "Rapor yaz");
    saves(&mut a);
    let _ = a.update(Msg::Escape);
    let _ = a.update(Act::Saved(7, Ok(Vec::new())).into());
    assert!(a.timed.open.is_none() && a.toast.is_none());
}
#[test]
fn a_job_that_was_deleted_comes_back_at_its_place() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    for words in ["bir", "iki", "üç"] {
        typing(&mut a, words);
        let _ = a.update(Act::Keep.into());
    }
    let all = a.timed.all.clone();
    let tabs = a.tabs.len();
    let _ = a.update(Act::Drop(all[1].id).into());
    assert_eq!(a.timed.all.len(), 2);
    assert_eq!(a.tabs.len(), tabs, "a deleted job does not run");
    let _ = a.update(Msg::ToastAction);
    assert_eq!(a.timed.all, all);
}
#[test]
fn the_history_comes_back_after_it_was_cleared() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    let take = |a: &mut App, msg: Msg| {
        for msg in crate::testing::answers(a.update(msg)) {
            let _ = a.update(msg);
        }
    };
    let row = |id: u64| serde_json::json!({"id":id,"title":"Rapor","state":"done","at":id});
    a.timed.past.all = vec![row(1), row(2)];
    take(&mut a, Act::Past.into());
    take(&mut a, Act::Clear.into());
    assert!(a.timed.past.all.is_empty());
    // Another job has run meanwhile.
    a.timed.past.all.push(row(3));
    take(&mut a, Msg::ToastAction);
    assert_eq!(a.timed.past.all, [row(1), row(2), row(3)]);
}
#[test]
fn what_the_other_computer_keeps_is_deleted_only_by_a_second_press() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let space = a.far_place().unwrap().0;
    let sent = a.far_says(|_| Err("offline".into()));
    let order = |id| Order {
        id,
        revision: 2,
        provider: "codex".into(),
        text: "Yedekle".into(),
        days: ALL_DAYS,
        on: true,
        ..Order::default()
    };
    a.timed.open = Some(Window::List(None));
    let told = there::To::Told(space, Ok((vec![order(11), order(12)], vec![])));
    let _ = a.update(Act::There(told).into());
    let says = |a: &App| Screen::new().texts(a).iter().any(|t| t == "Silinsin mi?");
    let actions = || {
        let sent = sent.lock().unwrap();
        let sent = sent
            .iter()
            .map(|v| v["action"].as_str().unwrap().to_owned());
        sent.filter(|action| action != "list").collect::<Vec<_>>()
    };
    let press = |a: &mut App, act: Act| {
        let _ = crate::testing::answers(a.update(act.into()));
    };
    let drop = |id| Act::There(there::To::Drop(id, 2));
    press(&mut a, drop(11));
    assert!(says(&a) && actions().is_empty());
    // Another one is asked about anew, and the list that is read every minute changes nothing.
    press(&mut a, drop(12));
    press(&mut a, Act::Read(Ok((Vec::new(), Vec::new()))));
    assert!(says(&a) && actions().is_empty());
    press(&mut a, drop(12));
    assert!(!says(&a));
    assert_eq!(actions(), ["drop"]);
    // The same for the history over there.
    press(&mut a, Act::Past);
    press(&mut a, Act::Clear);
    press(&mut a, Act::Show(1));
    press(&mut a, Act::Clear);
    assert_eq!(actions(), ["drop"]);
    press(&mut a, Act::Clear);
    assert_eq!(actions(), ["drop", "clear"]);
}
#[test]
fn a_job_for_one_time_that_is_over_runs_again_with_a_new_time() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    typing(&mut a, "Rapor yaz");
    let _ = a.update(Act::How(How::Once).into());
    let _ = a.update(Act::Keep.into());
    // It has run and switched itself off.
    a.timed.all[0].on = false;
    let id = a.timed.all[0].id;
    let change = |a: &mut App, act: Act| {
        let _ = a.update(Act::Change(id).into());
        let _ = a.update(act.into());
        let _ = a.update(Act::Keep.into());
        std::mem::take(&mut a.timed.all[0].on)
    };
    assert!(
        !change(&mut a, Act::To(Connection::Claude)),
        "the same time"
    );
    assert!(!change(&mut a, Act::At("9:00".into())), "the same time");
    assert!(change(&mut a, Act::At("10:30".into())));
    assert!(change(&mut a, Act::How(How::Daily)));
    // One that repeats was switched off by the user.
    assert!(!change(&mut a, Act::At("11:30".into())));
}
#[test]
fn such_a_job_on_the_other_computer_runs_again_too() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let space = a.far_place().unwrap().0;
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.features.push(ONCE.into());
    let sent = a.far_says(|_| Err("offline".into()));
    let order = Order {
        id: 11,
        revision: 2,
        provider: "codex".into(),
        text: "Yedekle".into(),
        at: 540,
        once: true,
        ..Order::default()
    };
    let _ = a.there_act(there::To::Told(space, Ok((vec![order], vec![]))));
    for at in ["09:00", "10:30"] {
        let _ = a.there_act(there::To::Change(11));
        let _ = a.update(Act::At(at.into()).into());
        let _ = crate::testing::answers(a.update(Act::Keep.into()));
    }
    let sent = sent.lock().unwrap();
    let on: Vec<_> = sent.iter().map(|v| &v["order"]["on"]).collect();
    assert_eq!(on, [false, true]);
}
