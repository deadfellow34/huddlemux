use super::*;
use crate::{
    app::{App, Doc},
    testing::Window,
};

const NOW: i64 = 60;
fn app() -> App {
    let mut a = App::new().0;
    a.left = true;
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    a.page = Page::Chat;
    a
}
fn listed(key: u64, session: &str, title: &str) -> Value {
    json!({"key":key,"provider":"claude","session":session,"title":title,"model":"","terminal":""})
}
fn told(rows: &[(&str, &str, i64)]) -> Value {
    let now = time::now();
    let rows = rows.iter().map(|(project, id, age)| {
        json!({"project":project,"session":id,"provider":"claude","title":format!("Sohbet {id}"),
            "model":"","last":now - age,"terminal":false})
    });
    let dir = |id: &str| json!({"id":id,"dir":format!("/home/deniz/{id}")});
    json!({"projects":[dir("proje"), dir("not"), dir("kargo")],"rows":rows.collect::<Vec<_>>()})
}
/// The same rows as the project itself lists them.
fn lists(a: &mut App, rows: &[(u64, &str)]) {
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let rows = rows
        .iter()
        .map(|(key, id)| listed(*key, id, &format!("Sohbet {id}")));
    a.ssh.links.get_mut(&space).unwrap().rows = rows.collect();
}
fn host() -> Value {
    json!({"version":"0.13.0","features":["chats"]})
}
/// The host names a chat in which nothing was said, so that a tab that has it finds it again.
#[test]
fn a_chat_without_a_word_stands_only_where_it_is_open() {
    let mut a = app();
    lists(&mut a, &[(1, "p1"), (2, "p2")]);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let rows = &mut a.ssh.links.get_mut(&space).unwrap().rows;
    rows[1]["silent"] = json!(true);
    let titles = |a: &App| order(a).split_off(1);
    assert_eq!(titles(&a), ["Sohbet p1"]);
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.id = Some("p2".into());
    t.ssh.as_mut().unwrap().key = 2;
    assert_eq!(titles(&a).len(), 2);
}
/// The names of the folders and the chats from top to bottom.
fn order(a: &App) -> Vec<String> {
    a.shelves()
        .iter()
        .flat_map(|s| {
            std::iter::once(s.name.clone()).chain(s.chats.iter().map(|f| f.title.clone()))
        })
        .collect()
}
fn full() -> App {
    let mut a = app();
    lists(&mut a, &[(1, "p1"), (2, "p2"), (3, "p3")]);
    let rows = [
        ("kargo", "k1", NOW),
        ("proje", "p1", 2 * NOW),
        ("not", "n1", 3 * NOW),
        ("proje", "p2", 4 * NOW),
        ("kargo", "k2", 5 * NOW),
        ("proje", "p3", 6 * NOW),
    ];
    a.far_tells(host(), Some(told(&rows)));
    a
}
const FULL: [&str; 9] = [
    "kargo",
    "Sohbet k1",
    "Sohbet k2",
    "magaza",
    "Sohbet p1",
    "Sohbet p2",
    "Sohbet p3",
    "not",
    "Sohbet n1",
];

