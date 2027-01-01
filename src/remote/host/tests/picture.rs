//! A picture goes only to whoever has the code, by its own question.
use super::*;
use crate::{chat::Chat, connection::Connection, remote::bridge::chats::tests::Place};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03\0\xff-";
const ASKED: &str = r#"{"page":true,"key":1,"place":"PLACE","index":0}"#;

/// What the share says to a request with these lines in its head: the head and the bytes.
fn said(service: &Arc<Service>, line: &str, more: &str, body: &str) -> (String, Vec<u8>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut page = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (host, login) = (&service.url[8..], &service.login);
    // In one piece: a request that is refused before all of it was read breaks the connection.
    let request = format!(
        "{line} HTTP/1.1\r\nHost: {host}\r\nTailscale-User-Login: {login}\r\nContent-Length: {}\r\n{more}\r\n{body}",
        body.len()
    );
    page.write_all(request.as_bytes()).unwrap();
    service.handle(listener.accept().unwrap().0).unwrap();
    let mut said = Vec::new();
    page.read_to_end(&mut said).unwrap();
    let end = said.windows(4).position(|b| b == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(said[..end].to_vec()).unwrap();
    (head, said[end + 4..].to_vec())
}
fn coded(code: &str) -> String {
    format!("Content-Type: application/json\r\nX-Huddlemux-Code: {code}\r\n")
}
/// A share of one chat with a picture, and what asks for it.
fn shared(name: &str) -> (Place, Arc<Service>, String) {
    let place = Place::new(name, &["proje"]);
    let dir = place.0.join("proje");
    let log = dir.join("log.jsonl");
    let mut data = String::new();
    crate::picture::encode(PNG, &mut data);
    let row = format!(
        r#"{{"type":"user","timestamp":"2026-12-20T10:00:00Z","sessionId":"a1","uuid":"u1","message":{{"role":"user","content":[{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{data}"}}}},{{"type":"text","text":"Bak"}}]}}}}"#
    );
    std::fs::write(&log, row + "\n").unwrap();
    let end = std::fs::metadata(&log).unwrap().len();
    let board = Board::new(dir.clone(), false, false, None).unwrap();
    let mut chat = Chat::at(Connection::Claude, dir, None).unwrap();
    (chat.id, chat.source) = (Some("a1".into()), Some(log));
    board.holds(1, chat);
    let service = Arc::new(terminal("048213", board));
    (place, service, ASKED.replace("PLACE", &format!("{end}.0")))
}

#[test]
fn a_picture_needs_the_code_and_comes_as_nothing_but_a_picture() {
    let (_place, service, ask) = shared("host-picture");
    let (head, bytes) = said(&service, "POST /picture", &coded("048213"), &ask);
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert_eq!(bytes, PNG);
    for line in [
        "Content-Type: image/png",
        "X-Content-Type-Options: nosniff",
        "Cache-Control: no-store",
        "Cross-Origin-Resource-Policy: same-origin",
        "Content-Security-Policy: default-src 'none'; sandbox; frame-ancestors 'none'",
    ] {
        assert!(head.contains(&format!("\r\n{line}")), "{line}: {head}")
    }
    // What does not work is said in words.
    let gone = ask.replace("\"index\":0", "\"index\":5");
    let (head, words) = said(&service, "POST /picture", &coded("048213"), &gone);
    assert!(head.contains("Content-Type: application/json"), "{head}");
    let words = String::from_utf8(words).unwrap();
    assert!(words.starts_with(r#"{"error":"Görsel"#), "{words}");
}

#[test]
fn nobody_gets_a_picture_without_the_code_or_with_it_in_an_address() {
    let (_place, service, ask) = shared("host-guess");
    let refused = |line: &str, more: &str| {
        let (head, bytes) = said(&service, line, more, &ask);
        assert!(!bytes.windows(4).any(|b| b == &PNG[..4]), "{line}");
        head.split(' ').nth(1).unwrap().to_owned()
    };
    let form = "Content-Type: text/plain\r\nX-Huddlemux-Code: 048213\r\n";
    for (line, more) in [
        ("GET /picture", coded("048213").as_str()),
        (
            "POST /picture?code=048213",
            "Content-Type: application/json\r\n",
        ),
        ("POST /picture", "Content-Type: application/json\r\n"),
        ("POST /picture", form),
    ] {
        assert_eq!(refused(line, more), "403", "{line} {more}")
    }
    // Guessing here counts like guessing anywhere else.
    for _ in 0..6 {
        assert_eq!(refused("POST /picture", &coded("111111")), "403")
    }
    assert_eq!(refused("POST /picture", &coded("048213")), "429");
    assert_eq!(status(&service, "048213"), "429");
}

#[test]
fn two_pictures_at_a_time_are_read_and_whoever_asks_for_a_third_has_to_wait() {
    let (_place, service, ask) = shared("host-busy");
    let picture = |ask: &str| said(&service, "POST /picture", &coded("048213"), ask);
    // One that does not work leaves its place free as well.
    for _ in 0..3 {
        assert_eq!(picture(&ask).1, PNG);
        assert!(picture("{}").0.contains("application/json"));
    }
    let turns = &service.board.as_ref().unwrap().turns;
    let one = turns.take().unwrap();
    assert_eq!(picture(&ask).1, PNG);
    let two = turns.take().unwrap();
    let (head, words) = picture(&ask);
    assert!(head.starts_with("HTTP/1.1 429 "), "{head}");
    assert_eq!(words, code::SLOW.as_bytes());
    // Messages are read all the same, and it counts as no wrong code.
    assert_eq!(status(&service, "048213"), "200");
    drop(two);
    assert_eq!(picture(&ask).1, PNG);
    drop(one);
}

#[test]
fn a_page_may_show_only_the_pictures_that_its_script_made() {
    let (_place, service, _) = shared("host-policy");
    let (head, _) = said(&service, "POST /rpc", &coded("048213"), "{}");
    let policy = head.split("Content-Security-Policy: ").nth(1).unwrap();
    let policy = policy.split("\r\n").next().unwrap();
    assert!(policy.starts_with("default-src 'none'; "), "{policy}");
    assert!(policy.contains("; img-src 'self' blob:; "), "{policy}");
    for loose in ["data:", "*", "unsafe", "http"] {
        assert!(!policy.contains(loose), "{loose}: {policy}")
    }
    // Only the two picture modules may create local browser image URLs.
    let shots = include_str!("../../shots.js");
    let uploads = include_str!("../../attachments.js");
    assert!(uploads.contains(r#"url.startsWith("blob:")"#));
    for (module, count) in [(shots, 1), (uploads, 2)] {
        assert!(SCRIPT.contains(module));
        assert_eq!(module.matches(".src").count(), 1);
        assert_eq!(module.matches(".src = url").count(), 1);
        assert_eq!(module.matches("createObjectURL(").count(), count);
        assert_eq!(module.matches("revokeObjectURL(").count(), count);
        for forbidden in ["innerHTML", ".href", "://", "eval(", "localStorage"] {
            assert!(!module.contains(forbidden), "{forbidden}")
        }
    }
    let rest = SCRIPT.replace(shots, "").replace(uploads, "");
    for forbidden in [".src", "createObjectURL(", "revokeObjectURL("] {
        assert!(!rest.contains(forbidden));
    }
}

#[test]
fn large_messages_have_a_separate_bounded_budget_for_images_only() {
    let data = "a".repeat(MAX_BODY);
    let body = format!(r#"{{"page":true,"op":"send","text":"ok","images":["{data}"]}}"#);
    assert!(large_message(body.as_bytes(), false));
    let poll = body.replace("send", "poll");
    assert!(!large_message(poll.as_bytes(), false));
    let text = format!(r#"{{"text":"{data}","images":["xxxx"]}}"#);
    assert!(!large_message(text.as_bytes(), true));
    let (_, service, _) = shared("host-uploads");
    assert!(!service.can_upload("POST /rpc HTTP/1.1", &HashMap::new()));
    assert!(!service.can_upload(shots::ASKED, &HashMap::new()));
}
