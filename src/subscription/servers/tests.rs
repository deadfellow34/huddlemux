//! The lines are written after the public Agent SDK of Claude Code and the schema that
//! `codex app-server generate-json-schema` of 0.180 gives.
use super::*;
use crate::json::parse;

const THREAD: Option<&str> = Some("d");
fn line(text: &str) -> Value<'_> {
    parse(text.as_bytes()).unwrap()
}
fn init(rows: &[(&str, &str)]) -> String {
    let row = |(name, status): &(&str, &str)| format!(r#"{{"name":"{name}","status":"{status}"}}"#);
    let rows: Vec<_> = rows.iter().map(row).collect();
    format!(
        r#"{{"type":"system","subtype":"init","mcp_servers":[{}]}}"#,
        rows.join(",")
    )
}
fn answer(id: &str, body: &str) -> String {
    format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{id}","response":{body}}}}}"#
    )
}
fn started(name: &str, status: &str, error: &str) -> String {
    format!(
        r#"{{"method":"mcpServer/startupStatus/updated","params":{{"threadId":"d","name":"{name}","environmentId":null,"status":"{status}","error":{error},"failureReason":null}}}}"#
    )
}
fn states(board: &Board) -> Vec<(&str, State, Option<u32>)> {
    let row = |s: &'_ Server| (s.state, s.tools);
    let rows = board.rows.iter();
    rows.map(|s| (&*s.name, row(s).0, row(s).1)).collect()
}
/// A question that is due now is asked, and only once.
fn asks(board: &mut Board, provider: Provider) -> String {
    let asked = board.tick(provider, "d").0.unwrap();
    assert_eq!(board.tick(provider, "d"), (None, false));
    asked
}

#[test]
fn claude_code_is_asked_for_the_tools_and_the_reasons() {
    let mut board = Board::default();
    assert!(!board.busy() && board.tick(Provider::Claude, "").0.is_none());
    let first = init(&[("depo", "pending"), ("takvim", "needs-auth"), ("x", "odd")]);
    assert!(board.claude(&line(&first)));
    assert_eq!(
        asks(&mut board, Provider::Claude),
        r#"{"type":"control_request","request_id":"huddlemux-servers","request":{"subtype":"mcp_status"}}"#
    );
    let told = answer(
        LOOK,
        r#"{"mcpServers":[{"name":"depo","status":"failed","error":"spawn npx ENOENT https://a.example/k?key=abcdef0123456789","config":{"env":{"KEY":"gizli"}}},{"name":"takvim","status":"needs-auth"},{"name":"arama","status":"connected","tools":[{"name":"a"},{"name":"b"}]}]}"#,
    );
    assert_eq!(board.heard(&line(&told)), Some(true));
    let rows = [
        ("depo", State::Failed, None),
        ("takvim", State::Login, None),
        ("arama", State::Ready, Some(2)),
    ];
    assert_eq!(states(&board), rows);
    assert_eq!(board.rows[0].why, "spawn npx ENOENT https://a.example/…");
    assert!(board.rows.iter().all(|s| s.switch));
    // The next turn brings the same without the numbers, and nobody has to ask again.
    let same = init(&[
        ("depo", "failed"),
        ("takvim", "needs-auth"),
        ("arama", "connected"),
    ]);
    assert!(!board.claude(&line(&same)) && !board.busy());
    assert_eq!(states(&board), rows);
    // One that is no longer in the settings goes.
    assert!(board.claude(&line(&init(&[("arama", "connected")]))));
    assert_eq!(states(&board), rows[2..]);
    let other = r#"{"type":"control_response","response":{"request_id":"huddlemux-effort"}}"#;
    assert_eq!(board.heard(&line(other)), None);
}

#[test]
fn a_server_that_still_starts_is_looked_at_again_but_not_for_ever() {
    let mut board = Board::default();
    board.claude(&line(&init(&[("depo", "pending")])));
    let pending = answer(
        LOOK,
        r#"{"mcpServers":[{"name":"depo","status":"pending"}]}"#,
    );
    let mut times = 0;
    while board.due.is_some() {
        board.due = Some(Instant::now());
        asks(&mut board, Provider::Claude);
        assert_eq!(board.heard(&line(&pending)), Some(false));
        times += 1;
    }
    assert_eq!(times, AGAIN.len() + 1);
    assert!(!board.busy());
}

