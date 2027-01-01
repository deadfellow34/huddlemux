//! The pages about other computers, used the way a person uses them. What a
//! task would write or run is thrown away with the task.
use super::*;
use crate::{app::Menu, testing::Window};

mod steer;

#[test]
fn a_completed_receipt_finds_a_new_chat_missing_from_the_reconnect_list() {
    use super::follow::tests::{app, settle};
    use iced::widget::text_editor::Content;

    let (mut a, host) = app(true);
    let t = a.tab();
    let (id, turn) = (t.id, t.turn);
    t.chat.id = None;
    t.draft = Content::with_text("next");
    let s = t.ssh.as_mut().unwrap();
    let space = s.space.clone();
    let mut receipt = json!({"op":"send", "state":"done", "delivery":"accepted",
        "provider":"claude", "session":"later"});
    s.delivery.issue(&mut receipt, true).unwrap();
    s.uncertain = true;
    assert!(!moved::rejoin(t, &space, &[]));
    let link = a.ssh.links.get_mut(&space).unwrap();
    let generation = link.generation;
    link.features
        .push(huddlemux_core::remote::bridge::search::FEATURE.into());
    link.rows.clear();
    host.says(json!({"sessions":[
        {"provider":"codex","session":"later","key":9},
        {"provider":"claude","session":"later","key":10,"revision":2}
    ]}));
    host.says(json!({"v":1,"messages":[{"user":true,"text":"first"}],"revision":2,
        "older":"","active":false,"offset":0,"notice":"","delta":"","sessions":[],"writable":false}));
    let task = a.ssh_reply(generation, &space, id, turn, Op::Receipt, Ok((1, receipt)));
    settle(&mut a, task);
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    assert_eq!(t.chat.id.as_deref(), Some("later"));
    assert_eq!((s.key, s.revision, s.uncertain), (10, 2, false));
    assert_eq!(t.draft.text().trim(), "next");
    let asked = host.asked();
    assert!(
        asked
            .iter()
            .any(|v| v["op"] == "list" && v["query"] == "later")
    );
    assert!(asked.iter().any(|v| v["op"] == "read" && v["key"] == 10));
    assert!(!asked.iter().any(|v| v["op"] == "send"));
}

#[test]
fn automatic_selection_failure_releases_the_connection_and_keeps_backoff() {
    for (reply, tries) in [(Err("offline".into()), 1), (Ok(json!({})), GIVEN_UP)] {
        let mut a = app();
        a.page = Page::Usage;
        a.ssh.testing = true;
        a.ssh.automatic = true;
        let generation = a.ssh.generation;
        let id = a.ssh.form.id();
        a.ssh
            .auto_retries
            .insert(id.clone(), (1, std::time::Instant::now()));
        send(&mut a, Ui::Selected(generation, "project".into(), reply));
        assert!(a.page == Page::Usage);
        assert!(!a.ssh.automatic && a.ssh.candidate.is_none() && !a.ssh.testing);
        assert_eq!(a.ssh.auto_retries[&id].0, tries);
        assert_eq!(a.ssh.retry_errors.contains_key(&id), tries == GIVEN_UP);
    }
}

#[test]
fn a_lost_connection_still_comes_back_after_a_visit_to_the_computers() {
    let lost = || {
        let mut a = App::new().0;
        a.far("Ofis", std::env::temp_dir());
        a.page = Page::Chat;
        a.ssh.links.values().for_each(|link| link.pipe.close());
        a
    };
    let profile = |a: &App| a.ssh_link().unwrap().profile.clone();
    // The button above the message box leaves the chat in view.
    let mut pressed = lost();
    send(&mut pressed, Ui::Reconnect);
    assert!(pressed.page == Page::Chat && pressed.ssh.testing && pressed.ssh.automatic);
    // It was connected to in the list before the network was there again.
    let mut early = lost();
    early.ssh.profiles = vec![profile(&early)];
    let known = profile(&early);
    send(&mut early, Ui::Test(Some(known)));
    let turn = early.ssh.generation;
    send(&mut early, Ui::Tested(turn, Err("Zaman aşımı".into())));
    // The computer was only looked at.
    let mut looked = lost();
    let known = profile(&looked);
    send(&mut looked, Ui::Edit(known));
    // Its projects were listed and none was chosen.
    let mut listed = lost();
    listed.page = Page::Remote;
    listed.ssh.candidate = Some(Pipe::to(|_| Err("Yok.".into())));
    for mut a in [early, looked, listed] {
        assert!(a.page == Page::Remote && !a.ssh_may_return(false) && !a.ssh_may_return(true));
        let _ = a.update(Msg::Focus(a.current().id));
        assert!(a.page == Page::Chat && a.ssh_may_return(false));
        // A try that is on its way is not begun a second time.
        a.ssh.testing = true;
        assert!(!a.ssh_may_return(false));
    }
}

