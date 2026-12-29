use super::*;
use crate::{app::App, sidebar::act::Act, testing::Window};
use iced::Size;

/// Chats of three projects over there. What goes on in them comes with `more`.
fn app(rows: &[(&str, &str, Value)]) -> App {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    a.page = Page::Chat;
    tells(&mut a, rows);
    a
}
fn tells(a: &mut App, rows: &[(&str, &str, Value)]) {
    let now = time::now();
    let rows = rows.iter().enumerate().map(|(i, (project, id, more))| {
        let mut row = json!({"project":project,"session":id,"provider":"claude","title":id,
            "model":"","last":now - 60 * (i as i64 + 1),"terminal":false});
        for (name, value) in more.as_object().into_iter().flatten() {
            row[name] = value.clone()
        }
        row
    });
    let dir = |id: &str| json!({"id":id,"dir":format!("/home/deniz/{id}")});
    let told = json!({"projects":[dir("proje"), dir("not"), dir("kargo")],
        "rows":rows.collect::<Vec<_>>()});
    let host = json!({"version":"0.23.4","features":["chats"]});
    a.far_tells(host, Some(told))
}
fn seen(a: &App) -> Vec<String> {
    a.shelves().seen().map(|far| far.title.clone()).collect()
}
fn running(since: i64) -> Value {
    json!({"runs":true,"since":time::now() - since})
}
/// The session that a press leads to.
fn leads(msg: Msg) -> String {
    match msg {
        Msg::Ssh(ui) => match &*ui {
            Ui::Chats(chats::Event::Open(want)) => want.session.clone(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}
/// Every kind of chat, in the order in which the other computer names them.
fn busy() -> App {
    let rows = |failed: Value| {
        [
            ("kargo", "bos", json!({})),
            ("kargo", "kosan", running(180)),
            (
                "not",
                "ajanli",
                json!({"agents":10,"since":time::now() - 420}),
            ),
            ("not", "duran", failed),
            ("proje", "soran", json!({"waits":"question","runs":true})),
        ]
    };
    // What broke off before the first look is no news.
    let mut a = app(&rows(json!({})));
    tells(&mut a, &rows(json!({"failed":time::now() + 95})));
    a
}

#[test]
fn what_waits_stands_above_what_failed_and_what_runs() {
    let a = busy();
    let texts = Window::of(Size::new(1200., 900.)).texts(&a);
    let at = |words: &str| texts.iter().position(|t| t == words);
    assert!(at("Etkin").is_some(), "{texts:?}");
    assert_eq!(seen(&a), ["soran", "duran", "kosan", "ajanli", "bos"]);
    for words in [
        "Sana soruyor",
        "Hata",
        "Çalışıyor 3dk",
        "10 ajan çalışıyor · 7dk",
    ] {
        assert!(at(words).is_some(), "{words}: {texts:?}");
    }
    // The digits follow what is seen, not what the host has told.
    let nth = |n| a.far_nth(n).map(leads);
    assert_eq!(
        (nth(0), nth(2)),
        (Some("soran".into()), Some("kosan".into()))
    );
}
#[test]
fn a_press_on_a_failed_chat_moves_no_row() {
    let rows = |later: Value| {
        [
            ("kargo", "hazir", later.clone()),
            ("proje", "ilk", later.clone()),
            ("proje", "ikinci", later),
        ]
    };
    let mut a = app(&rows(json!({})));
    let at = time::now() + 95;
    let mut now = rows(json!({"failed":at}));
    now[0].2 = json!({"answered":at});
    tells(&mut a, &now);
    let before = seen(&a);
    assert_eq!(before[..3], ["ilk", "ikinci", "hazir"]);
    // Its tab takes the place of the row.
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.id = Some("ilk".into());
    t.title = "ilk".into();
    t.add_doc(crate::app::Doc::new(true, "Soru".into()));
    assert_eq!(seen(&a)[..3], before[..3]);
}
#[test]
fn what_a_computer_said_long_ago_of_its_running_chats_is_not_repeated() {
    let mut a = busy();
    assert_eq!(a.far_said().len(), 4);
    let id = a.ssh_link().unwrap().profile.id();
    a.ssh_link().unwrap().pipe.close();
    // A short break changes nothing in the list.
    a.ssh.auto_retries.insert(id.clone(), (1, Instant::now()));
    assert_eq!(a.far_said().len(), 4);
    a.ssh.auto_retries.insert(id, (BREAK + 1, Instant::now()));
    let left = a.far_said();
    assert!(left.len() == 1 && left[0].row.stand == Stand::Failed);
}
#[test]
fn a_folded_project_shows_its_name_and_what_is_active_stays_in_sight() {
    let mut a = busy();
    let own = a.current().ssh.as_ref().unwrap().space.clone();
    let _ = a.update(Act::Fold(fold_key(&own, "kargo")).into());
    assert!(!seen(&a).contains(&"bos".to_owned()));
    assert!(seen(&a).contains(&"kosan".to_owned()));
    // The digits lead only to what can be seen.
    assert!(a.far_nth(5).is_none());
    let kept = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert!(kept.folded.contains(&fold_key(&own, "kargo")));
    let _ = a.update(Act::Fold(fold_key(&own, "kargo")).into());
    assert!(seen(&a).contains(&"bos".to_owned()));
}
#[test]
fn a_long_project_is_shortened_until_the_user_asks_for_all() {
    let names: Vec<_> = (0..9).map(|i| format!("s{i}")).collect();
    let rows: Vec<_> = names
        .iter()
        .map(|n| ("kargo", n.as_str(), json!({})))
        .collect();
    let mut a = app(&rows);
    let count = |a: &App| seen(a).iter().filter(|t| t.starts_with('s')).count();
    assert_eq!(count(&a), FEW);
    let mut w = Window::of(Size::new(1200., 900.));
    for msg in w.clicked(&a, "4 sohbet daha") {
        let _ = a.update(msg);
    }
    assert_eq!(count(&a), 9);
}
#[test]
fn the_other_computer_tells_the_small_window_and_the_title() {
    let mut a = busy();
    let rows = a.in_window();
    let c = a.ink();
    let words: Vec<_> = rows
        .iter()
        .map(|s| (s.row.title.as_str(), s.row.standing(true, c).words))
        .collect();
    assert_eq!(words[0], ("soran", "Sana soruyor".to_owned()));
    assert_eq!(words[3], ("ajanli", "10 ajan çalışıyor · 7dk".to_owned()));
    assert_eq!(rows[0].row.home(), "magaza · Ofis");
    assert!(
        a.window_title().starts_with("(2) Ofis"),
        "{}",
        a.window_title()
    );
    // With the list hidden the bar says it.
    a.left = false;
    let mut w = Window::of(Size::new(1200., 900.));
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == "soran sana soruyor"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "1 hata"));
    // The way to the next one begins with who waits.
    assert!(!a.no_call());
    assert_eq!(a.next_far().map(leads), Some("soran".into()));
}
