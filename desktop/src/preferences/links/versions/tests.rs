use super::*;
use crate::{app::Page, testing::Window};
use huddlemux_core::connection::Profile;

const AGY: Connection = Connection::LocalAcp(Profile::Antigravity);

fn standing(conn: Connection, version: &str, newer: &str) -> Standing {
    Standing {
        bin: conn.provider().bin().into(),
        installed: !version.is_empty(),
        version: version.into(),
        newer: newer.into(),
    }
}
fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    a.page = Page::Connections;
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = crate::probes::Probes::sample(&dir, huddlemux_core::time::now());
    let all = vec![
        standing(Connection::Claude, "2.1.358", ""),
        standing(Connection::Codex, "0.180.0", "0.181.0"),
        standing(AGY, "", ""),
    ];
    let _ = a.update(Act::Told(HERE.into(), Ok(all)).into());
    a
}
fn has(a: &App, words: &str) -> bool {
    let texts = Window::new().texts(a);
    texts.iter().any(|t| t.contains(words))
}
fn renew(a: &mut App, id: &str, conn: Connection) {
    let _ = a.update(Act::Renew(id.into(), conn).into());
}
fn runs(a: &App, id: &str) -> Option<Connection> {
    a.versions.0.get(id)?.runs
}

#[test]
fn a_press_renews_one_program_and_says_what_came_of_it() {
    let mut a = app();
    assert!(has(&a, "2.1.358 sürümü") && has(&a, "0.180.0 sürümü, 0.181.0 hazır"));
    renew(&mut a, HERE, Connection::Codex);
    assert!(has(&a, "Güncelleme sürüyor…"));
    assert_eq!(a.versions.runs_here(), Some("Codex"));
    // Two of them could share an installer.
    renew(&mut a, HERE, Connection::Claude);
    assert_eq!(runs(&a, HERE), Some(Connection::Codex));
    let done = Done {
        well: true,
        before: "0.180.0".into(),
        after: "0.181.0".into(),
        said: "Updated".into(),
    };
    let _ = a.update(Act::Ended(HERE.into(), Connection::Codex, Ok(done)).into());
    let all = vec![standing(Connection::Codex, "0.181.0", "")];
    let _ = a.update(Act::Told(HERE.into(), Ok(all)).into());
    assert_eq!(runs(&a, HERE), None);
    assert!(has(&a, "0.180.0 sürümünden 0.181.0 sürümüne güncellendi"));
    assert!(!has(&a, "Updated"), "it went well, nobody has to read that");
}
#[test]
fn a_failure_shows_what_the_program_wrote() {
    let mut a = app();
    renew(&mut a, HERE, Connection::Claude);
    let done = Done {
        said: "no network".into(),
        ..Default::default()
    };
    let end = |done| Act::Ended(HERE.into(), Connection::Claude, done);
    let _ = a.update(end(Ok(done)).into());
    assert!(has(&a, "Güncelleme tamamlanamadı. Program şunu yazdı:"));
    let mut w = Window::new();
    let copies = |m: &Msg| matches!(m, Msg::CopyText(t) if t == "no network");
    assert!(w.stops(&a).iter().any(copies));
    let _ = a.update(end(Ok(Done::default())).into());
    assert!(has(&a, "program neden söylemedi"));
    let _ = a.update(end(Err(renewal::USED.into())).into());
    assert!(has(&a, "şu anda bir sohbette çalışıyor"));
    // Nothing new is no failure, but the program may say why.
    let done = Done {
        well: true,
        before: "2.1.358".into(),
        after: "2.1.358".into(),
        said: "managed by a package manager".into(),
    };
    let _ = a.update(Act::Ended(HERE.into(), Connection::Claude, Ok(done)).into());
    assert!(has(&a, "2.1.358 sürümü, değişmedi"));
}
#[test]
fn a_program_that_works_is_left_alone() {
    let mut a = app();
    a.tab().chat.connection = Connection::Claude;
    a.tab().busy = true;
    renew(&mut a, HERE, Connection::Claude);
    assert_eq!(runs(&a, HERE), None);
    assert!(has(&a, "şu anda bir sohbette çalışıyor"));
    a.tab().busy = false;
    // A task in the background uses it as well.
    let task =
        huddlemux_core::jobs::Brief::read(1, "#1  Çalışıyor  ·  4 sn  ·  Claude  ·  a", true);
    a.list.briefs = vec![task];
    renew(&mut a, HERE, Connection::Claude);
    assert_eq!(runs(&a, HERE), None);
    // The other one rests.
    renew(&mut a, HERE, Connection::Codex);
    assert_eq!(runs(&a, HERE), Some(Connection::Codex));
}
#[test]
fn only_the_three_programs_can_be_named() {
    let mut a = app();
    for conn in crate::probes::programs() {
        renew(&mut a, HERE, conn);
        let known = renewal::known().any(|one| one == conn);
        assert_eq!(runs(&a, HERE).is_some(), known, "{conn}");
        a.versions.0.get_mut(HERE).unwrap().runs = None;
    }
}
#[test]
fn the_end_of_the_window_asks_while_a_program_is_replaced() {
    let mut a = app();
    renew(&mut a, HERE, Connection::Claude);
    let _ = a.update(Msg::Quit);
    assert!(a.asks_stop());
    assert!(has(&a, "Güncelleme sürüyor…"));
}
#[test]
fn no_message_starts_a_program_that_is_being_replaced() {
    let mut a = app();
    a.tab().chat.connection = Connection::Claude;
    renew(&mut a, HERE, Connection::Codex);
    assert!(a.waits_for_version().is_none());
    a.versions.0.get_mut(HERE).unwrap().runs = None;
    renew(&mut a, HERE, Connection::Claude);
    assert!(a.waits_for_version().is_some());
    assert!(
        a.toast
            .as_ref()
            .unwrap()
            .words()
            .contains("yazdıkların kalır")
    );
}
#[test]
fn a_host_that_only_says_wait_is_given_up() {
    let pipe = Pipe::to(|v| match v["op"].as_str() {
        Some("verify_poll") => Ok(json!({"pending":true})),
        Some("verify_stop") => Ok(json!({})),
        _ => Ok(json!({"check":"x"})),
    });
    let start = Instant::now();
    let ask = || json!({"op":renewal::FEATURE,"project":"p","action":"look"});
    // The window holds the connection all the time.
    let why = within(pipe.clone(), ask(), Duration::from_millis(300)).unwrap_err();
    assert!(why.contains("söylemedi") && start.elapsed() < Duration::from_secs(5));
    let refuses = Pipe::to(|_| Err("Bu asistan buradan güncellenemez.".into()));
    let why = within(refuses, ask(), Duration::from_secs(9)).unwrap_err();
    assert_eq!(why, "Bu asistan buradan güncellenemez.");
}
#[test]
fn a_connected_computer_has_a_card_of_its_own() {
    let mut a = app();
    a.far("Sunucu", "/home/deniz/magaza".into());
    a.page = Page::Connections;
    let id = a.far_places()[0].profile.id();
    let row = json!({"bin":"claude","installed":true,"version":"2.1.300","newer":""});
    let all = told(&json!({"assistants":[row]}));
    let _ = a.update(Act::Told(id.clone(), Ok(all)).into());
    assert!(has(&a, "Sunucu üzerindeki asistanların sürümü"));
    assert!(has(&a, "2.1.300 sürümü") && !has(&a, "2.1.358 sürümü"));
    // From a chat of this computer both are in view.
    let far = std::mem::replace(&mut a.active, 0);
    assert!(has(&a, "2.1.300 sürümü") && has(&a, "2.1.358 sürümü"));
    a.active = far;
    // A chat here is no reason to leave the program there alone.
    renew(&mut a, &id, Connection::Claude);
    // Its connection is not closed for a new Huddlemux meanwhile.
    assert!(a.versions.runs_at(&id));
    assert_eq!(runs(&a, &id), Some(Connection::Claude));
    assert_eq!(runs(&a, HERE), None);
    a.versions.0.get_mut(&id).unwrap().runs = None;
    a.tab().busy = true;
    renew(&mut a, &id, Connection::Claude);
    assert_eq!(runs(&a, &id), None);
    a.tab().busy = false;
    // Whoever may only look gets no button, and a press from before does nothing.
    a.ssh.links.values_mut().for_each(|l| l.write = false);
    assert!(has(&a, "Salt okunur bağlantıda güncelleme yapılamaz."));
    renew(&mut a, &id, Connection::Claude);
    assert_eq!(runs(&a, &id), None);
}
#[test]
fn an_older_host_is_told_kindly() {
    let mut a = app();
    a.far_from("Sunucu", "/home/deniz/magaza".into(), true);
    a.page = Page::Connections;
    assert!(has(&a, OLD));
    let id = a.far_places()[0].profile.id();
    renew(&mut a, &id, Connection::Claude);
    assert_eq!(runs(&a, &id), None);
}
#[test]
fn what_a_host_tells_is_only_numbers_and_plain_words() {
    let bad = json!({"assistants":[
        {"bin":"claude","installed":"yes","version":"<b>1</b>","newer":{"a":1}},
        {"bin":"codex","installed":true,"version":"0.180.0 \u{1b}[31mkötü","newer":"9.9"},
        {"bin":"sh","installed":true,"version":"1.0.0"},
    ]});
    let all = told(&bad);
    assert_eq!(all.len(), 3);
    assert_eq!(
        all[0],
        Standing {
            installed: false,
            ..standing(Connection::Claude, "", "")
        }
    );
    assert_eq!(all[1], standing(Connection::Codex, "0.180.0", ""));
    assert_eq!(all[2], standing(AGY, "", ""));
    assert!(
        told(&json!({"assistants":"x"}))
            .iter()
            .all(|s| !s.installed)
    );
    let long = format!(
        "bir\u{1b}[2J\u{202e}\n\n{}\n{}",
        "a".repeat(9000),
        "satır\n".repeat(90)
    );
    let words = neat(&long);
    assert!(!words.contains(['\u{1b}', '\u{202e}']));
    assert!(words.lines().count() <= LINES && words.lines().all(|l| l.chars().count() <= LINE));
}