#[test]
fn a_try_that_the_network_ends_is_made_for_an_hour_and_one_that_was_refused_is_not() {
    // Tries a lost connection as often as the window does, and gives back how long that took.
    let tried = |says: &str| {
        let mut a = App::new().0;
        a.far("Ofis", std::env::temp_dir());
        a.page = Page::Chat;
        a.ssh.links.values().for_each(|link| link.pipe.close());
        a.tab().ssh.as_mut().unwrap().lost = true;
        let (space, link) = a.ssh.links.iter().next().unwrap();
        let (space, profile) = (space.clone(), link.profile.clone());
        let id = profile.id();
        a.ssh.auto_retries.insert(id.clone(), (0, Instant::now()));
        let mut took = 0;
        loop {
            let n = a.ssh.auto_retries[&id].0;
            assert_eq!(a.ssh_subscription().is_some(), n < a.ssh_most(&space));
            if n >= a.ssh_most(&space) {
                return (took / 60, n, a);
            }
            let pause = returns::backoff(n, false).as_secs();
            assert!((2..=120).contains(&pause));
            took += pause;
            a.ssh.auto_retries.get_mut(&id).unwrap().0 += 1;
            a.ssh.form = profile.clone();
            (a.ssh.automatic, a.ssh.testing) = (true, true);
            let why = transport::diagnose(says.as_bytes()).to_owned();
            let turn = a.ssh.generation;
            send(&mut a, Ui::Tested(turn, Err(why)));
            assert!(a.page == Page::Chat && a.popup.is_none());
        }
    };
    let status = |a: &App, words: &str| Window::new().spot(a, words).is_some();
    // How OpenSSH says it on Windows and on a Mac: no way there, or nobody there yet.
    for says in [
        "ssh: connect to host 10.0.0.2 port 22: Connection timed out",
        "ssh: connect to host 10.0.0.2 port 22: Network is unreachable",
        "ssh: connect to host 10.0.0.2 port 22: Unknown error",
        "ssh: connect to host 10.0.0.2 port 22: Connection refused",
        "ssh: Could not resolve hostname ofis.local: No such host is known.",
        "kex_exchange_identification: read: Connection reset by peer",
        "Timeout, server 10.0.0.2 not responding.",
    ] {
        let (minutes, _, a) = tried(says);
        assert!((50..=70).contains(&minutes), "{says}: {minutes}");
        assert!(
            !status(&a, "yeniden deneniyor"),
            "{says}: it does not any more"
        );
    }
    // A sign-in may lock the account, and a key is for the user to look at.
    for (says, most) in [
        ("deniz@10.0.0.2: Permission denied (publickey).", GIVEN_UP),
        ("Host key verification failed.", GIVEN_UP),
        ("REMOTE HOST IDENTIFICATION HAS CHANGED!", GIVEN_UP),
        (
            "Received disconnect from 10.0.0.2 port 22:2: Too many authentication failures",
            GIVEN_UP,
        ),
        ("Connection closed by 10.0.0.2 port 22", TRIES),
    ] {
        let (_, n, a) = tried(says);
        assert_eq!(n, most, "{says}");
        assert!(!status(&a, "yeniden deneniyor"), "{says}");
    }
}
#[test]
fn a_chat_says_that_its_lost_connection_is_still_tried() {
    let mut a = App::new().0;
    a.far("Ofis", std::env::temp_dir());
    a.page = Page::Chat;
    a.ssh.links.values().for_each(|link| link.pipe.close());
    a.tab().ssh.as_mut().unwrap().lost = true;
    let id = a.ssh_link().unwrap().profile.id();
    for tries in [1, 3, 12] {
        a.ssh
            .auto_retries
            .insert(id.clone(), (tries, Instant::now()));
        let w = &mut Window::new();
        assert!(w.spot(&a, "yeniden deneniyor").is_some(), "{tries}");
        assert!(w.spot(&a, "Vazgeç").is_some() && w.spot(&a, "/3").is_none());
    }
}

#[test]
fn an_answer_over_there_is_stopped_from_the_git_page_as_well() {
    use crate::shortcuts::Do;
    let (mut a, host) = super::follow::tests::app(true);
    a.page = Page::Git;
    let t = a.tab();
    (t.busy, t.turn) = (true, 1);
    assert!(a.heeds(&Msg::Do(Do::Stop)));
    let task = a.update(Msg::Do(Do::Stop));
    super::follow::tests::settle(&mut a, task);
    assert!(a.current().cancelled && !a.current().notice.is_empty());
    assert_eq!(host.asked()[0]["op"], "cancel");
    // On the page of the computers the same keys are about the shared chat.
    let t = a.tab();
    t.cancelled = false;
    a.page = Page::Remote;
    let _ = a.update(Msg::Do(Do::Stop));
    assert!(!a.current().cancelled);
}

#[test]
fn a_connection_that_comes_back_leaves_the_user_where_they_are() {
    const DIR: &str = "/home/deniz/magaza";
    let mut a = App::new().0;
    a.far_from("Ofis", std::env::temp_dir(), false);
    let far = a.current().id;
    // A new chat over there that nobody has written in yet, and one of this computer.
    a.active = 0;
    let link = a.ssh.links.values_mut().next().unwrap();
    let profile = link.profile.clone();
    let space = format!("{}#proje", profile.id());
    let (here, tabs) = (a.current().id, a.tabs.len());
    assert!(a.current().ssh.is_none() && here != far);
    for (page, tasks) in [
        (Page::Chat, true),
        (Page::Usage, false),
        (Page::Remote, false),
    ] {
        a.ssh.links[&space].pipe.close();
        (a.page, a.tasks, a.ssh.access) = (page, tasks, Access::Code);
        a.popup = Some(crate::app::Popup::Editors);
        let id = profile.id();
        a.ssh.auto_retries.insert(id.clone(), (1, Instant::now()));
        let mut profile = profile.clone();
        profile.last = "proje".into();
        let _ = a.ssh_reconnect(profile);
        assert!(a.ssh.testing && a.ssh.automatic && a.page == page);
        a.ssh.testing = false;
        a.ssh.hello = json!({"projects":[{"id":"proje","dir":DIR}],"features":["follow"]});
        a.ssh.candidate = Some(Pipe::to(|_| Err("Yok.".into())));
        let answer = json!({"dir":DIR,"list":{"sessions":[]},"providers":[]});
        let turn = a.ssh.generation;
        send(&mut a, Ui::Selected(turn, "proje".into(), Ok(answer)));
        let link = &a.ssh.links[&space];
        assert!(!link.pipe.closed() && link.knows("follow"));
        assert_eq!((a.current().id, a.tabs.len()), (here, tabs));
        assert!(a.page == page && a.tasks == tasks && a.popup.is_some());
        assert!(a.ssh.access == Access::Code && !a.ssh.automatic && !a.ssh.testing);
        assert!(!a.ssh.auto_retries.contains_key(&id));
    }
}

fn app() -> App {
    let mut a = App::new().0;
    a.ssh_saved();
    a
}
fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|t| t.contains(words))
}
fn send(a: &mut App, ui: Ui) {
    let _ = a.update(message(ui));
}
/// The first step to a new computer, with an address and a user typed in.
fn typed(a: &mut App, host: &str, user: &str) {
    let _ = a.update(page(Access::Ssh));
    send(a, Ui::Field(HOST, host.into()));
    send(a, Ui::Field(USER, user.into()));
}

