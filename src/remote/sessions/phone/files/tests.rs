use super::*;
use crate::{files::mention, remote::bridge::chats::tests::Place};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03-";

fn said(text: &str, sent: Vec<Sent>, pictures: usize) -> Entry {
    Entry {
        user: true,
        part: Part::Text(text.into()),
        at: Some(7),
        pictures,
        sent,
        mark: None,
    }
}
/// The picture of a message that was written now.
fn opened(sent: &Sent) -> Result<Shot, String> {
    load(sent, Some(crate::time::now()))
}
/// The row of a message as the page gets it.
fn row(entry: &Entry) -> String {
    let Part::Text(text) = &entry.part else {
        panic!("no message")
    };
    along(entry, text, "90.0")
}
fn parsed(row: &str) -> Value<'_> {
    json::parse(row.as_bytes()).unwrap()
}
/// A chat of Claude Code whose first message has two pictures and whose second has none.
fn board(name: &str) -> (Place, Board) {
    let place = Place::new(name, &["proje", "baska"]);
    let dir = place.0.join("proje");
    let log = dir.join("log.jsonl");
    let mut data = String::new();
    picture::encode(PNG, &mut data);
    let image = format!(
        r#"{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{data}"}}}}"#
    );
    let rows = [
        format!(
            r#"{{"type":"user","timestamp":"2026-12-20T10:00:00Z","sessionId":"a1","uuid":"u1","message":{{"role":"user","content":[{image},{image},{{"type":"text","text":"Bunlara bak"}}]}}}}"#
        ),
        r#"{"type":"assistant","timestamp":"2026-12-20T10:00:06Z","sessionId":"a1","uuid":"u4","message":{"id":"m2","role":"assistant","model":"claude-opus-5-6","content":[{"type":"text","text":"Baktım."}]}}"#.into(),
        r#"{"type":"user","timestamp":"2026-12-20T10:01:00Z","sessionId":"a1","uuid":"u5","message":{"role":"user","content":"Sağ ol"}}"#.into(),
    ];
    fs::write(&log, rows.join("\n") + "\n").unwrap();
    let board = Board::new(dir.clone(), false, false, None).unwrap();
    let chat = |dir: PathBuf, id: &str| {
        let mut chat = Chat::at(Connection::Claude, dir, None).unwrap();
        (chat.id, chat.source) = (Some(id.into()), Some(log.clone()));
        Slot::new(chat)
    };
    let mut state = board.state.lock().unwrap();
    state.slots.insert(1, chat(dir, "a1"));
    // Another folder is not shared.
    state.slots.insert(2, chat(place.0.join("baska"), "b1"));
    drop(state);
    (place, board)
}