#[test]
fn claude_code_connects_a_server_again_and_switches_it_off() {
    let mut board = Board::default();
    board.claude(&line(&init(&[
        ("de\\\"po", "failed"),
        ("arama", "connected"),
    ])));
    asks(&mut board, Provider::Claude);
    let again = Order::Again("de\"po".into());
    assert_eq!(
        board.order(again.clone(), Provider::Claude).unwrap(),
        r#"{"type":"control_request","request_id":"huddlemux-server-1","request":{"subtype":"mcp_reconnect","serverName":"de\"po"}}"#
    );
    assert_eq!(board.rows[0].state, State::Starting);
    assert_eq!(board.order(again, Provider::Claude), None, "once is enough");
    // What was true before the order does not overwrite it.
    let old = answer(
        LOOK,
        r#"{"mcpServers":[{"name":"de\"po","status":"failed"},{"name":"arama","status":"connected","tools":[]}]}"#,
    );
    board.heard(&line(&old));
    assert_eq!(board.rows[0].state, State::Starting);
    let refused = r#"{"type":"control_response","response":{"subtype":"error","request_id":"huddlemux-server-1","error":"Connection closed"}}"#;
    assert_eq!(board.heard(&line(refused)), Some(true));
    assert_eq!(
        (board.rows[0].state, &*board.rows[0].why),
        (State::Failed, "Connection closed")
    );
    let off = Order::Switch("arama".into(), false);
    assert!(
        board
            .order(off.clone(), Provider::Claude)
            .unwrap()
            .contains(r#"{"subtype":"mcp_toggle","serverName":"arama","enabled":false}"#)
    );
    assert_eq!(board.rows[1].state, State::Off);
    assert_eq!(
        board.heard(&line(&answer("huddlemux-server-2", "{}"))),
        Some(true)
    );
    assert!(board.due.is_some(), "how it is now has to be asked");
    // One that could not be switched off is still there, with its tools.
    board.set(1, State::Ready, "");
    board.rows[1].tools = Some(3);
    board.order(off, Provider::Claude).unwrap();
    board.heard(&line(&refused.replace("server-1", "server-3")));
    assert_eq!(states(&board)[1], ("arama", State::Ready, Some(3)));
    assert_eq!(
        board.order(Order::Again("yok".into()), Provider::Claude),
        None
    );
}

#[test]
fn an_order_without_an_answer_does_not_wait_for_ever() {
    let mut board = Board::default();
    board.claude(&line(&init(&[("depo", "failed")])));
    asks(&mut board, Provider::Claude);
    board
        .order(Order::Again("depo".into()), Provider::Claude)
        .unwrap();
    let long_ago = Instant::now().checked_sub(SILENT).unwrap();
    board.asked[0].at = long_ago;
    board.looked = Some(long_ago);
    assert_eq!(board.tick(Provider::Claude, ""), (None, true));
    assert_eq!(
        (board.rows[0].state, &*board.rows[0].why),
        (State::Failed, NO_REPLY)
    );
    assert!(!board.busy());
    let late = answer("huddlemux-server-1", "{}");
    assert_eq!(board.heard(&line(&late)), Some(false));
}

#[test]
fn codex_tells_by_itself_and_is_asked_for_the_tools() {
    let mut board = Board::default();
    assert!(board.codex(&line(&started("depo", "starting", "null")), None, false));
    assert!(board.codex(&line(&started("arama", "starting", "null")), None, false));
    let gone = r#""MCP client for `depo` failed to start: MCP startup failed: No such file or directory (os error 2)""#;
    assert!(board.codex(&line(&started("depo", "failed", gone)), THREAD, false));
    assert!(!board.busy(), "one of them still starts");
    assert!(board.codex(&line(&started("arama", "ready", "null")), THREAD, false));
    assert!(!board.codex(
        &line(&started("arama", "failed", gone)),
        Some("other"),
        false
    ));
    assert_eq!(
        board.tick(Provider::Codex, "").0,
        None,
        "it has no name yet"
    );
    assert_eq!(
        asks(&mut board, Provider::Codex),
        r#"{"method":"mcpServerStatus/list","id":"huddlemux-servers","params":{"threadId":"d","detail":"toolsAndAuthOnly","limit":32}}"#
    );
    let list = r#"{"id":"huddlemux-servers","result":{"data":[{"name":"depo","runtimeStatus":"failed","tools":{},"toolsError":null,"authStatus":"unsupported"},{"name":"arama","runtimeStatus":"connected","tools":{"a":{},"b":{},"c":{}},"toolsError":null,"authStatus":"unsupported"},{"name":"posta","runtimeStatus":null,"tools":{},"toolsError":null,"authStatus":"notLoggedIn"},{"name":"not","runtimeStatus":"disabled","tools":{},"authStatus":"unknown"}],"nextCursor":null}}"#;
    assert_eq!(board.heard(&line(list)), Some(true));
    assert_eq!(
        states(&board),
        [
            ("depo", State::Failed, None),
            ("arama", State::Ready, Some(3)),
            ("posta", State::Login, None),
            ("not", State::Off, None),
        ]
    );
    assert_eq!(board.rows[0].why, "No such file or directory (os error 2)");
    assert!(board.rows.iter().all(|s| !s.switch));
    assert_eq!(
        board.order(Order::Switch("arama".into(), false), Provider::Codex),
        None
    );
    assert_eq!(
        board
            .order(Order::Again("depo".into()), Provider::Codex)
            .unwrap(),
        r#"{"method":"config/mcpServer/reload","id":"huddlemux-server-2"}"#
    );
    board.heard(&line(r#"{"id":"huddlemux-server-2","result":{}}"#));
    assert_eq!(
        board.rows[0].state,
        State::Later,
        "it comes with the next turn"
    );
    // An older one neither says whose server it is nor is it asked.
    let mut old = Board::default();
    let ready = started("arama", "ready", "null").replace(r#""threadId":"d","#, "");
    assert!(old.codex(&line(&ready), THREAD, false) && !old.busy());
}

#[test]
fn a_failure_that_a_turn_reads_once_more_is_not_newer_than_what_came_since() {
    let mut board = Board::default();
    let failed = started("depo", "failed", "null");
    assert!(board.codex(&line(&failed), THREAD, true));
    assert!(board.codex(&line(&started("depo", "ready", "null")), THREAD, false));
    assert!(!board.codex(&line(&failed), THREAD, false));
    assert_eq!(board.rows[0].state, State::Ready);
    assert!(
        board.codex(&line(&failed), THREAD, false),
        "this one is new"
    );
}

#[test]
fn a_list_without_end_is_cut() {
    let rows: Vec<_> = (0..90).map(|n| format!("s{n}")).collect();
    let rows: Vec<_> = rows.iter().map(|n| (&**n, "failed")).collect();
    let mut board = Board::default();
    board.claude(&line(&init(&rows)));
    assert_eq!((board.rows.len(), board.raw.len()), (MAX, MAX));
}

#[cfg(unix)]
mod whole {
    use super::*;
    use crate::{
        agents::Roster,
        subscription::{Backend, Told, codex_stop::tests::conn, window::Window},
    };

    fn watched(script: &str, provider: Provider) -> Backend {
        let mut conn = conn(script);
        (conn.provider, conn.heeded) = (provider, true);
        conn.pipe.told = Some(Told::default());
        conn
    }
    fn until(conn: &mut Backend, what: &str, done: impl Fn(&Backend) -> bool) {
        let start = Instant::now();
        while !done(conn) {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            conn.idle(&mut Roster::default());
        }
    }

    #[test]
    fn claude_code_tells_of_its_servers_in_a_turn_and_takes_an_order_after_it() {
        let begins =
            init(&[("depo", "failed")]).replace(r#""subtype""#, r#""session_id":"d","subtype""#);
        let list = answer(
            LOOK,
            r#"{"mcpServers":[{"name":"depo","status":"failed","error":"boom"}]}"#,
        );
        let done = r#"{"type":"result","subtype":"success","session_id":"d","is_error":false,"result":"Tamam"}"#;
        let again = answer("huddlemux-server-1", "{}");
        let back = answer(
            LOOK,
            r#"{"mcpServers":[{"name":"depo","status":"connected","tools":[{"name":"a"}]}]}"#,
        );
        let script = format!(
            "read ask; echo '{begins}'; read look; echo '{list}'; echo '{done}'; read order; echo '{again}'; read look; echo '{back}'; read end"
        );
        let mut claude = watched(&script, Provider::Claude);
        let mut window = Window::new();
        claude
            .claude_turn("Selam", "\"Selam\"", &mut window)
            .unwrap();
        assert_eq!(window.servers[0].why, "boom");
        assert!(!claude.tends());
        claude.order_server(Order::Again("depo".into())).unwrap();
        assert!(claude.tends());
        until(&mut claude, "connected", |c| {
            c.servers()[0].state == State::Ready
        });
        assert_eq!(claude.servers()[0].tools, Some(1));
        assert!(
            !claude.speaks() && !claude.tends(),
            "nothing of it is an answer"
        );
    }

    #[test]
    fn codex_connects_again_between_two_turns() {
        let gone = started("depo", "failed", "null");
        let turn = r#"{"id":5,"result":{"turn":{"id":"t2"}}}
{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"t2","status":"completed"}}}"#;
        let list = r#"{"id":"huddlemux-servers","result":{"data":[{"name":"depo","runtimeStatus":"failed","tools":{}}]}}"#;
        let script = format!(
            "read ask; echo '{gone}'; read look; echo '{list}\n{turn}'; read order; echo '{}'; read end",
            r#"{"id":"huddlemux-server-1","result":{}}"#
        );
        let mut codex = watched(&script, Provider::Codex);
        let mut window = Window::new();
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        assert_eq!(window.servers[0].state, State::Failed);
        assert!(!codex.attends() && !codex.tends());
        codex.order_server(Order::Again("depo".into())).unwrap();
        until(&mut codex, "reloaded", |c| {
            c.servers()[0].state == State::Later
        });
        assert!(!codex.tends());
    }
}