#[test]
fn a_wrong_field_is_named_and_the_step_stays() {
    let mut a = app();
    let mut w = Window::new();
    for (host, user, port, field) in [
        ("ofis bilgisayarı", "deniz", "22", HOST),
        ("", "deniz", "22", HOST),
        ("-oProxyCommand", "deniz", "22", HOST),
        ("ofis", "", "22", USER),
        ("ofis", "de niz", "22", USER),
        ("ofis", "deniz", "0", PORT),
        ("ofis", "deniz", "+22", PORT),
        ("ofis", "deniz", "70000", PORT),
    ] {
        typed(&mut a, host, user);
        send(&mut a, Ui::Field(PORT, port.into()));
        for go in ["Devam", "Doğrudan bağlan"] {
            w.settle_on(&mut a, go);
            assert_eq!(a.ssh.flaw, Some(field), "{host} {user} {port}: {go}");
            assert_eq!(a.ssh.place(), 0);
            assert!(!a.ssh.testing);
            let why = a.ssh.form.flaw().unwrap().1;
            assert_eq!(a.ssh.error, why);
            // It stands under the field once, not over the page as well.
            let texts = w.texts(&a);
            assert_eq!(texts.iter().filter(|t| *t == why).count(), 1, "{texts:?}");
            // Typing takes it away.
            send(&mut a, Ui::Field(PORT, port.into()));
            assert!(a.ssh.flaw.is_none() && !has(&w.texts(&a), why));
        }
    }
}
#[test]
fn a_name_is_only_made_of_an_address_that_can_be_one() {
    let mut a = app();
    typed(&mut a, "ofis bilgisayarı", "deniz");
    send(&mut a, Ui::Next);
    assert_eq!(a.ssh.form.name, "");
    send(&mut a, Ui::Field(HOST, "ofis.ornek.ts.net".into()));
    send(&mut a, Ui::Next);
    assert_eq!(a.ssh.form.name, "ofis");
    // An address has no first word, and a name that was typed stays.
    typed(&mut a, "192.168.1.20", "deniz");
    send(&mut a, Ui::Next);
    assert_eq!(a.ssh.form.name, "192.168.1.20");
    typed(&mut a, "ofis", "deniz");
    send(&mut a, Ui::Field(NAME, "Çalışma odası".into()));
    send(&mut a, Ui::Next);
    assert_eq!(a.ssh.form.name, "Çalışma odası");
}
#[test]
fn an_address_with_a_user_fills_both() {
    let mut a = app();
    let _ = a.update(page(Access::Ssh));
    send(&mut a, Ui::Field(HOST, "deniz@ofis.ornek.ts.net".into()));
    let f = &a.ssh.form;
    assert_eq!(
        (f.user.as_str(), f.host.as_str(), f.name.as_str()),
        ("deniz", "ofis.ornek.ts.net", "ofis")
    );
    assert_eq!(f.address(), "deniz@ofis.ornek.ts.net");
    send(&mut a, Ui::Field(PORT, "2222".into()));
    assert_eq!(a.ssh.form.address(), "deniz@ofis.ornek.ts.net:2222");
}
#[test]
fn the_steps_follow_each_other_and_open_again() {
    let mut a = app();
    let mut w = Window::new();
    typed(&mut a, "ofis", "deniz");
    for (place, title) in [
        "Hangi bilgisayara bağlanacaksın?",
        "Bu bilgisayarın anahtarı",
        "Uzak bilgisayarın kimliği",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(a.ssh.place(), place as u64);
        assert!(has(&w.texts(&a), title));
        if place < 2 {
            w.settle_on(&mut a, "Devam")
        }
    }
    let texts = w.texts(&a);
    assert!(has(&texts, "StrictHostKeyChecking=ask") && has(&texts, "-l deniz ofis"));
    assert!(texts.iter().any(|t| t == "Bağlan"), "{texts:?}");
    // The steps that are behind are buttons, the one in view is not.
    assert!(w.clicked(&a, "Kimlik").is_empty());
    w.click(&mut a, "Bilgisayar");
    assert_eq!(a.ssh.place(), 0);
    assert_eq!(a.ssh.form.host, "ofis");
}
#[test]
fn a_changed_key_is_met_with_no_command_at_all() {
    let mut a = app();
    let mut w = Window::new();
    typed(&mut a, "ofis", "deniz");
    send(&mut a, Ui::Next);
    a.ssh_failed(Trouble::Unknown);
    assert_eq!(a.ssh.place(), 2);
    let texts = w.texts(&a);
    assert!(has(&texts, "henüz tanınmıyor") && has(&texts, "StrictHostKeyChecking=ask"));
    assert!(!has(&texts, "Daha önce bağlandıysan"));
    a.ssh_failed(Trouble::Changed);
    assert_eq!(a.ssh.place(), 2);
    let texts = w.texts(&a);
    for words in ["güven kaydını silme", "Yeniden dene", "Bağlantı durduruldu"] {
        assert!(has(&texts, words), "{words}: {texts:?}")
    }
    for words in ["StrictHostKeyChecking", "ssh-keygen", "known_hosts", "yes"] {
        assert!(!has(&texts, words), "{words}: {texts:?}")
    }
    assert!(!texts.iter().any(|t| t == "Bağlan"));
    // Another step does not make it forgotten, a new try starts from the warning.
    send(&mut a, Ui::Step(Step::Key));
    assert!(has(&w.texts(&a), "Bağlantı durduruldu"));
    send(&mut a, Ui::Step(Step::Verify));
    assert!(!has(&w.texts(&a), "ssh-keygen"));
}
/// Whoever set the computer up again finds the way on, and compares the new key.
#[test]
fn a_key_that_the_user_changed_himself_is_compared_again() {
    let mut a = app();
    let mut w = Window::new();
    typed(&mut a, "Ofis", "deniz");
    send(&mut a, Ui::Field(PORT, "2222".into()));
    send(&mut a, Ui::Next);
    a.ssh_failed(Trouble::Changed);
    w.settle_on(&mut a, "Sistemi ben yeniden kurdum");
    let texts = w.texts(&a);
    assert!(has(&texts, "ssh-keygen -R \"[ofis]:2222\""), "{texts:?}");
    assert!(has(&texts, "güven kaydını silme"), "the warning stays");
    assert!(!has(&texts, "StrictHostKeyChecking"));
    // Only the comparison leads to the button that connects.
    send(&mut a, Ui::Anew);
    let texts = w.texts(&a);
    assert!(has(&texts, "StrictHostKeyChecking=ask") && has(&texts, "parmak izini"));
    assert!(has(&texts, "henüz tanınmıyor") && !has(&texts, "ssh-keygen -R"));
    assert!(texts.iter().any(|t| t == "Bağlan"));
    // The next changed key is met like the first one.
    a.ssh_failed(Trouble::Changed);
    assert!(!has(&w.texts(&a), "ssh-keygen"));
}
#[test]
fn a_refused_key_is_tried_again_at_once() {
    let mut a = app();
    let mut w = Window::new();
    typed(&mut a, "ofis", "deniz");
    send(&mut a, Ui::Next);
    assert!(w.texts(&a).iter().any(|t| t == "Devam"));
    a.ssh_failed(Trouble::Refused);
    let texts = w.texts(&a);
    assert!(has(&texts, "deniz@ofis girişi kabul etmedi"));
    assert!(!texts.iter().any(|t| t == "Devam"));
    let again = w.clicked(&a, "Yeniden bağlan");
    assert!(matches!(
        again.as_slice(),
        [Msg::Ssh(ui)] if matches!(**ui, Ui::Test(None))
    ));
    // What went wrong is over with the next step.
    send(&mut a, Ui::Step(Step::Device));
    assert!(a.ssh.error.is_empty());
}
#[test]
fn a_saved_computer_tells_in_its_own_row_how_it_goes() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(page(Access::Connect));
    a.ssh_trying();
    let texts = w.texts(&a);
    assert!(has(&texts, "Bağlanıyor…"));
    let rows = texts.iter().filter(|t| *t == "Bağlan").count();
    assert_eq!(rows, 2, "{texts:?}");
    w.click(&mut a, "İptal");
    assert!(!a.ssh.testing && a.ssh.access == Access::Connect);
    assert!(!has(&w.texts(&a), "Bağlanıyor…"));
    // The answer of a try that was given up changes nothing.
    let old = a.ssh.generation - 1;
    send(&mut a, Ui::Tested(old, Err("geç".into())));
    assert!(a.ssh.error.is_empty() && a.ssh.access == Access::Connect);
}
#[test]
fn a_failure_opens_the_step_that_helps() {
    let mut a = app();
    let mut w = Window::new();
    for (trouble, place) in [
        (Trouble::Refused, 1),
        (Trouble::Unknown, 2),
        (Trouble::Changed, 2),
    ] {
        let _ = a.update(page(Access::Connect));
        a.ssh_trying();
        a.ssh_failed(trouble);
        assert_eq!((a.ssh.access, a.ssh.place()), (Access::Ssh, place));
        // It names the computer that it is about.
        let told = transport::told(trouble.words(), &a.ssh.form.address());
        assert!(has(&w.texts(&a), &told), "{told}");
        // The way leads to the saved one, not to a second one.
        assert_eq!(a.ssh.edit, Some(a.ssh.profiles[2].id()));
    }
}
#[test]
fn a_changed_computer_is_kept_in_its_place_without_a_connection() {
    let mut a = app();
    let mut w = Window::new();
    a.far("Ofis", "/srv/proje".into());
    let ofis = a.ssh.profiles[0].clone();
    // Its new name is seen where it is connected as well.
    send(&mut a, Ui::Edit(ofis.clone()));
    assert!(w.texts(&a).iter().any(|t| t == "Bilgisayarı düzenle"));
    assert!(w.clicked(&a, "Kaydet").is_empty(), "nothing to save yet");
    send(&mut a, Ui::Field(NAME, "Büro".into()));
    w.click(&mut a, "Kaydet");
    assert_eq!(a.ssh.access, Access::Connect);
    let names =
        |a: &App| -> Vec<String> { a.ssh.profiles.iter().map(|p| p.name.clone()).collect() };
    assert_eq!(names(&a), ["Büro", "Ev sunucusu", "Yedekleme makinesi"]);
    assert_eq!(a.ssh_link().unwrap().profile.name, "Büro");
    assert!(!a.ssh.testing);
    // Another address, in the same place.
    let home = a.ssh.profiles[1].clone();
    send(&mut a, Ui::Edit(home));
    send(&mut a, Ui::Field(PORT, "22".into()));
    send(&mut a, Ui::Save);
    assert_eq!(a.ssh.profiles[1].address(), "deniz@192.168.1.20");
    assert_eq!(a.ssh.profiles.len(), 3);
    // The address of another one: they become one.
    let last = a.ssh.profiles[2].clone();
    send(&mut a, Ui::Edit(last));
    send(&mut a, Ui::Field(HOST, "deniz@ofis".into()));
    send(&mut a, Ui::Save);
    assert_eq!(names(&a), ["Ev sunucusu", "Yedekleme makinesi"]);
    assert_eq!(a.ssh.profiles[1].id(), ofis.id());
}
#[test]
fn a_computer_is_only_forgotten_after_a_yes() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(page(Access::Connect));
    let id = a.ssh.profiles[1].id();
    let ask = |a: &mut App| send(a, Ui::Doubt(Some(id.clone())));
    let asked = "“Ev sunucusu” unutulsun mu?";
    ask(&mut a);
    assert!(has(&w.texts(&a), asked));
    w.settle_on(&mut a, "Vazgeç");
    assert!(!has(&w.texts(&a), asked));
    // Escape says no as well, and only the next one closes the settings.
    ask(&mut a);
    let _ = a.update(Msg::Escape);
    assert!(a.settings_open() && !has(&w.texts(&a), asked));
    // Whoever goes away does not find the question again.
    ask(&mut a);
    let _ = a.update(Msg::Page(Page::Usage));
    let _ = a.update(Msg::Page(Page::Remote));
    assert!(!has(&w.texts(&a), asked));
    ask(&mut a);
    let _ = a.update(Msg::SettingsDone);
    assert!(!a.settings_open() && a.ssh.doubt.is_none());
    assert_eq!(a.ssh.profiles.len(), 3);
    let _ = a.update(page(Access::Connect));
    ask(&mut a);
    w.settle_on(&mut a, "Unut");
    let names: Vec<_> = a.ssh.profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Ofis", "Yedekleme makinesi"]);
}
#[test]
fn what_else_a_computer_can_do_is_said_in_words() {
    let mut a = app();
    let mut w = Window::new();
    a.far("Ofis", "/srv/proje".into());
    let _ = a.update(page(Access::Connect));
    let words = ["Başka bir proje aç", "Düzenle", "Bağlantıyı kes", "Unut"];
    let shown = |w: &mut Window, a: &App| {
        let texts = w.texts(a);
        words.map(|words| texts.iter().any(|t| t == words))
    };
    assert_eq!(shown(&mut w, &a), [false; 4]);
    let [near, far] = [0, 1].map(|i| a.ssh.profiles[i].id());
    // The one that is connected lets go, the other one can be forgotten.
    send(&mut a, Ui::Unfold(near.clone()));
    assert_eq!(shown(&mut w, &a), [true, true, true, false]);
    send(&mut a, Ui::Unfold(far.clone()));
    assert_eq!(shown(&mut w, &a), [true, true, false, true]);
    w.settle_on(&mut a, "Unut");
    assert!(has(&w.texts(&a), "unutulsun mu?"));
    send(&mut a, Ui::Doubt(None));
    send(&mut a, Ui::Unfold(far));
    assert_eq!(shown(&mut w, &a), [false; 4]);
}
#[test]
fn the_projects_of_a_computer_open_with_a_press() {
    let mut a = app();
    let mut w = Window::new();
    typed(&mut a, "ofis", "deniz");
    a.ssh_hello();
    assert_eq!(a.ssh.place(), 3);
    let texts = w.texts(&a);
    for words in [
        "magaza",
        "kargo-takip",
        "Linux üzerinde Huddlemux 0.9.3",
        "Codex",
    ] {
        assert!(has(&texts, words), "{words}: {texts:?}")
    }
    let sent = w.clicked(&a, "kargo-takip");
    let [Msg::Ssh(event)] = sent.as_slice() else {
        panic!("one message, not {}", sent.len())
    };
    assert!(matches!(&**event, Ui::Select(id) if id == "b"));
}
#[test]
fn a_folder_has_its_last_name_on_every_system() {
    for (dir, name) in [
        ("/home/deniz/magaza", "magaza"),
        ("/home/deniz/magaza/", "magaza"),
        (r"C:\Users\deniz\magaza", "magaza"),
        ("/", "/"),
        ("", ""),
    ] {
        assert_eq!(computers::folder(dir), name)
    }
}
/// How a chat of another computer stands is told over its message box.
#[test]
fn a_far_project_does_not_hide_what_happens_elsewhere() {
    let mut a = App::new().0;
    a.left = true;
    a.tab().title = "Kargo takibi".into();
    a.tab().chat.cwd = "/projeler/kargo".into();
    a.tab().add_doc(crate::app::Doc::new(true, "Bak".into()));
    let near = a.current().id;
    a.far("Ofis", "/srv/proje".into());
    let far = a.current().id;
    // Nothing goes on there, so the list is only that of the project.
    let quiet = Window::new().texts(&a);
    assert!(!has(&quiet, "Kargo takibi") && !has(&quiet, "Başka yerlerde"));
    let i = a.tabs.iter().position(|t| t.id == near).unwrap();
    a.tabs[i].busy = true;
    let runs = Window::new().texts(&a);
    assert!(has(&runs, "Başka yerlerde") && has(&runs, "Kargo takibi"));
    assert!(has(&runs, "kargo") && has(&runs, "Çalışıyor"));
    // An answer that came in the meantime stays until it was seen.
    (a.tabs[i].busy, a.tabs[i].fresh) = (false, true);
    assert!(has(&Window::new().texts(&a), "Yanıt hazır"));
    // What waits for the user stands on top, also a chat of another computer.
    a.far("Ev", "/srv/baska".into());
    let ask = crate::worker::Request::new(far, 0, 1, "Bash".into(), "{}".into());
    a.tabs.iter_mut().find(|t| t.id == far).unwrap().pending = vec![ask];
    let lines = a.elsewhere(a.ink());
    let words: Vec<_> = lines.iter().map(|l| l.state.words.as_str()).collect();
    assert_eq!(words, ["İzin bekliyor", "Yanıt hazır"]);
    // The list leads there, and the button beside the name back to this computer.
    let mut w = Window::new();
    let press = w.clicked(&a, "Kargo takibi");
    assert!(
        press
            .iter()
            .any(|m| matches!(m, Msg::Focus(id) if *id == near))
    );
    send(&mut a, Ui::Local);
    assert_eq!(a.current().id, near);
}
#[test]
fn an_older_host_takes_ultracode_only_in_place_of_a_level() {
    let levels = "low high ultracode";
    for (model, all, typed) in [
        (
            json!({"name":"opus","levels":levels,"both":true}),
            "auto low high high+ultracode",
            "high+ultracode",
        ),
        (
            json!({"name":"opus","levels":levels}),
            "auto low high ultracode",
            "ultracode",
        ),
    ] {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/proje".into());
        let space = a.current().ssh.as_ref().unwrap().space.clone();
        a.ssh.links.get_mut(&space).unwrap().providers =
            json!([{"bin":"claude","installed":true,"models":[model]}]);
        let _ = a.update(Msg::Pick("effort".into(), "high".into()));
        let _ = a.update(Msg::Menu(crate::app::Menu::Effort));
        let rows = a.picker().unwrap();
        let ids: Vec<_> = rows.iter().map(|r| r.id()).collect();
        assert_eq!(ids.join(" "), all);
        let _ = a.slash("/effort ultracode");
        assert_eq!(a.current().chat.effort.as_deref(), Some(typed));
    }
}
#[test]
fn automatic_effort_uses_the_remote_model_and_then_the_actual_turn() {
    let mut a = app();
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.connection = Connection::Codex;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().providers = json!([{
        "bin":"codex","installed":true,"default":"gpt-6.3-astra","default_effort":"medium",
        "models":[{"name":"gpt-6.3-astra","levels":"low medium high","default_effort":"medium"},
                  {"name":"gpt-6.2-sol","levels":"low high","default_effort":"low"}]
    }]);
    let _ = a.update(Msg::Menu(Menu::Effort));
    assert_eq!(a.effort_level().as_deref(), Some("medium"));
    assert_eq!(a.picker().unwrap()[0].hint, "Şu an orta");
    a.tab().state.effort = "high".into();
    let rows = a.picker().unwrap();
    assert!(rows[0].on && !rows[3].on);
    assert_eq!(rows[0].hint, "Şu an yüksek");
    assert_eq!(a.effort_level().as_deref(), Some("high"));
    let _ = a.update(Msg::Pick("model".into(), "gpt-6.2-sol".into()));
    assert_eq!(a.effort_level().as_deref(), Some("low"));
    let _ = a.update(Msg::Pick("effort".into(), "high".into()));
    let _ = a.update(Msg::Menu(Menu::Effort));
    assert_eq!(a.picker().unwrap()[0].hint, "Düşük");
    assert_eq!(a.effort_level().as_deref(), Some("high"));
    // An older host offers choices without reporting a default.
    a.ssh.links.get_mut(&space).unwrap().providers[0]["models"][1]["default_effort"] = Value::Null;
    let _ = a.update(Msg::Pick("effort".into(), "auto".into()));
    let _ = a.update(Msg::Menu(Menu::Effort));
    assert_eq!(a.picker().unwrap()[0].hint, "Düzey bildirilmedi");
}