#[test]
fn a_picture_comes_only_for_its_message_and_only_when_it_is_asked_for() {
    let (_place, board) = board("phone-pictures");
    let page = board
        .answer(br#"{"page":true,"op":"read","key":1,"before":""}"#)
        .unwrap();
    let v = parsed(&page);
    let rows = v["entries"].items();
    assert_eq!(rows[0]["text"].text(), "Bunlara bak");
    let files = rows[0]["files"].items();
    assert_eq!(files.len(), 2, "{page}");
    assert!(files[0]["picture"].yes() && files[0]["size"].number() == Some(PNG.len()));
    assert!(!page.contains("base64") && !rows[2]["files"].exists());
    let place = rows[0]["place"].text();

    let ask = |key: u64, place: &str, index: &str| {
        let ask = format!(r#"{{"page":true,"key":{key},"place":"{place}","index":{index}}}"#);
        board.picture(ask.as_bytes())
    };
    for index in ["0", "1"] {
        let (kind, bytes) = ask(1, place, index).unwrap();
        assert_eq!((kind, &*bytes), ("image/png", PNG));
    }
    assert_eq!(ask(1, place, "2").unwrap_err(), LOST);
    // The answer, and the message without pictures.
    let end = place.split('.').next().unwrap();
    for skip in [0, 1, 3] {
        assert!(ask(1, &format!("{end}.{skip}"), "0").is_err(), "{skip}")
    }
    for (key, place, index) in [
        (1, "", "0"),
        (1, "/etc/hosts", "0"),
        (1, place, "-1"),
        (1, place, "\"0\""),
        (2, place, "0"),
        (9, place, "0"),
    ] {
        assert!(ask(key, place, index).is_err(), "{key} {place} {index}")
    }
    board.close();
    assert_eq!(ask(1, place, "0").unwrap_err(), EXPIRED);
}

#[test]
fn an_older_page_names_its_pictures_as_well() {
    let (_place, board) = board("phone-older");
    let page = |before: &str| {
        let ask = format!(r#"{{"page":true,"op":"read","key":1,"before":"{before}"}}"#);
        board.answer(ask.as_bytes()).unwrap()
    };
    let newest = page("");
    let place = parsed(&newest)["entries"].items()[0]["place"]
        .text()
        .to_owned();
    let end = place.split('.').next().unwrap();
    let older = page(&format!("{end}.2"));
    let older = parsed(&older);
    assert_eq!(older["entries"].items().len(), 1);
    assert_eq!(older["entries"].items()[0]["place"].text(), place);
}

#[test]
fn only_a_real_picture_that_is_not_too_large_goes_to_the_page() {
    let place = Place::new("phone-kinds", &["a"]);
    let file = |name: &str, bytes: &[u8]| {
        let path = place.0.join(name);
        fs::write(&path, bytes).unwrap();
        Sent::File(path)
    };
    for (bytes, kind) in [
        (PNG as &[u8], "image/png"),
        (b"\xff\xd8\xff\xc0\0\x11\x08\0\x02\0\x03", "image/jpeg"),
        (
            b"GIF89a\x02\0\x03\0\0\0\0,\0\0\0\0\x02\0\x03\0",
            "image/gif",
        ),
        (
            b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f\x04\x40\x01\0",
            "image/webp",
        ),
    ] {
        assert_eq!(opened(&file("a.txt", bytes)).unwrap().0, kind)
    }
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'/>";
    for bytes in [svg.as_bytes(), b"gizli not", b""] {
        assert_eq!(opened(&file("b.png", bytes)).unwrap_err(), OTHER)
    }
    // A small file can hold a picture that is too large for a phone.
    let dots = |wide: u32, high: u32| {
        let mut bytes = PNG.to_vec();
        bytes[16..20].copy_from_slice(&wide.to_be_bytes());
        bytes[20..24].copy_from_slice(&high.to_be_bytes());
        opened(&Sent::Data(bytes.into()))
    };
    assert!(dots(8000, 5000).is_ok() && dots(1, 40_000_000).is_ok());
    for (wide, high) in [(8001, 5000), (u32::MAX, u32::MAX), (1, 40_000_001)] {
        assert_eq!(dots(wide, high).unwrap_err(), WIDE)
    }
    assert_eq!(dots(0, 5).unwrap_err(), OTHER);
    let mut large = PNG.to_vec();
    large.resize(LARGEST as usize, 0);
    assert!(opened(&file("c.png", &large)).is_ok());
    large.push(0);
    assert_eq!(opened(&file("c.png", &large)).unwrap_err(), BIG);
    assert_eq!(opened(&Sent::Data(large.into())).unwrap_err(), BIG);
    assert_eq!(
        opened(&Sent::File(place.0.join("yok.png"))).unwrap_err(),
        LOST
    );
    // A folder, or anything else that is no file, is not opened.
    assert_eq!(opened(&Sent::File(place.0.clone())).unwrap_err(), LOST);
}

#[test]
fn a_file_that_was_changed_after_the_message_is_not_opened() {
    let place = Place::new("phone-changed", &["a"]);
    let path = place.0.join("a.png");
    fs::write(&path, PNG).unwrap();
    let sent = Sent::File(path.clone());
    let now = crate::time::now();
    // The clocks of a log and of a disk are not the same to the second.
    for at in [now + 60, now, now - 3] {
        assert!(load(&sent, Some(at)).is_ok(), "{}", now - at)
    }
    for at in [Some(now - 60), Some(0), None] {
        assert_eq!(load(&sent, at).unwrap_err(), CHANGED, "{at:?}")
    }
    // Older than any message.
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH - std::time::Duration::from_secs(9))
        .unwrap();
    assert!(load(&sent, Some(now - 60)).is_ok());
    // What the log holds itself stays as it was.
    assert!(load(&Sent::Data(PNG.into()), None).is_ok());
}

#[cfg(unix)]
#[test]
fn a_link_in_the_place_of_a_picture_is_not_followed() {
    let place = Place::new("phone-link", &["a"]);
    let (path, link) = (place.0.join("a.png"), place.0.join("b.png"));
    fs::write(&path, PNG).unwrap();
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert_eq!(opened(&Sent::File(link.clone())).unwrap_err(), LOST);
    assert!(opened(&Sent::File(path)).is_ok());
    // The row of the message says nothing about what is behind it.
    let told = row(&said("Bak", vec![Sent::File(link)], 1));
    assert!(!parsed(&told)["files"].items()[0]["size"].exists());
}

#[test]
fn files_are_named_with_their_size_and_never_with_their_path() {
    let place = Place::new("phone-files", &["a"]);
    let path = place.0.join("Rapor 2026.pdf");
    fs::write(&path, [0; 1500]).unwrap();
    let named = mention(&path.to_string_lossy());
    let text = format!("{named} dosyasını özetle, @src/a.rs ile karşılaştır. ben@/x.y");
    let told = row(&said(&text, Vec::new(), 0));
    let v = parsed(&told);
    // What the user wrote stays as it is.
    assert_eq!(v["text"].text(), text);
    let files = v["files"].items();
    assert_eq!(files.len(), 1, "{told}");
    assert_eq!(files[0]["name"].text(), "Rapor 2026.pdf");
    assert!(!files[0]["picture"].exists() && !v["place"].exists());

    // Only what lies below the folder of the user is looked at. A drive in the network that
    // no longer answers would hold up the share.
    let size = |home: &Path| {
        let file = file(false, Some(&path), size(&path, Some(home)));
        parsed(&file)["size"].number::<u64>()
    };
    assert_eq!(size(&place.0), Some(1500));
    assert_eq!(size(&place.0.join("a")), None);
    let out = place.0.join("a/../Rapor 2026.pdf");
    assert_eq!(super::size(&out, Some(&place.0.join("a"))), None);

    let missing = if cfg!(windows) {
        r"Bak: @C:\yok\olan\not.md, tamam mı?"
    } else {
        "Bak: @/yok/olan/not.md, tamam mı?"
    };
    let gone = row(&said(missing, Vec::new(), 0));
    let v = parsed(&gone);
    assert_eq!(v["files"].items()[0]["name"].text(), "not.md");
    assert!(!v["files"].items()[0]["size"].exists());
    // Nobody is asked in the network for one of another computer.
    let far = row(&said("Bak: @//sunucu/pay/a.txt", Vec::new(), 0));
    assert!(!parsed(&far)["files"].exists(), "{far}");
}

#[cfg(windows)]
#[test]
fn windows_file_mentions_accept_local_drives_but_not_network_or_device_paths() {
    for path in [r"C:\iş\a b.md", r"\\?\C:\iş\a b.md"] {
        assert_eq!(mentions(&mention(path)), [path]);
    }
    for path in [
        r"\\sunucu\pay\a.md",
        r"\\?\UNC\sunucu\pay\a.md",
        r"\\.\pipe\dosya",
        r"C:relative.md",
    ] {
        assert!(mentions(&mention(path)).is_empty(), "{path}");
    }
}

#[cfg(windows)]
#[test]
fn windows_file_mentions_match_the_same_folder_with_or_without_the_long_prefix() {
    let place = Place::new("phone-local-prefix", &["ssh-files"]);
    let long = place.0.join("ssh-files");
    let plain = PathBuf::from(crate::editors::plain(long.to_str().unwrap()));
    let name = "Rapor 2026.pdf";
    fs::write(long.join(name), b"pdf").unwrap();
    for (root, dir) in [(&plain, &long), (&long, &plain)] {
        let path = dir.join(name);
        let line = format!("Bak\n\nEkteki dosya: {}", mention(path.to_str().unwrap()));
        assert_eq!(written(&line, Some(root)), "Bak");
        assert_eq!(size(&path, Some(root)), Some(3));
        let other = root.join("other");
        assert_eq!(written(&line, Some(&other)), line);
        assert_eq!(size(&path, Some(&other)), None);
    }
}

#[test]
fn the_line_with_the_files_that_came_over_ssh_turns_into_their_names() {
    let own = system::own().unwrap().join(BROUGHT);
    let at = |name: &str| mention(&own.join("ab12").join(name).to_string_lossy());
    let (one, two) = (at("plan.md"), at("iş listesi.txt"));
    let text = |entry: &str| {
        let told = row(&said(entry, Vec::new(), 0));
        let v = parsed(&told);
        let names = v["files"].items().iter().map(|f| f["name"].text());
        (
            v["text"].text().to_owned(),
            names.collect::<Vec<_>>().join("|"),
        )
    };
    assert_eq!(
        text(&format!("Bak\n\nEkteki dosyalar: {one} {two}")),
        ("Bak".into(), "plan.md|iş listesi.txt".into())
    );
    assert_eq!(
        text(&format!("Ekteki dosya: {one}")),
        (String::new(), "plan.md".into())
    );
    // Written by the user, or with something behind it: the words stay.
    for more in [
        "Bak\n\nEkteki dosya: @/yok/a.md".to_owned(),
        format!("Bak\n\nEkteki dosya: {one} tamam"),
        "Ekteki dosya: yok".into(),
    ] {
        assert_eq!(text(&more).0, more)
    }
}

#[test]
fn a_message_of_pictures_alone_has_no_words_and_tells_of_those_that_are_gone() {
    let sent = || vec![Sent::Data(PNG.into())];
    let told = row(&said("[2 görsel]", sent(), 2));
    let v = parsed(&told);
    assert_eq!((v["text"].text(), v["lost"].number()), ("", Some(1)));
    assert_eq!(v["place"].text(), "90.0");
    let told = row(&said("[Görsel]", sent(), 1));
    assert!(!parsed(&told)["lost"].exists() && parsed(&told)["text"].text().is_empty());
    // The user can write that as well.
    let told = row(&said("[Görsel]", Vec::new(), 0));
    assert_eq!(parsed(&told)["text"].text(), "[Görsel]");
}