#[test]
fn a_press_on_a_chat_moves_no_row() {
    let mut a = full();
    assert_eq!(order(&a), FULL);
    // The oldest ones of the open project, one after the other.
    for key in [3, 2, 3] {
        let _ = a.ssh_event(Ui::Open(key));
        assert_eq!(order(&a), FULL, "{key}");
        let far = a.ssh_chats().into_iter().find(|far| far.current).unwrap();
        assert_eq!(far.title, format!("Sohbet p{key}"));
        // Its history has come, with the day of every message.
        let mut doc = Doc::new(true, "Eski soru".into());
        doc.at = Some(time::now() - 6 * NOW + 3);
        a.tab().add_doc(doc);
        assert_eq!(order(&a), FULL, "{key}");
    }
    // One of another folder brings its project along.
    let want = Want {
        project: "not".into(),
        conn: Connection::Claude,
        session: "n1".into(),
    };
    let _ = a.chats_event(Event::Open(want));
    let dir = "/home/deniz/not";
    let hello = json!({"projects":[{"id":"not","dir":dir}],"features":["chats"]});
    let data = json!({"dir":dir,"providers":[],"list":{"sessions":[listed(1, "n1", "Sohbet n1")]}});
    let pipe = Pipe::to(|_| Err("Yok.".into()));
    let _ = a.chats_event(Event::Arrived(a.ssh.generation, Ok((pipe, hello, data))));
    assert_eq!(a.ssh_link().unwrap().root, "not");
    let now = order(&a);
    let after: Vec<_> = now.iter().map(|w| w.replace("proje", "magaza")).collect();
    assert_eq!(after, FULL);
    assert!(a.ssh_chats()[0].current);
    // The list on the screen is this one, with its times.
    let texts = Window::of(iced::Size::new(1200., 900.)).texts(&a);
    let at = |words: &str| texts.iter().rposition(|t| t == words);
    assert!(at("Sohbet k2") < at("Sohbet p1") && at("Sohbet p3") < at("not"));
}
#[test]
fn a_message_brings_its_chat_and_its_folder_to_the_top() {
    let mut a = full();
    let _ = a.ssh_event(Ui::Open(2));
    a.tab().turn += 1;
    let mut doc = Doc::new(true, "Yeni soru".into());
    doc.at = Some(time::now() + 1);
    a.tab().add_doc(doc);
    let first = ["magaza", "Sohbet p2", "Sohbet p1", "Sohbet p3", "kargo"];
    assert_eq!(order(&a)[..5], first);
    // From then on the computer says when it was used.
    let rows = [
        ("kargo", "k1", 0),
        ("proje", "p2", 5),
        ("proje", "p1", 2 * NOW),
    ];
    a.ssh.chats.of.values_mut().for_each(|o| o.at = 0);
    a.far_tells(host(), Some(told(&rows)));
    a.ssh.chats.of.values_mut().for_each(|o| o.at += 9);
    let first = ["kargo", "Sohbet k1", "magaza", "Sohbet p2", "Sohbet p1"];
    assert_eq!(order(&a)[..5], first);
}
#[test]
fn what_an_agent_writes_over_there_moves_the_list_too() {
    let mut a = full();
    let mut rows = told(&[("not", "n1", 1), ("kargo", "k1", NOW), ("not", "n2", NOW)]);
    rows["rows"][0]["runs"] = true.into();
    a.far_tells(host(), Some(rows.clone()));
    assert_eq!(order(&a)[..2], ["not", "Sohbet n1"]);
    let mut w = Window::of(iced::Size::new(1200., 900.));
    let says = |w: &mut Window, a: &App, words: &str| w.texts(a).iter().any(|t| t == words);
    assert!(says(&mut w, &a, "Çalışıyor") && !says(&mut w, &a, "Yanıt hazır"));
    // The answer is there, and nobody has seen it. A chat that is new says so too.
    rows["rows"][0]["runs"] = false.into();
    rows["rows"][0]["answered"] = time::now().into();
    a.far_tells(host(), Some(rows));
    assert!(!says(&mut w, &a, "Çalışıyor") && says(&mut w, &a, "Yanıt hazır"));
}
#[test]
fn an_answer_from_before_the_first_look_is_no_news() {
    let mut a = app();
    let mut rows = told(&[("not", "n1", 1)]);
    rows["rows"][0]["answered"] = (time::now() - 1).into();
    a.far_tells(host(), Some(rows));
    assert!(a.ssh_others().iter().all(|(_, far)| !far.there.news));
}
#[test]
fn an_older_host_keeps_its_own_order() {
    let mut a = app();
    lists(&mut a, &[(1, "p1"), (2, "p2"), (3, "p3")]);
    a.far_tells(json!({"version":"0.9.2"}), None);
    let same = ["magaza", "Sohbet p1", "Sohbet p2", "Sohbet p3"];
    assert_eq!(order(&a), same);
    let _ = a.ssh_event(Ui::Open(3));
    assert_eq!(order(&a), same);
    a.tab().turn += 1;
    a.tab().add_doc(Doc::new(true, "Yeni soru".into()));
    assert_eq!(order(&a)[..2], ["magaza", "Sohbet p3"]);
}
#[test]
fn folders_of_the_same_name_are_told_apart() {
    let dirs = ["/ev/bir/web", r"C:\Isler\web", "/ev/notlar", "/web"];
    let mut projects = Projects::default();
    for dir in dirs {
        projects.shelf(dir, dir);
    }
    projects.shelf("/ev/notlar", "/elsewhere/notlar");
    let all = projects.sorted();
    let names: Vec<_> = all.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["web · bir", "web · Isler", "notlar", "web"]);
    assert_eq!(all[2].dir, "/ev/notlar");
}
#[test]
fn matching_session_ids_on_different_providers_keep_separate_rows_and_tabs() {
    let mut a = app();
    lists(&mut a, &[(1, "same")]);
    let _ = a.ssh_event(Ui::Open(1));
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let mut codex = listed(2, "same", "Codex");
    codex["provider"] = json!("codex");
    a.ssh.links.get_mut(&space).unwrap().rows.push(codex);
    let chats = a.ssh_chats();
    assert!(chats[0].current);
    assert_eq!(chats[1].conn, Connection::Codex);
    assert!(chats[1].tab.is_none());

    let mut rows = told(&[("proje", "same", NOW), ("proje", "same", 2 * NOW)]);
    rows["rows"][0]["runs"] = json!(true);
    rows["rows"][1]["provider"] = json!("codex");
    a.far_tells(host(), Some(rows));
    let check = |a: &App| {
        let chats = a.ssh_chats();
        assert_eq!(chats.len(), 2);
        assert_eq!(chats[0].conn, Connection::Claude);
        assert!(chats[0].current && chats[0].there.runs);
        assert_eq!(chats[1].conn, Connection::Codex);
        assert!(!chats[1].there.runs && chats[1].tab.is_none());
    };
    check(&a);
    // Codex is still in the host's history when only Claude is listed locally.
    a.ssh.links.get_mut(&space).unwrap().rows.truncate(1);
    check(&a);
}
#[test]
fn the_list_is_asked_for_again_while_nothing_else_is() {
    let mut a = full();
    let asked = |a: &App| a.ssh.chats.of.values().next().unwrap().asked;
    let before = asked(&a);
    let _ = a.ssh_look_again();
    assert_eq!(asked(&a), before, "it has just answered");
    let long = Instant::now()
        .checked_sub(std::time::Duration::from_secs(60))
        .unwrap();
    let old = |a: &mut App| {
        let all = a.ssh.chats.of.values_mut();
        all.for_each(|o| o.since = Some(long))
    };
    old(&mut a);
    let busy = a.ssh_link().unwrap().pipe.clone();
    let _ = a.ssh_look_again();
    assert_eq!(asked(&a), before, "somebody waits for an answer");
    drop(busy);
    // With each pulse, and before a chat that is followed takes the line.
    let _ = a.ssh_pulse();
    assert_eq!(asked(&a), before + 1);
    old(&mut a);
    let _ = a.ssh_look_again();
    assert_eq!(asked(&a), before + 1, "this one is not answered yet");
    // Preloaded cache (`since: None`) triggers live refresh immediately.
    let id = a.ssh_link().unwrap().profile.id();
    {
        let o = a.ssh.chats.of.get_mut(&id).unwrap();
        o.heard = o.asked;
        o.since = None;
    }
    let _ = a.ssh_look_again();
    assert_eq!(
        asked(&a),
        before + 2,
        "preloaded cache must fetch live list"
    );
    // A stuck request older than STALE_ASK recovers instead of deadlocking forever.
    {
        let o = a.ssh.chats.of.get_mut(&id).unwrap();
        o.since = Instant::now().checked_sub(std::time::Duration::from_secs(180));
    }
    let _ = a.ssh_look_again();
    assert_eq!(
        asked(&a),
        before + 3,
        "stale unanswered request must recover"
    );
}