#[test]
fn the_models_of_another_computer_have_the_names_people_use() {
    let rows = |provider: Connection, own: Value, menu| {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/proje".into());
        let t = a.tab();
        t.chat.connection = provider;
        let space = t.ssh.as_ref().unwrap().space.clone();
        a.ssh.links.get_mut(&space).unwrap().providers = json!([own]);
        let _ = a.update(Msg::Menu(menu));
        let rows = a.picker().unwrap();
        let row = |r: &crate::composer::Choice| format!("{} ({}{})", r.title, r.hint, r.about);
        rows.iter().map(row).collect::<Vec<_>>().join(", ")
    };
    let claude = json!({"bin":"claude","installed":true,"default":"opus","models":[
        {"name":"opus","levels":"low"},{"name":"claude-opus-5-5","levels":"low high"}
    ]});
    let shown =
        "Otomatik (Asistanın varsayılanı), Opus (Her zaman en yenisi), Opus 5.5 (claude-opus-5-5)";
    assert_eq!(rows(Connection::Claude, claude, Menu::Model), shown);
    let codex = json!({"bin":"codex","installed":true,"default":"gpt-6.3-astra","models":[
        {"name":"gpt-6.2-sol","levels":"low"},{"name":"gpt-6.3-astra","levels":"high"}
    ]});
    let shown = "Otomatik (Asistanın varsayılanı), GPT-6.2 Sol (gpt-6.2-sol), GPT-6.3 Astra (gpt-6.3-astra)";
    assert_eq!(rows(Connection::Codex, codex.clone(), Menu::Model), shown);
    // An older host has the families only, and the menu says why.
    let old = json!({"bin":"claude","installed":true,"models":[{"name":"opus","levels":"low"}]});
    let shown = "Otomatik (Asistanın varsayılanı), Opus (Her zaman en yenisi), Tek tek modeller (Uzak bilgisayardaki Huddlemux güncellenince burada çıkar.)";
    assert_eq!(rows(Connection::Claude, old, Menu::Model), shown);
    // The levels are those of the model that is used without a choice.
    let levels = rows(Connection::Codex, codex, Menu::Effort);
    assert!(
        levels.contains("Yüksek") && !levels.contains("Düşük"),
        "{levels}"
    );
}
#[test]
fn a_far_chat_tells_how_it_stands_and_what_helps() {
    fn all(a: &mut App, change: impl FnOnce(&mut Target, &mut Link)) -> Vec<String> {
        let space = a.current().ssh.as_ref().unwrap().space.clone();
        let mut link = a.ssh.links.remove(&space).unwrap();
        change(a.tab().ssh.as_mut().unwrap(), &mut link);
        a.ssh.links.insert(space, link);
        Window::new().texts(a)
    }
    let mut a = App::new().0;
    a.far("Ofis", "/srv/proje".into());
    let writes = all(&mut a, |_, _| ());
    assert!(has(&writes, "Bağlı") && !has(&writes, "Yazmayı kapat"));
    let reads = all(&mut a, |_, l| l.write = false);
    assert!(has(&reads, "asistan magaza klasöründe") && has(&reads, "Yazmayı aç"));
    let missing = all(&mut a, |_, l| {
        l.write = true;
        l.providers = json!([])
    });
    let words = "Ofis üzerinde Claude Code kurulu değil";
    assert!(has(&missing, words) && has(&missing, "Asistan seç"));
    let unsure = all(&mut a, |s, _| s.uncertain = true);
    assert!(has(&unsure, "Son isteğin sonucu bilinmiyor") && has(&unsure, "Geçmişi yenile"));
    let watched = all(&mut a, |s, _| {
        s.uncertain = false;
        s.terminal = "tty1".into()
    });
    // It rests there, and this Ortak lets go of it.
    assert!(has(&watched, "Burada devam et") && !has(&watched, "Terminalde çalışıyor"));
    let old = all(&mut a, |_, l| l.features.clear());
    assert!(has(&old, "Terminalde çalışıyor") && !has(&old, "Burada devam et"));
    let released = all(&mut a, |s, _| s.released = true);
    assert!(has(&released, "Burada devam et"));
    let lost = all(&mut a, |s, _| s.lost = true);
    assert!(
        has(&lost, "Ofis bağlantısı kesildi") && has(&lost, "Yeniden bağlan"),
        "{lost:?}"
    );
}
#[test]
fn a_host_tells_that_a_review_can_have_a_subject() {
    let told = |version: &str, features: &[&str]| {
        super::work::focuses(&json!({"version":version,"features":features}))
    };
    assert!(told("0.11.0", &["work", "review-focus"]));
    // This one knew it and did not say so.
    assert!(told("0.10.0", &["work"]));
    assert!(!told("0.9.3", &["work"]) && !super::work::focuses(&json!({})));
}
#[test]
fn the_other_computer_is_named_and_the_way_back_stands_there_in_words() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(Msg::Size(iced::Size::new(1300., 800.)));
    let title = "Bu bilgisayara dön";
    assert!(!has(&w.texts(&a), title) && !has(&w.texts(&a), "SSH"));
    let here = a.current().id;
    a.far("Ofis", "/srv/proje".into());
    let link = a.ssh.links.values_mut().next().unwrap();
    link.profile.host = "192.168.1.20".into();
    let texts = w.texts(&a);
    let is = |what: &str| texts.iter().any(|t| t == what);
    assert!(is("Ofis") && is("SSH") && is("Uzak bilgisayar"));
    // One name everywhere. The address stands in the hints only.
    assert!(!has(&texts, "192.168.1.20"), "{texts:?}");
    assert_eq!(a.window_title(), "Ofis - Huddlemux Desktop");
    // The menu of the projects has the way back as well.
    let _ = a.update(Msg::Projects);
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == "Bu bilgisayar") && !has(&texts, "Klasör aç…"));
    let _ = a.update(Msg::Projects);
    a.ssh.links.values().next().unwrap().pipe.close();
    assert!(has(&w.texts(&a), "Bağlantı kesildi"));
    w.settle_on(&mut a, title);
    assert_eq!(a.current().id, here);
    assert_eq!(a.window_title(), "Huddlemux Desktop");
    assert!(!has(&w.texts(&a), title));
}
/// A window that is there for the first saved computer.
fn window() -> App {
    let mut a = app();
    let own = window::Own::sample(a.ssh.profiles[0].clone());
    let _ = a.ssh_enter(own);
    a.ssh_saved();
    a
}
#[test]
fn a_saved_computer_opens_in_a_window_of_its_own() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(page(Access::Connect));
    let (tabs, here) = (a.tabs.len(), a.current().id);
    let home = a.ssh.profiles[1].clone();
    for (ui, projects) in [
        (Ui::Test(Some(home.clone())), false),
        (Ui::Projects(home.clone()), true),
    ] {
        send(&mut a, ui);
        assert!(has(&w.texts(&a), "yeni pencerede açılıyor."));
        assert_eq!((a.tabs.len(), a.current().id), (tabs, here));
        assert!(!a.ssh.testing && a.page == Page::Remote, "{projects}");
        send(&mut a, Ui::Opened(home.clone(), projects, Ok(true)));
    }
    send(&mut a, Ui::Opened(home.clone(), false, Ok(false)));
    assert!(has(&w.texts(&a), "zaten açıktı, öne getirildi."));
    assert!(!a.ssh.testing);
    // Pressed twice, it is opened once.
    a.toast = None;
    send(&mut a, Ui::Test(Some(home.clone())));
    assert!(a.toast.take().is_some());
    send(&mut a, Ui::Projects(home.clone()));
    assert!(a.toast.is_none());
    // Without a new window it goes on in this one, and says so.
    send(&mut a, Ui::Opened(home.clone(), false, Err("Yok.".into())));
    assert!(a.ssh.testing && a.ssh.direct);
    assert!(has(&w.texts(&a), "Yeni pencere açılamadı, "));
    a.ssh.abort();
    send(&mut a, Ui::Test(Some(home)));
    assert!(a.ssh.testing, "it stays here from now on");
}
#[test]
fn a_computer_that_is_open_here_stays_here() {
    let mut a = app();
    a.far("Ofis", "/srv/proje".into());
    let there = a.current().id;
    let _ = a.update(Msg::New(Connection::Claude));
    let ofis = a.ssh.profiles[0].clone();
    a.active = 0;
    send(&mut a, Ui::Test(Some(ofis.clone())));
    assert!(a.current().ssh.is_some() && a.toast.is_none());
    send(&mut a, Ui::Projects(ofis));
    assert!(a.ssh.testing && !a.ssh.direct);
    assert!(a.tabs.iter().any(|t| t.id == there));
}
#[test]
fn a_new_computer_gets_its_window_when_a_project_was_chosen() {
    let mut a = app();
    let _ = a.update(page(Access::Ssh));
    typed(&mut a, "yeni", "deniz");
    send(&mut a, Ui::Test(None));
    assert!(a.ssh.testing);
    a.ssh_hello();
    a.ssh.testing = false;
    a.ssh.candidate = Some(Pipe::to(|_| Err("Yok.".into())));
    let answer = json!({"dir":"/home/deniz/notlar","list":{"sessions":[]},"providers":[]});
    let turn = a.ssh.generation;
    send(&mut a, Ui::Selected(turn, "c".into(), Ok(answer)));
    // It is saved, first in the list, and nothing of it is in this window.
    assert_eq!(
        (a.ssh.profiles.len(), a.ssh.profiles[0].last.as_str()),
        (4, "c")
    );
    assert!(a.ssh.links.is_empty() && a.tabs.iter().all(|t| t.ssh.is_none()));
    assert!(a.ssh.candidate.is_none() && a.ssh.access == Access::Connect);
    assert!(has(&Window::new().texts(&a), "yeni pencerede açılıyor."));
}
#[test]
fn the_window_of_a_computer_shows_how_it_goes_and_nothing_of_this_one() {
    let mut a = window();
    let mut w = Window::new();
    let title = a.window_title();
    assert_eq!(title, "Ofis - Huddlemux Desktop");
    let texts = w.texts(&a);
    assert!(has(&texts, "Bağlanıyor…") && has(&texts, "SSH") && has(&texts, "Ofis"));
    for foreign in [
        "Yeni sohbet",
        "Tüm projeler",
        "Bu bilgisayara dön",
        "Ayarlar",
    ] {
        assert!(!has(&texts, foreign), "{foreign}");
    }
    // Nothing can be written before there is a chat.
    assert!(!a.heeds(&Msg::Do(crate::shortcuts::Do::NewChat)));
    let _ = a.update(Msg::TypeOn("x".into()));
    assert!(a.current().draft.text().trim().is_empty());
    w.click(&mut a, "İptal");
    assert!(!a.ssh.testing && has(&w.texts(&a), "Bağlı değil"));
    w.click(&mut a, "Bağlan");
    assert!(a.ssh.testing);
    // What went wrong stands there with the step that helps.
    a.ssh_failed(Trouble::Unknown);
    assert_eq!(a.ssh.place(), 2);
    let texts = w.texts(&a);
    assert!(has(&texts, "Uzak bilgisayarın kimliği") && has(&texts, "Ofis"));
}
#[test]
fn the_window_of_a_computer_has_only_chats_of_that_one() {
    let mut a = window();
    let mut w = Window::new();
    let _ = a.update(Msg::Size(iced::Size::new(1300., 800.)));
    a.ssh.abort();
    a.far("Ofis", "/srv/proje".into());
    a.page = Page::Chat;
    assert_eq!(a.tabs.len(), 1, "the empty chat of the start is gone");
    let texts = w.texts(&a);
    assert!(has(&texts, "Ofis") && !has(&texts, "Bu bilgisayara dön"));
    let _ = a.update(Msg::Projects);
    let texts = w.texts(&a);
    assert!(has(&texts, "Yolunu yazarak klasör aç…") && !has(&texts, "Bu bilgisayar"));
    assert!(!has(&texts, "Ev sunucusu") && !has(&texts, "Tüm projeler"));
    let _ = a.update(Msg::Projects);
    // No way leads to a chat of this computer.
    for msg in [
        Msg::New(Connection::Claude),
        Msg::Close(0),
        message(Ui::Local),
        Msg::Choose,
        Msg::Project(Some(std::env::temp_dir())),
    ] {
        let _ = a.update(msg);
        assert!(a.tabs.iter().all(|t| t.ssh.is_some()));
    }
    // Another computer gets its own window from here, too.
    let home = a.ssh.profiles[1].clone();
    send(&mut a, Ui::Test(Some(home)));
    assert!(!a.ssh.testing);
    // When that fails, this one stays the window of its own computer.
    let home = a.ssh.profiles[1].clone();
    send(&mut a, Ui::Opened(home, false, Err("Yok.".into())));
    assert!(!a.ssh.testing && a.toast.is_some());
    // Another window gives the computer another name. Connecting again keeps it.
    let mut list = a.ssh.profiles.clone();
    list[0].name = "Ofis Mac".into();
    let turn = a.ssh.turn();
    send(&mut a, Ui::Profiles(turn, list));
    assert_eq!(a.there().unwrap().name, "Ofis Mac");
    send(&mut a, Ui::Reconnect);
    assert_eq!(a.ssh.form.name, "Ofis Mac");
    a.ssh.abort();
    // The address was changed here: it is still the window of this computer.
    let mut moved = a.ssh.profiles[0].clone();
    send(&mut a, Ui::Edit(moved.clone()));
    moved.port = "2200".into();
    send(&mut a, Ui::Field(PORT, "2200".into()));
    send(&mut a, Ui::Save);
    assert!(a.ssh_stays(&moved.id()));
}
/// The steps opened by themselves, so nobody has typed the name that stands there.
#[test]
fn a_name_from_another_window_stands_in_the_form_as_well() {
    let mut a = window();
    a.ssh_failed(Trouble::Refused);
    assert!(a.ssh.guide && a.ssh.edit.is_some());
    let renamed = |a: &mut App, name: &str| {
        let mut list = a.ssh.profiles.clone();
        list[0].name = name.into();
        let turn = a.ssh.turn();
        send(a, Ui::Profiles(turn, list));
        a.ssh.form.name.clone()
    };
    assert_eq!(renamed(&mut a, "Ofis Mac"), "Ofis Mac");
    // Another address is being typed: the name is still the one of the list.
    send(&mut a, Ui::Field(HOST, "ofis.local".into()));
    assert_eq!(renamed(&mut a, "Ofis 2"), "Ofis 2");
    // What the user typed stays.
    send(&mut a, Ui::Field(NAME, "Büro".into()));
    assert_eq!(renamed(&mut a, "Ofis 3"), "Büro");
}
#[test]
fn the_next_message_waits_there_while_one_is_on_its_way() {
    use crate::follow::Action;
    let mut a = app();
    a.far("Ofis", "/srv/proje".into());
    let t = a.tab();
    t.chat.id = Some("uzak".into());
    t.ssh.as_mut().unwrap().key = 1;
    (t.turn, t.busy) = (1, true);
    t.begin_attempt("Testleri çalıştır".into(), None);
    t.on_way("Kısa tut".into(), None);
    t.draft = iced::widget::text_editor::Content::with_text("Sonra özetle");
    let _ = a.update(Msg::Queue(Action::Add));
    let t = a.current();
    assert!(t.error.is_empty(), "{}", t.error);
    assert!(matches!(t.followups.pending, Some(Action::Add)));
    // A second direction still has to wait for the first.
    a.tab().followups.pending = None;
    a.tab().followups.can_steer = true;
    let _ = a.update(Msg::Queue(Action::Steer));
    assert_eq!(a.current().followups.direction.as_deref(), Some("Kısa tut"));
}

