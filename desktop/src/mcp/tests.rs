use super::{view::plain, *};
use crate::testing::Window;
use huddlemux_core::stream::Event;

fn server(name: &str, state: State, tools: Option<u32>) -> Server {
    Server {
        name: name.into(),
        state,
        tools,
        switch: true,
        ..Server::default()
    }
}
fn broken() -> Vec<Server> {
    vec![
        server("arama", State::Ready, Some(12)),
        Server {
            why: "spawn npx ENOENT".into(),
            ..server("depo", State::Failed, None)
        },
        server("takvim", State::Login, None),
    ]
}
fn app() -> App {
    let mut a = App::new().0;
    a.page = crate::app::Page::Chat;
    a.scanning = false;
    a.tab().chat.connection = Connection::Claude;
    a.tab().add_doc(crate::app::Doc::new(true, "Selam".into()));
    a.tab().worker = Some(crate::worker::Handle::idle().0);
    a.prefs = Default::default();
    a.right = true;
    a.prefs.tab = panel::Tab::Details;
    a
}
fn tall() -> Window {
    Window::of(iced::Size::new(1400., 1600.))
}
fn seen(a: &App) -> String {
    tall().texts(a).join("\n")
}
fn marked(a: &App) -> bool {
    a.current().unseen().next().is_some()
}
/// As the worker sends it.
fn hears(a: &mut App, rows: Vec<Server>) {
    let t = a.current();
    let wire = crate::worker::Wire {
        #[cfg(feature = "visual-test")]
        arrived: Instant::now(),
        id: t.id,
        turn: t.turn,
        value: crate::worker::Output::Notice(Event::Servers(rows)),
    };
    // Through the window, which lets only some news in between two turns.
    let _ = a.update(Msg::Wire(wire));
}

#[test]
fn the_panel_lists_the_servers_with_what_is_wrong_first() {
    let mut a = app();
    let mut w = tall();
    assert!(
        !w.texts(&a).join("\n").contains("MCP sunucuları"),
        "nobody knows of one"
    );
    hears(&mut a, broken());
    let shown = w.texts(&a).join("\n");
    for words in [
        "MCP sunucuları",
        "1 bağlı",
        "12 araç",
        "Sunucunun programı bulunamadı",
    ] {
        assert!(shown.contains(words), "{words}: {shown}");
    }
    assert!(
        !shown.contains("ENOENT"),
        "the program's words are only in the tip"
    );
    let at = |word: &str| shown.find(word).unwrap();
    assert!(at("depo") < at("takvim") && at("takvim") < at("arama"));
}

#[test]
fn a_press_connects_a_server_again_once() {
    let mut a = app();
    hears(&mut a, broken());
    let mut w = tall();
    w.settle_on(&mut a, "Yeniden bağla");
    let asked = [Order::Again("depo".into())];
    assert_eq!(a.current().worker.as_ref().unwrap().ordered(), asked);
    assert!(
        !w.texts(&a).join("\n").contains("Yeniden bağla"),
        "it is on its way"
    );
    let _ = a.servers_act(Act::Order(Order::Switch("arama".into(), false)));
    assert_eq!(a.current().worker.as_ref().unwrap().ordered(), asked);
    // The answer frees the buttons.
    hears(&mut a, vec![server("depo", State::Ready, Some(1))]);
    let _ = a.servers_act(Act::Order(Order::Switch("depo".into(), false)));
    let _ = a.servers_act(Act::Order(Order::Again("yok".into())));
    let all = a.current().worker.as_ref().unwrap().ordered();
    assert_eq!(all[1..], [Order::Switch("depo".into(), false)]);
}

#[test]
fn a_failed_server_has_a_mark_until_the_user_has_looked() {
    let mut a = app();
    let old = "“depo” adlı MCP sunucusu açılamadı, araçları bu sohbette yok";
    a.tab().busy = true;
    let notice = |words: &str| crate::worker::Output::Notice(Event::Notice(words.into()));
    a.tab().apply_output(notice(old));
    assert_eq!(a.current().notice, "", "the list tells it");
    a.tab().apply_output(notice("Başka bir şey"));
    assert_eq!(a.current().notice, "Başka bir şey");
    a.tab().busy = false;
    assert!(!marked(&a));
    hears(&mut a, broken());
    assert!(marked(&a));
    let _ = a.servers_act(Act::Show);
    assert!(!marked(&a));
    // The same failure at the next turn is no news, one after a good time is.
    hears(&mut a, broken());
    assert!(!marked(&a));
    hears(&mut a, vec![server("depo", State::Ready, None)]);
    hears(&mut a, broken());
    assert!(marked(&a));
}