#[test]
fn window_focus_syncs_ssh_and_resets_sleep_exhausted_reconnect() {
    let mut a = full();
    let id = a.ssh_link().unwrap().profile.id();
    a.tab().ssh.as_mut().unwrap().lost = true;
    a.ssh.error = "Bağlantı zaman aşımına uğradı.".into();
    a.ssh.form = a.ssh_link().unwrap().profile.clone();
    a.ssh
        .auto_retries
        .insert(id.clone(), (TRIES, Instant::now()));
    a.ssh.failed_reconnect("Zaman aşımı".into(), false);
    assert!(a.ssh.retry_errors.contains_key(&id));
    // Exhausted retries keep subscription off until user returns to the window.
    assert!(a.ssh_subscription().is_none());
    let _ = a.update(Msg::Window(true));
    assert!(a.ssh.auto_retries.is_empty());
    assert!(a.ssh.error.is_empty() && a.ssh.retry_errors.is_empty());
    assert!(a.ssh_subscription().is_some());
    // A changed key stays a thing for the user, however often the window is looked at.
    a.ssh.auto_retries.insert(id.clone(), (1, Instant::now()));
    a.ssh.failed_reconnect("Anahtar değişti".into(), true);
    let _ = a.update(Msg::Window(true));
    assert!(a.ssh.retry_errors.contains_key(&id));
    assert!(a.ssh_subscription().is_none());
}
#[test]
fn a_chat_there_gets_a_folder_and_a_label_and_stands_beside_another() {
    use crate::{labels, pair};
    let mut a = full();
    let far = a.ssh_chats().into_iter().find(|far| far.session == "p2");
    let far = far.unwrap();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let key = note_key(&space, far.conn, &far.session);
    assert!(key.as_ref().unwrap().starts_with("deniz@ofis"));
    let chosen = Chosen {
        open: far.msg,
        title: "Eski".into(),
        last: 0,
        session: far.session,
        key: key.clone(),
    };
    let _ = a.update(message(Ui::Menu(Arc::new(chosen), 200)));
    let seen = Window::new().texts(&a);
    for words in ["Yanda aç", "Klasör ve etiket…"] {
        assert!(seen.iter().any(|t| t == words), "{words}: {seen:?}")
    }
    let _ = a.update(labels::Act::Key(key.clone().unwrap()).into());
    let _ = a.update(labels::Act::Folder("Acil".into()).into());
    let _ = a.update(labels::Act::Tint(1).into());
    let _ = a.update(labels::Act::Keep.into());
    assert_eq!(a.notes.tint(&key.unwrap()), 1);
    let seen = Window::new().texts(&a);
    let at = |words: &str| seen.iter().position(|t| t == words).expect(words);
    // Between them stands how many chats the folder has.
    assert_eq!(at("Sohbet p2"), at("Acil") + 2);

    a.tab().add_doc(Doc::new(true, "İlk sohbet".into()));
    let first = a.current().id;
    let _ = a.update(pair::Act::Far(message(Ui::Open(2)).into(), "p2".into()).into());
    assert_eq!(a.current().id, first);
    let other = a
        .tabs
        .iter()
        .find(|t| t.id != first && t.chat.id.as_deref() == Some("p2"));
    assert!(other.is_some() && a.panel_shows(crate::panel::Tab::Pair));
}