#[test]
fn a_chat_is_taken_from_a_terminal_that_stays_open() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    let id = a.current().id;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.write = true;
    let rows = json!([{"key":7,"terminal":"tty1"}]);
    let g = link.generation;
    let s = a.tab().ssh.as_mut().unwrap();
    s.key = 7;
    s.terminal = "tty1".into();
    assert!(!a.ssh_writable() && a.takes_over());
    let _ = a.update(super::message(Ui::Handoff));
    assert!(a.ssh_writable() && !a.takes_over());
    // The terminal lets go only when a message comes, so it is still in the list.
    let turn = a.current().turn;
    let mut listed = |rows: &Value| {
        let told = json!({"sessions":rows});
        let ui = Ui::Result(g, space.clone(), id, turn, Op::List, Ok((9, told)));
        let _ = a.update(super::message(ui));
        let s = a.current().ssh.as_ref().unwrap();
        (s.terminal.clone(), s.taken.clone())
    };
    assert_eq!(listed(&rows), (String::new(), "tty1".into()));
    assert_eq!(
        listed(&json!([{"key":7,"terminal":""}])),
        Default::default()
    );
    // The terminal has taken it back.
    assert_eq!(listed(&rows).0, "tty1")
}
/// agy opens every session in its mode "default", also one that had another before.
#[test]
fn a_chat_of_an_agent_shows_only_its_own_mode_and_brings_it_into_a_new_connection() {
    for old in [false, true] {
        let (mut a, _) = App::new();
        a.ssh_saved();
        a.far_from("Ofis", "/srv/proje".into(), old);
        a.width = 1400.;
        let space = a.current().ssh.as_ref().unwrap().space.clone();
        let list = |now: &str| {
            json!({"id":"mode","current":now,"method":"session/set_config_option",
                "items":[["default","Default"],["accept-edits","Accept edits"],["plan","Plan"]]})
        };
        // Another chat was in the plan mode last.
        a.ssh.links.get_mut(&space).unwrap().providers = json!([{
            "bin":"agy","installed":true,"options":{"model":{},"effort":{},"mode":list("plan")}
        }]);
        let agy = Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity);
        a.ssh_tab(&space, agy, None);
        a.active = a.tabs.len() - 1;
        let asked = a.far_hears();
        assert_eq!(a.current().options.mode.current, "");
        assert_eq!(a.current().options.mode.items.len(), 3, "there to pick");
        let shown = crate::testing::Window::new().texts(&a);
        assert!(!shown.contains(&"Plan".into()), "{shown:?}");
        // An older host has no modes to pick, so there is no button for them.
        assert_eq!(shown.contains(&"Kendi ayarların".into()), !old, "{shown:?}");
        // The agent of this chat tells its mode, and then the connection is lost.
        a.tab().options.mode.current = "accept-edits".into();
        let i = a.active;
        a.offers_again(i, &space);
        let shown = crate::testing::Window::new().texts(&a);
        assert_eq!(shown.contains(&"Accept edits".into()), !old, "{shown:?}");
        a.tab().draft = iced::widget::text_editor::Content::with_text("Derle");
        let task = a.update(Msg::Send);
        let _ = crate::testing::answers(task);
        let sent = asked.lock().unwrap();
        let sent = sent.iter().find(|v| v["op"] == "send").expect("sent");
        let brought = sent[huddlemux_core::mode::OWN].as_str();
        assert_eq!(brought, (!old).then_some("accept-edits"));
    }
}