#[test]
fn without_a_process_the_list_stays_and_says_when_it_goes_on() {
    let mut a = app();
    hears(&mut a, broken());
    hears(&mut a, Vec::new());
    let shown = seen(&a);
    assert!(shown.contains("depo") && shown.contains("sıradaki mesajla yeniden bağlanır"));
    assert!(!shown.contains("Yeniden bağla\n"), "{shown}");
    let _ = a.servers_act(Act::Order(Order::Again("depo".into())));
    assert!(a.current().worker.as_ref().unwrap().ordered().is_empty());
    // Another assistant has servers of its own.
    a.tab().chat.connection = Connection::Codex;
    assert!(a.current().servers().is_empty());
}

#[test]
fn a_long_list_is_folded() {
    let mut a = app();
    let rows = (0..12).map(|n| server(&format!("sunucu-{n}"), State::Ready, None));
    hears(&mut a, rows.collect());
    let mut w = tall();
    let shown = w.texts(&a).join("\n");
    assert!(shown.contains("sunucu-5") && !shown.contains("sunucu-6"));
    w.settle_on(&mut a, "6 sunucu daha");
    assert!(w.texts(&a).join("\n").contains("sunucu-11"));
}

#[test]
fn a_host_is_asked_for_the_list_and_told_the_order() {
    let mut a = App::new().0;
    a.far("Ofis", "/srv/proje".into());
    a.page = crate::app::Page::Chat;
    a.tab().add_doc(crate::app::Doc::new(true, "Selam".into()));
    a.right = true;
    a.prefs.tab = panel::Tab::Details;
    a.tab().ssh.as_mut().unwrap().key = 7;
    let (_, op, ask) = a.far_servers_due().unwrap();
    assert!(op == Op::Servers(false) && ask == json!({"op":"mcp-chat-v1"}));
    assert!(a.far_servers_due().is_none(), "once is enough");
    let told = json!({"servers":[{"name":"depo","state":"failed","why":"boom","switch":true}]});
    let id = a.current().id;
    a.servers_told(id, false, Ok(&told));
    assert_eq!(a.current().servers()[0].why, "boom");
    let _ = a.servers_act(Act::Order(Order::Again("depo".into())));
    assert!(a.current().servers.waits());
    a.tab().servers.asked = Instant::now().checked_sub(PAUSE);
    assert!(
        a.far_servers_due().is_some(),
        "after an answer nobody else would tell it"
    );
    a.servers_told(id, true, Err("x"));
    assert!(!a.current().servers.waits() && a.current().servers.refused);
    // The polls of an answer bring the list as well.
    let poll = json!({"servers":[{"name":"depo","state":"ready","tools":4}]});
    a.tab().servers_there(&poll);
    a.tab().servers_there(&json!({}));
    assert_eq!(a.current().servers()[0].tools, Some(4));
}

#[test]
fn an_order_has_the_words_that_the_host_reads() {
    for order in [
        Order::Again("a \"b\"".into()),
        Order::Switch("depo".into(), true),
    ] {
        let fields = format!(r#"{{"op":"{MCP}",{}}}"#, order.fields());
        let same: Value = serde_json::from_str(&fields).unwrap();
        assert_eq!(question(Some(&order)), same);
    }
}

#[test]
fn an_older_host_is_named_as_the_reason() {
    let mut a = App::new().0;
    a.far("Ofis", "/srv/proje".into());
    a.page = crate::app::Page::Chat;
    a.tab().add_doc(crate::app::Doc::new(true, "Selam".into()));
    a.right = true;
    a.prefs.tab = panel::Tab::Details;
    for link in a.ssh.links.values_mut() {
        link.features.retain(|f| f != MCP)
    }
    assert!(a.far_servers_due().is_none());
    let shown = seen(&a);
    assert!(
        shown.contains("uzak bilgisayardaki Huddlemux’u güncelle"),
        "{shown}"
    );
}

#[test]
fn the_reason_of_a_failure_stands_in_plain_words() {
    for (why, words) in [
        ("spawn npx ENOENT", "Sunucunun programı bulunamadı"),
        (
            "No such file or directory (os error 2)",
            "Sunucunun programı bulunamadı",
        ),
        ("request timed out", "Zamanında yanıt vermedi"),
        ("HTTP 401 Unauthorized", "Sunucu girişi kabul etmedi"),
        ("connect ECONNREFUSED 127.0.0.1:9", "Sunucuya ulaşılamadı"),
        (
            "MCP error -32000: Connection closed",
            "Sunucu açılır açılmaz kapandı",
        ),
        ("", "Sunucuya bağlanılamadı"),
    ] {
        assert_eq!(plain(why), words, "{why}")
    }
}