#[test]
fn a_chat_over_there_gets_a_name_and_is_put_away() {
    use crate::sidebar::act::Act;
    let mut a = full();
    a.left = true;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let key = note_key(&space, Connection::Claude, "k2").unwrap();
    let _ = a.update(Act::NameFar(key.clone(), "Sohbet k2".into()).into());
    let _ = a.update(Act::Typed("Kargo planı".into()).into());
    let _ = a.update(Act::Named.into());
    assert!(order(&a).contains(&"Kargo planı".into()));
    let sees = |a: &App, what: &str| Window::new().texts(a).iter().any(|t| t == what);
    assert!(sees(&a, "Kargo planı"));
    let _ = a.update(Act::AwayFar(key.clone()).into());
    assert!(!sees(&a, "Kargo planı") && sees(&a, "Arşiv"));
    let _ = a.update(Act::Shelf.into());
    assert!(sees(&a, "Kargo planı"));
    let _ = a.update(Act::BringBack(key).into());
    assert!(!sees(&a, "Arşiv"));
    // The open one gets its name from the header, and keeps it when the host tells its own.
    let _ = a.ssh_event(Ui::Open(1));
    a.tab().chat.id = Some("p1".into());
    let _ = a.update(Act::NameThis.into());
    let _ = a.update(Act::Typed("Mağaza".into()).into());
    let _ = a.update(Act::Named.into());
    a.tab().title = "Sohbet p1".into();
    let _ = a.update(Msg::Ssh(Arc::new(Ui::Moved)));
    assert_eq!(a.current().title, "Mağaza");
}

fn marks_at(a: &mut App) -> Arc<std::sync::Mutex<Vec<Value>>> {
    let heard = a.far_hears();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.features.push(huddlemux_core::marks::FEATURE.into());
    heard
}
fn lines(a: &App) -> Vec<String> {
    Window::of(iced::Size::new(1200., 900.)).texts(a)
}

#[test]
fn a_pin_and_the_archive_are_kept_by_the_other_computer() {
    use crate::{sidebar::act::Act, testing::answers};
    let mut a = full();
    let heard = marks_at(&mut a);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let key = |id: &str| note_key(&space, Connection::Claude, id).unwrap();
    let run = |a: &mut App, act: Act| {
        let task = a.update(act.into());
        drop(answers(task));
        std::mem::take(&mut *heard.lock().unwrap())
    };
    let asks = |heard: Vec<Value>| -> Vec<Value> {
        heard.into_iter().filter(|v| v["op"] == "mark").collect()
    };
    let told = asks(run(&mut a, Act::Pin(key("n1"))));
    assert_eq!(
        told,
        [json!({"op":"mark","provider":"claude","session":"n1","pin":true})]
    );
    // It stands on top at once, and nothing of it stays with this window.
    let seen = lines(&a);
    let at = |words: &str| seen.iter().position(|t| t == words);
    assert_eq!(at("Sohbet n1"), at("Sabitlenenler").map(|i| i + 1));
    assert!(a.prefs.pinned.is_empty() && at("Sohbet n1") < at("kargo"));
    let told = asks(run(&mut a, Act::AwayFar(key("k2"))));
    assert_eq!(told[0]["away"], true);
    assert!(!a.notes.away(&key("k2"), 0) && !lines(&a).iter().any(|t| t == "Sohbet k2"));
    assert!(lines(&a).iter().any(|t| t == "Arşiv"));
    let told = asks(run(&mut a, Act::BringBack(key("k2"))));
    assert_eq!(told[0]["away"], false);
    let told = asks(run(&mut a, Act::Pin(key("n1"))));
    assert_eq!(told[0]["pin"], false);
    assert_eq!(order(&a), FULL);
    assert!(!lines(&a).iter().any(|t| t == "Sabitlenenler"));

    // What the phone pinned and put away there is seen here with the next list.
    let mut rows = told_marks();
    rows["rows"][4]["pin"] = json!(true);
    rows["rows"][0]["away"] = json!(true);
    a.far_tells(host(), Some(rows));
    let seen = lines(&a);
    let at = |words: &str| seen.iter().position(|t| t == words);
    assert_eq!(at("Sohbet k2"), at("Sabitlenenler").map(|i| i + 1));
    assert!(at("Sohbet k1").is_none());
}
fn told_marks() -> Value {
    told(&[
        ("kargo", "k1", NOW),
        ("proje", "p1", 2 * NOW),
        ("not", "n1", 3 * NOW),
        ("proje", "p2", 4 * NOW),
        ("kargo", "k2", 5 * NOW),
    ])
}

