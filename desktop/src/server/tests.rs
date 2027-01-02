use super::*;
use crate::testing::Window;
use huddlemux_core::chores::Chore;

const PAGE: &str = "http://localhost:5173/?a=1";

fn far() -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.far("Ofis", "/srv/uzak".into());
    a.tab().left_running(vec![Chore::new("b1", "npm run dev")]);
    a.tab().shows_page("b1".into(), PAGE.into());
    a
}
fn lead(a: &App, by: By) -> Lead {
    Lead {
        by,
        of: a.ssh_link().unwrap().profile.id(),
        remote: 5173,
        local: 5174,
        url: moved(PAGE, 5174).unwrap(),
    }
}

#[test]
fn a_page_is_offered_by_its_port_and_only_one_of_the_own_computer() {
    let mut a = far();
    let read = |a: &App| {
        let chore = Chore::new("b1", "npm run dev");
        let url = a.current().page_of(&chore).unwrap_or_default().to_owned();
        Window::new().read(button("b1", &url, false))
    };
    assert_eq!(read(&a), ["Aç · localhost:5173"]);
    // Another computer could send anything.
    for bad in [
        "https://evil.example/",
        "file:///etc/passwd",
        "http://localhost:1@x.dev/",
    ] {
        a.tab().shows_page("b1".into(), bad.into());
        assert_eq!(read(&a), ["Aç · localhost:5173"], "{bad}");
    }
    a.tab().shows_page("b9".into(), PAGE.into());
    assert!(!a.current().runs_chore("b9"));
}
#[test]
fn a_port_that_somebody_uses_here_is_left_alone() {
    let again = || {
        let used = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = used.local_addr().unwrap().port();
        assert!(!free(port) && !free(80));
        let other = local_for(port).unwrap();
        assert!(other != port && other >= 1024);
        drop(used);
        local_for(port) == Ok(port)
    };
    // Somebody else on this computer can take it in the same moment.
    assert!((0..5).any(|_| again()));
}
#[test]
fn a_way_to_a_server_is_there_for_as_long_as_the_server_and_its_chat() {
    let mut a = far();
    let tab = a.current().id;
    let by = By::Chore(tab, "b1".into());
    let way = lead(&a, by);
    let _ = a.update(Act::Ready(way.clone()).into());
    assert_eq!(a.leads.as_slice(), std::slice::from_ref(&way));
    a.servers_follow();
    assert_eq!(a.leads.len(), 1);
    a.tab().left_running(Vec::new());
    a.servers_follow();
    assert!(a.leads.is_empty());
    // One that has ended while its way was opened.
    let _ = a.update(Act::Ready(way).into());
    assert!(a.leads.is_empty());
    let task = lead(&a, By::Task(tab, 3));
    let _ = a.update(Act::Ready(task).into());
    assert!(a.leads.is_empty(), "no such task runs there");
}
#[cfg(unix)]
fn test_tunnel(of: &str) -> Tunnel {
    // The OS can reuse a free port between selection and OpenSSH starting up.
    for attempt in 1..=5 {
        let port = local_for(1).unwrap();
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "server::tests::a_tunnel_that_nobody_needs_any_more_ends",
        ])
        .env("HUDDLEMUX_TEST_TUNNEL_PORT", port.to_string());
        match Tunnel::open(of.into(), "Ofis".into(), cmd, port, 5173) {
            Ok(tunnel) => return tunnel,
            Err(e) if attempt < 5 && e.contains("portu kullanılıyor") => continue,
            Err(e) => panic!("{e}"),
        }
    }
    unreachable!()
}

#[cfg(unix)]
#[test]
fn a_tunnel_that_nobody_needs_any_more_ends() {
    // Only the child started by Tunnel::open listens, after the port check.
    if let Ok(port) = std::env::var("HUDDLEMUX_TEST_TUNNEL_PORT") {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, port.parse::<u16>().unwrap())).unwrap();
        listener.accept().unwrap();
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    let mut a = far();
    let way = lead(&a, By::Chore(a.current().id, "b1".into()));
    let tunnel = test_tunnel(&way.of);
    let port = tunnel.local_port;
    let way = Lead { local: port, ..way };
    a.extra.suite.tunnels.lock().unwrap().push(tunnel);
    a.leads.push(way.clone());
    assert_eq!(a.leads_to(&way.of, 5173), Some(port));
    assert_eq!(a.leads_to(&way.of, 80), None);
    a.servers_follow();
    assert_eq!(a.extra.suite.tunnels.lock().unwrap().len(), 1);
    a.tab().left_running(Vec::new());
    a.servers_follow();
    assert!(a.extra.suite.tunnels.lock().unwrap().is_empty());
}
#[test]
fn a_page_does_not_open_in_another_chat_that_is_in_view_by_now() {
    let mut a = far();
    let first = a.current().id;
    let way = lead(&a, By::Chore(first, "b1".into()));
    a.tab().chat.id = Some("ilk".into());
    let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
    assert_ne!(a.current().id, first);
    let _ = a.update(Act::Ready(way.clone()).into());
    assert!(!a.extra.preview.shows(&way.url));
    assert_eq!(a.leads.as_slice(), std::slice::from_ref(&way));
    let texts = Window::new().texts(&a);
    let told = "Sunucunun sayfası öteki sohbette hazır.";
    assert!(texts.iter().any(|t| t == told), "{texts:?}");
    // The button leads there, and the page is beside its own chat.
    let _ = a.update(Act::Show(first, way.url.clone()).into());
    assert_eq!(a.current().id, first);
    assert!(a.extra.preview.shows(&way.url));
}
