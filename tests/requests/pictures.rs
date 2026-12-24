use super::*;
use huddlemux_core::picture::Picture;
use std::path::Path;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfoobar";
const JPEG: &[u8] = b"\xff\xd8\xff";
/// The same bytes as text.
const PNG_TEXT: &str = "iVBORw0KGgpmb29iYXI=";
const JPEG_TEXT: &str = "/9j/";
const FILES: &[(&str, &[u8])] = &[("a.png", PNG), ("b \"ç\".jpg", JPEG)];

/// Sends "Bu ne?" with the pictures, and gives back the window and what the
/// provider was told. `change` runs between choosing and sending.
fn send(connection: Connection, change: impl FnOnce()) -> (Window, String) {
    let mut chat = Chat::at(connection, std::env::current_dir().unwrap(), None).unwrap();
    let mut window = Window::new(&chat, vec![], Some(LIMIT));
    let base = huddlemux_core::system::own().unwrap();
    let pictures = FILES.iter().map(|(name, _)| Picture::open(Path::new(name)));
    let pictures: Vec<_> = pictures.collect::<Result<_, _>>().unwrap();
    change();
    window.end = Engine::default().send_with(&mut chat, &base, "Bu ne?", &pictures, &mut window);
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    (
        window,
        fs::read_to_string(home.join("wire")).unwrap_or_default(),
    )
}
fn line<'a>(wire: &'a str, with: &str) -> &'a str {
    let mut lines = wire.lines().filter(|l| l.contains(with));
    let line = lines
        .next()
        .unwrap_or_else(|| panic!("no {with} in {wire}"));
    assert_eq!(lines.next(), None, "{with} went out twice");
    line
}

#[test]
fn claude_gets_the_pictures_before_the_words() {
    let test = "pictures::claude_gets_the_pictures_before_the_words";
    let lines = [
        r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-x"}"#,
        r#"{"type":"result","subtype":"success","session_id":"s","result":"Bir kedi"}"#,
    ];
    if !inside(test, &lines.join("\n"), FILES) {
        return;
    }
    let (window, wire) = send(Connection::Claude, || {});
    assert_eq!(window.end, Ok(()));
    let image = |mime: &str, data: &str| {
        format!(
            r#"{{"type":"image","source":{{"type":"base64","media_type":"{mime}","data":"{data}"}}}}"#
        )
    };
    let content = format!(
        r#""content":[{},{},{{"type":"text","text":"Bu ne?"}}]"#,
        image("image/png", PNG_TEXT),
        image("image/jpeg", JPEG_TEXT)
    );
    let line = line(&wire, r#""type":"user""#);
    assert!(line.contains(&content), "{line}");
}

#[test]
fn codex_reads_the_files_itself() {
    let test = "pictures::codex_reads_the_files_itself";
    let end = r#"{"method":"turn/completed","params":{"threadId":"demo","turn":{"id":"t","status":"completed"}}}"#;
    if !inside(test, end, FILES) {
        return;
    }
    let (window, wire) = send(Connection::Codex, || {});
    assert_eq!(window.end, Ok(()));
    let dir = std::env::current_dir().unwrap();
    let dir = dir.display();
    let input = format!(
        r#""input":[{{"type":"localImage","path":"{dir}/a.png"}},{{"type":"localImage","path":"{dir}/b \"ç\".jpg"}},{{"type":"text","text":"Bu ne?","text_elements":[]}}]"#
    );
    let line = line(&wire, "turn/start");
    assert!(line.contains(&input), "{line}");
}

#[test]
fn an_acp_agent_gets_them_when_it_says_so() {
    let test = "pictures::an_acp_agent_gets_them_when_it_says_so";
    if !inside(test, r#"can{"promptCapabilities":{"image":true}}"#, FILES) {
        return;
    }
    let agent = Connection::LocalAcp(huddlemux_core::connection::Profile::OpenCode);
    let (window, wire) = send(agent, || {});
    assert_eq!(window.end, Ok(()));
    let prompt = format!(
        r#""prompt":[{{"type":"image","mimeType":"image/png","data":"{PNG_TEXT}"}},{{"type":"image","mimeType":"image/jpeg","data":"{JPEG_TEXT}"}},{{"type":"text","text":"Bu ne?"}}]"#
    );
    let line = line(&wire, "session/prompt");
    assert!(line.contains(&prompt), "{line}");
}

#[test]
fn an_acp_agent_that_takes_none_is_not_asked() {
    let test = "pictures::an_acp_agent_that_takes_none_is_not_asked";
    if !inside(test, "", FILES) {
        return;
    }
    let agent = Connection::LocalAcp(huddlemux_core::connection::Profile::OpenCode);
    let (window, wire) = send(agent, || {});
    let why = "OpenCode görsel kabul etmiyor.";
    assert_eq!(window.end, Err(why.into()));
    assert_eq!(window.notices, [why]);
    assert!(!wire.contains("session/prompt"), "{wire}");
}

/// Codex would go on without the picture and only tell the model.
#[test]
fn nothing_is_sent_when_a_picture_is_gone() {
    let test = "pictures::nothing_is_sent_when_a_picture_is_gone";
    if !inside(test, "", FILES) {
        return;
    }
    let (window, wire) = send(Connection::Codex, || fs::remove_file("a.png").unwrap());
    let why = "a.png okunamadı. Taşınmış ya da silinmiş olabilir.";
    assert_eq!(window.end, Err(why.into()));
    assert_eq!(window.notices, [why]);
    assert_eq!(wire, "", "not even a process was needed");
}

#[test]
fn a_direct_api_refuses_pictures() {
    let test = "pictures::a_direct_api_refuses_pictures";
    if !inside(test, "", FILES) {
        return;
    }
    let (window, _) = send(Connection::Anthropic, || {});
    let why = "Doğrudan API sohbetleri yalnızca metin taşır, görsel eklenemez.";
    assert_eq!(
        (window.end, window.notices),
        (Err(why.into()), vec![why.into()])
    );
}