#[test]
fn an_older_computer_leaves_pins_and_archive_to_this_window() {
    use crate::{sidebar::act::Act, testing::answers};
    let mut a = full();
    let heard = a.far_hears();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let key = note_key(&space, Connection::Claude, "n1").unwrap();
    let task = a.update(Act::Pin(key.clone()).into());
    drop(answers(task));
    assert!(heard.lock().unwrap().iter().all(|v| v["op"] != "mark"));
    assert_eq!(a.prefs.pinned, std::slice::from_ref(&key));
    assert!(lines(&a).iter().any(|t| t == "Sabitlenenler"));
    let _ = a.update(Act::Pin(key).into());
    assert!(a.prefs.pinned.is_empty() && order(&a) == FULL);
}

#[test]
fn remote_label_and_folder_show_up_without_a_local_edit() {
    let mut a = app();
    lists(&mut a, &[(1, "p1")]);
    let mut rows = told(&[("proje", "p1", NOW)]);
    rows["rows"][0]["folder"] = json!("Uzaktaki klasör");
    rows["rows"][0]["tint"] = json!(3);
    a.far_tells(host(), Some(rows));
    let space = &a.current().ssh.as_ref().unwrap().space;
    let key = note_key(space, Connection::Claude, "p1").unwrap();
    assert_eq!(a.chat_tint(&key), 3);
    assert!(lines(&a).iter().any(|l| l == "Uzaktaki klasör"));
    assert!(
        !lines(&a)
            .iter()
            .any(|l| l.contains("Bu projede henüz sohbet yok"))
    );
}

#[test]
fn cached_shelves_follow_first_and_last_draft_character() {
    use iced::widget::text_editor::Content;
    let mut a = app();
    let empty = order(&a);
    a.tab().draft = Content::with_text("a");
    assert_eq!(order(&a).len(), empty.len() + 1);
    a.tab().draft = Content::new();
    assert_eq!(order(&a), empty);
}

#[test]
fn cached_shelves_are_shared_until_a_row_changes() {
    let mut a = app();
    lists(&mut a, &[(1, "p1"), (2, "p2")]);
    let first = a.shelves();
    assert!(Arc::ptr_eq(&first, &a.shelves()));
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().rows[1]["title"] = json!("Sohbet ZZ");
    let changed = a.shelves();
    assert!(!Arc::ptr_eq(&first, &changed));
    assert_eq!(changed[0].chats[1].title, "Sohbet ZZ");
}

#[test]
fn cached_order_follows_changed_pins_notes_and_folded_archive() {
    let mut a = full();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let key = |id: &str| note_key(&space, Connection::Claude, id).unwrap();
    let first = |a: &App| {
        let seen = lines(a);
        let i = seen.iter().position(|s| s == "Sabitlenenler").unwrap();
        seen[i + 1].clone()
    };
    a.prefs.pinned = vec![key("p2")];
    assert_eq!(first(&a), "Sohbet p2");
    a.ready = false;
    let initial = a.shelves();
    a.ready = true;
    let snapshot = a.shelves();
    assert!(!Arc::ptr_eq(&initial, &snapshot));
    a.archive_offset = 5.;
    let _ = lines(&a);
    assert!(Arc::ptr_eq(&snapshot, &a.shelves()));
    a.prefs.pinned[0] = key("p1");
    assert_eq!(first(&a), "Sohbet p1");
    let mut file = a.notes.clone();
    file.file(&key("k1"), "İncele", 3);
    file.rename(&key("k1"), "Bugünkü görev");
    let turn = a.notes.turn();
    assert!(a.notes.follow(file, turn));
    let seen = lines(&a);
    let at = seen.iter().position(|s| s == "İncele").unwrap();
    assert_eq!(seen[at + 2], "Bugünkü görev");
    a.notes.put_away(&key("k1"), Some(time::now()));
    assert!(!lines(&a).iter().any(|s| s == "Bugünkü görev"));
    a.shelf = true;
    assert!(lines(&a).iter().any(|s| s == "Bugünkü görev"));
}

#[test]
fn the_cached_folder_changes_with_the_remote_label_before_a_refresh() {
    let mut a = full();
    let _heard = marks_at(&mut a);
    let space = &a.current().ssh.as_ref().unwrap().space;
    let key = note_key(space, Connection::Claude, "p1").unwrap();
    let before = a.shelves();
    let _ = a.label_there(&key, 1, "Sonra");
    assert!(!Arc::ptr_eq(&before, &a.shelves()));
    assert!(lines(&a).iter().any(|s| s == "Sonra"));
    let _ = a.label_there(&key, 0, "");
    assert!(!lines(&a).iter().any(|s| s == "Sonra"));
}

#[test]
fn remote_marks_follow_the_first_matching_session_after_a_refresh() {
    let mut a = app();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let key = note_key(&space, Connection::Claude, "p1").unwrap();
    let mut rows = told(&[("proje", "p1", NOW), ("not", "p1", NOW)]);
    rows["rows"][0]["pin"] = json!(true);
    a.far_tells(host(), Some(rows));
    assert!(a.pinned(&key));
    let mut next = told(&[("not", "p2", NOW), ("proje", "p1", NOW)]);
    next["rows"][1]["folder"] = json!("New folder");
    a.far_tells(host(), Some(next));
    assert!(!a.pinned(&key));
    assert_eq!(a.chat_folder(&key), Some("New folder"));
    a.far_tells(host(), Some(told(&[("not", "p2", NOW)])));
    assert_eq!(a.chat_folder(&key), None);
}

#[test]
#[ignore = "offline SSH sidebar cold rebuild benchmark"]
fn rebuilding_a_thousand_remote_chats() {
    let mut a = app();
    let project = |i| {
        if i == 0 {
            "proje".into()
        } else {
            format!("project-{i}")
        }
    };
    let projects = (0..250)
        .map(|i| json!({"id":project(i), "dir":format!("/srv/{i}/repo-{}",i % 50)}))
        .collect::<Vec<_>>();
    let rows = (0..1000)
        .map(|i| {
            json!({"project":project(i % 250),"provider":"claude","session":format!("session-{i}"),
                "title":format!("Chat {i}"),"last":1_700_000_000 - i})
        })
        .collect::<Vec<_>>();
    a.far_tells(host(), Some(json!({"projects":projects,"rows":rows})));
    let mut times = Vec::new();
    for _ in 0..15 {
        a.ssh.shelf_cache.borrow_mut().take();
        let start = Instant::now();
        let shelves = a.shelves();
        times.push(start.elapsed().as_micros());
        assert_eq!(shelves.len(), 250);
        assert!(shelves.iter().all(|s| s.chats.len() == 4));
        assert_eq!(shelves[1].name, "repo-1 · 1");
    }
    times.sort_unstable();
    println!(
        "SSH 1000 chats, 250 projects, 15 cold rebuilds: median={}us max={}us",
        times[7], times[14]
    );
}

#[test]
#[ignore = "offline SSH sidebar viewport benchmark"]
fn scrolling_a_thousand_remote_chats() {
    let mut a = app();
    let project = |i| {
        if i == 0 {
            "proje".into()
        } else {
            format!("project-{i}")
        }
    };
    let projects = (0..20)
        .map(|i| json!({"id":project(i), "dir":format!("/srv/{}",project(i))}))
        .collect::<Vec<_>>();
    let rows = (0..1000)
        .map(|i| {
            json!({"project":project(i % 20),"provider":"claude","session":format!("session-{i}"),
            "title":format!("Chat {i}"),"last":1_700_000_000 - i,
            "pin":i % 61 == 0, "away":i % 73 == 0, "folder": if i % 11 == 0 {"Work"} else {""}})
        })
        .collect::<Vec<_>>();
    a.far_tells(host(), Some(json!({"projects":projects,"rows":rows})));
    assert_eq!(order(&a).len(), 1020);
    a.height = 900.;
    let viewport = |a: &App| {
        let column = a.shelf_rows(Column::new(), a.ssh_link().unwrap(), 0., a.ink());
        let element: El<'_> = column.into();
        element.as_widget().children().len() - 2
    };
    assert!(viewport(&a) > 10);
    let mut times = Vec::new();
    let mut shown = 0;
    for i in 0..16 {
        a.archive_offset = (i * 3000) as f32;
        let start = Instant::now();
        let count = viewport(&a);
        times.push(start.elapsed().as_micros());
        assert!((10..100).contains(&count));
        shown += count;
    }
    times.sort_unstable();
    println!(
        "SSH 1000 chats, 20 projects, 16 viewports: median={}us max={}us rows={shown}",
        times[8], times[15]
    );
}

#[test]
fn reopening_a_used_ssh_session_keeps_the_host_revision() {
    let mut a = app();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let mut row = listed(7, "original", "Existing");
    row["revision"] = json!(11);
    a.ssh.links.get_mut(&space).unwrap().rows = vec![row];
    let _ = a.ssh_event(Ui::Open(7));
    assert_eq!(a.current().ssh.as_ref().unwrap().revision, 11);
}

#[test]
fn a_remote_chat_goes_on_with_its_last_effort_unless_another_one_was_picked_here() {
    let mut a = app();
    lists(&mut a, &[(7, "source"), (8, "other")]);
    let reads = |a: &mut App, effort: Value| {
        let t = a.current();
        let (id, turn) = (t.id, t.turn);
        let space = t.ssh.as_ref().unwrap().space.clone();
        let read = json!({"unchanged":true,"stamp":"c3:1","revision":0,"effort":effort});
        let _ = a.ssh_reply(
            0,
            &space,
            id,
            turn,
            crate::ssh::Op::Read(false),
            Ok((1, read)),
        );
        a.current().chat.effort.clone()
    };
    let _ = a.ssh_event(Ui::Open(7));
    assert_eq!(reads(&mut a, json!("max")).as_deref(), Some("max"));
    // The log may be read again before anything was sent.
    let _ = a.update(Msg::Pick("effort".into(), "auto".into()));
    assert_eq!(reads(&mut a, json!("max")), None);
    // One picked before the log has come.
    let _ = a.ssh_event(Ui::Open(8));
    let _ = a.ssh_pick("effort".into(), "low".into());
    assert_eq!(reads(&mut a, json!("max")).as_deref(), Some("low"));
    // An older host names none, and nothing odd gets into the box.
    for odd in [Value::Null, json!("--yolo"), json!("")] {
        lists(&mut a, &[(9, "third")]);
        let _ = a.ssh_event(Ui::Open(9));
        a.tab().ssh.as_mut().unwrap().effort_known = false;
        assert_eq!(reads(&mut a, odd), None);
    }
}

#[test]
fn ssh_picker_keeps_one_row_and_returns_to_the_original_session() {
    let mut a = app();
    a.ssh_offers(&["claude", "codex", "agy"]);
    lists(&mut a, &[(7, "source"), (8, "other")]);
    let _ = a.ssh_event(Ui::Open(7));
    let t = a.tab();
    t.loading = false;
    t.ssh.as_mut().unwrap().revision = 3;
    t.add_doc(Doc::new(true, "Question".into()));
    let _ = a.continue_with(Connection::Codex);
    assert_eq!(a.current().chat.connection, Connection::Codex);
    assert_eq!(a.ssh_chats().len(), 2);
    let _ = a.continue_with(Connection::Claude);
    let t = a.current();
    assert_eq!(t.chat.id.as_deref(), Some("source"));
    let s = t.ssh.as_ref().unwrap();
    assert_eq!((s.key, s.revision), (7, 3));
    assert_eq!(t.docs[0].raw, "Question");
    assert!(t.carry.is_none());
    assert_eq!(a.ssh_chats().len(), 2);
}

#[test]
fn ssh_round_trip_reuses_both_providers_and_only_quotes_new_turns() {
    let mut a = app();
    a.ssh_offers(&["claude", "codex"]);
    lists(&mut a, &[(7, "first")]);
    let _ = a.ssh_event(Ui::Open(7));
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let first = a.chat_key(a.current()).unwrap();
    let t = a.tab();
    t.loading = false;
    t.add_doc(Doc::new(true, "Start here".into()));
    let _ = a.continue_with(Connection::Codex);
    let t = a.tab();
    t.chat.id = Some("second".into());
    let s = t.ssh.as_mut().unwrap();
    s.key = 9;
    s.revision = 2;
    // The quotes went along with the message that this answers.
    let sent = t.carry.take().unwrap();
    t.quotes_told(sent);
    t.add_doc(Doc::new(false, "New result".into()));
    let second = a.chat_key(a.current()).unwrap();
    let _ = a.settle_names();
    a.ssh
        .links
        .get_mut(&space)
        .unwrap()
        .rows
        .push(json!({"key":9,"revision":2,"session":"second","provider":"codex","title":"Result"}));
    assert_eq!(a.ssh_chats().len(), 1);
    assert!(a.far_opens(&first).is_some());
    let _ = a.continue_with(Connection::Claude);
    assert_eq!(a.chat_key(a.current()), Some(first.clone()));
    let carry = a.current().carry.as_ref().unwrap();
    assert!(carry.prefix.contains("New result"));
    assert!(!carry.prefix.contains("Start here"));
    let _ = a.settle_names();
    assert_eq!(a.notes.previous(&first), Some(second.as_str()));
    assert_eq!(a.notes.previous(&second), None);
    assert_eq!(a.ssh_chats().len(), 1);
    a.tab().add_doc(Doc::new(true, "Next step".into()));
    let _ = a.continue_with(Connection::Codex);
    assert_eq!(a.chat_key(a.current()), Some(second));
    let target = a.current().ssh.as_ref().unwrap();
    assert_eq!((target.key, target.revision), (9, 2));
    let plan = a.current().carry.as_ref().unwrap();
    assert_eq!(plan.count, 1);
    assert!(plan.prefix.contains("Next step"));
}

#[test]
fn switching_back_after_reconnect_never_uses_a_reassigned_handle() {
    let mut a = app();
    a.ssh_offers(&["claude", "codex"]);
    lists(&mut a, &[(7, "source")]);
    let _ = a.ssh_event(Ui::Open(7));
    a.tab().loading = false;
    a.tab().add_doc(Doc::new(true, "Start".into()));
    let _ = a.continue_with(Connection::Codex);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().generation += 1;
    lists(&mut a, &[(7, "unrelated"), (12, "source")]);
    let _ = a.continue_with(Connection::Claude);
    let t = a.current();
    assert_eq!(t.chat.id.as_deref(), Some("source"));
    let target = t.ssh.as_ref().unwrap();
    assert_eq!((target.key, target.revision), (12, 0));
}

/// A pinned chat that went on with Codex, whose first answer still runs.
fn handed_off_and_running() -> (App, String) {
    let mut a = app();
    a.ssh_offers(&["claude", "codex"]);
    lists(&mut a, &[(7, "source")]);
    let _ = a.ssh_event(Ui::Open(7));
    let source = a.chat_key(a.current()).unwrap();
    a.prefs.pinned = vec![source.clone()];
    a.tab().loading = false;
    a.tab().add_doc(Doc::new(true, "Start".into()));
    let _ = a.continue_with(Connection::Codex);
    let t = a.tab();
    t.title = "Continued".into();
    t.busy = true;
    t.turn += 1;
    let s = t.ssh.as_mut().unwrap();
    s.key = 9;
    s.live_session = Some((t.turn, "fresh".into()));
    let mut rows = told(&[("proje", "fresh", 0), ("proje", "source", NOW)]);
    rows["rows"][0]["provider"] = json!("codex");
    rows["rows"][0]["runs"] = json!(true);
    a.far_tells(host(), Some(rows));
    (a, source)
}

#[test]
fn a_first_answer_after_a_handoff_is_one_row() {
    let (mut a, _) = handed_off_and_running();
    let rows = a.ssh_chats();
    assert_eq!(rows.len(), 1, "{:?}", order(&a));
    assert_eq!(
        (rows[0].tab, &*rows[0].title),
        (Some(a.current().id), "Continued")
    );
    assert!(a.current().chat.id.is_none());
    // An answer that ended without a name leaves the real session within reach.
    a.tab().busy = false;
    assert!(
        a.ssh_chats()
            .iter()
            .any(|far| far.tab.is_none() && far.session == "fresh")
    );
}

#[test]
fn a_pin_follows_the_chat_to_the_next_assistant() {
    let (mut a, source) = handed_off_and_running();
    let below = |a: &App, name: &str| {
        let seen = lines(a);
        let at = seen.iter().position(|s| s == name)?;
        Some(seen[at + 1].clone())
    };
    // While it runs it stands above the pins, like in the list of this computer.
    assert_eq!(below(&a, "Etkin").as_deref(), Some("Continued"));
    assert_eq!(below(&a, "Sabitlenenler"), None);
    // The same once the new session has its name and the link is in the notes.
    let t = a.tab();
    t.busy = false;
    t.chat.id = Some("fresh".into());
    let _ = a.settle_names();
    let key = a.chat_key(a.current()).unwrap();
    a.tab().continuation = None;
    let mut rows = told(&[("proje", "fresh", NOW), ("proje", "source", 2 * NOW)]);
    rows["rows"][0]["provider"] = json!("codex");
    a.far_tells(host(), Some(rows));
    // The open chat keeps its place. It goes back to the pins once another one is opened.
    assert_eq!(below(&a, "Etkin").as_deref(), Some("Continued"));
    let _ = a.ssh_new(Connection::Claude);
    assert_eq!(below(&a, "Sabitlenenler").as_deref(), Some("Continued"));
    assert_eq!(a.pinned_as(None, Some(&key)), Some(source.clone()));
    let _ = a.update(crate::sidebar::act::Act::Pin(source).into());
    assert_eq!(below(&a, "Sabitlenenler"), None);
}

/// A chat with Claude goes on with Codex, whose command goes out first. The request of that.
fn commands_first(a: &mut App) -> Value {
    a.ssh_offers(&["claude", "codex"]);
    lists(a, &[(7, "source")]);
    let _ = a.ssh_event(Ui::Open(7));
    a.tab().loading = false;
    a.tab().add_doc(Doc::new(true, "Question".into()));
    let _ = a.continue_with(Connection::Codex);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    a.ssh.links.get_mut(&space).unwrap().pipe = Pipe::to(move |req| {
        tx.send(req.clone()).unwrap();
        Ok(json!({}))
    });
    let task = a.dispatch(crate::worker::Command::Send("/review".into()), None);
    crate::testing::run(a, task, |_| false);
    let sent = rx.try_iter().find(|req| req["op"] == "send");
    sent.expect("it goes out")
}
#[test]
fn a_command_right_after_a_change_goes_to_the_host_without_the_quotes() {
    let mut a = app();
    let sent = commands_first(&mut a);
    assert_eq!(sent["text"], "/review");
    let t = a.current();
    assert!(t.busy && t.spent.is_none());
    assert!(t.carry.as_ref().unwrap().prefix.contains("Question"));
    // The host sends what waits there as it is, so a message would go without them.
    a.tab().draft = iced::widget::text_editor::Content::with_text("Devam et");
    let _ = a.update(Msg::Send);
    let t = a.current();
    assert_eq!(t.draft.text().trim(), "Devam et");
    assert!(t.followups.queue.rows().is_empty() && t.followups.pending.is_none());
    assert!(t.error.contains("Komut bitince"), "{}", t.error);
}
#[test]
fn the_commands_of_an_assistant_are_known_in_every_chat_of_that_computer() {
    let mut a = app();
    let _ = commands_first(&mut a);
    a.tab().commands = vec![huddlemux_core::stream::CommandInfo {
        name: "review".into(),
        description: String::new(),
        hint: String::new(),
    }];
    let chat = a.current().chat.clone();
    let target = |space: &str| crate::ssh::Target {
        space: space.into(),
        ..Default::default()
    };
    let here = a.current().ssh.as_ref().unwrap().space.clone();
    for (space, known) in [(here.as_str(), 1), ("other#proje", 0)] {
        let mut t = crate::app::Tab::new(900, chat.clone(), String::new());
        t.ssh = Some(target(space));
        a.tabs.push(t);
        a.active = a.tabs.len() - 1;
        assert_eq!(a.their_commands().len(), known, "{space}");
    }
}
