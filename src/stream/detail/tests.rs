use super::*;
use crate::json::parse;

#[test]
fn a_request_keeps_its_words_and_loses_only_misleading_characters() {
    assert_eq!(
        input("  printf 'ı\tğ'\nrm \u{202e}-rf\u{2069} x\u{200b}\r\n "),
        "printf 'ı\tğ'\nrm -rf x"
    );
    // A carriage return must not hide the start of a command.
    assert_eq!(input("rm -rf ~\recho tamam"), "rm -rf ~echo tamam");
    assert_eq!(input("\u{1b}[8mgizli\u{1b}[0m"), "[8mgizli[0m");
}

#[test]
fn a_long_request_is_cut_at_the_end_with_a_mark() {
    let long = input(&format!("cat <<'SON'\n{}", "ş".repeat(INPUT)));
    assert!(long.len() <= INPUT, "{}", long.len());
    assert!(long.starts_with("cat <<'SON'\nş") && long.ends_with("ş\n… Devamı kısaltıldı."));
    let exact = "a".repeat(INPUT);
    assert_eq!(input(&exact), exact);
}

#[test]
fn an_output_keeps_the_end_and_says_so() {
    let text = (0..4000)
        .map(|n| format!("satır {n}\n"))
        .collect::<String>();
    let out = output(&text);
    assert!(out.len() <= OUTPUT, "{}", out.len());
    // It starts with a whole line after the mark.
    let mut lines = out.lines();
    assert_eq!(lines.next(), Some("… Önceki çıktı kısaltıldı."));
    assert!(lines.next().is_some_and(|l| l.starts_with("satır ")));
    assert!(out.ends_with("satır 3999"));
    // One endless line has no better place to start.
    let line = output(&"ğ".repeat(OUTPUT));
    assert!(line.len() <= OUTPUT && line.ends_with('ğ'));
    assert!(line.starts_with("… Önceki çıktı kısaltıldı.\nğ"));
    assert_eq!(output("kısa\n\n"), "kısa");
}

#[test]
fn terminal_sequences_and_line_rewrites_leave_readable_text() {
    for (raw, clean) in [
        ("\u{1b}[1;32mgeçti\u{1b}[0m 3\n", "geçti 3"),
        ("%50\r%100\nbitti", "%100\nbitti"),
        ("bir\r\niki\r\r\nüç\r", "bir\niki\nüç"),
        ("eski\r\u{1b}[Kyeni", "yeni"),
        (
            "\u{1b}]8;;https://ornek.dev\u{1b}\\bağ\u{1b}]8;;\u{7}",
            "bağ",
        ),
        ("\u{1b}(Ba\u{1b}7b\u{9b}c", "abc"),
        ("a\u{202e}b\u{0}c\td", "abc\td"),
        // An escape that never ends must not swallow the lines after it.
        ("\u{1b}]0;başlık\nsonraki", "\nsonraki"),
        ("\u{1b}[31\nkırmızı", "\nkırmızı"),
        ("\u{1b}é", "é"),
    ] {
        assert_eq!(output(raw), clean, "{raw:?}");
    }
}

#[test]
fn pieces_give_the_same_text_as_the_whole() {
    let whole = "\u{1b}[32mDerleniyor\u{1b}[0m\r\n%10\r%100\r\nış\u{1b}]0;x\u{1b}\\ık\n";
    let mut tail = Tail::default();
    for c in whole.chars() {
        tail.push(&c.to_string());
    }
    assert_eq!(tail.text(), output(whole));
    assert_eq!(tail.text(), "Derleniyor\n%100\nışık");
}

#[test]
fn an_endless_stream_never_grows() {
    let mut tail = Tail::default();
    for n in 0..60_000 {
        tail.push(&format!("{n} İğne iplik\n"));
    }
    tail.push(&"x".repeat(3 * 1024 * 1024));
    tail.push("\nson");
    assert!(
        tail.text.capacity() <= 8 * OUTPUT,
        "{}",
        tail.text.capacity()
    );
    let text = tail.text();
    assert!(text.len() <= OUTPUT && text.ends_with("x\nson"));
}

#[test]
fn arguments_are_written_only_as_far_as_they_are_shown() {
    let v = parse(br#"{"url":"https://a.b","n":1,"t":[true,null],"s":"\"\u0131\n"}"#).unwrap();
    assert_eq!(
        json(&v),
        r#"{"url":"https://a.b","n":1,"t":[true,null],"s":"\"ı\n"}"#
    );
    let big = format!(
        r#"{{"a":"{}","b":[{}1]}}"#,
        "x".repeat(900_000),
        "1,".repeat(9000)
    );
    let mut text = String::new();
    write(&parse(big.as_bytes()).unwrap(), &mut text);
    assert!(text.len() < 2 * INPUT, "{}", text.len());
    let shown = call("depo", "ara", &parse(big.as_bytes()).unwrap());
    assert!(shown.len() <= INPUT && shown.starts_with("depo · ara\n{\"a\":\"xxx"));
    assert!(shown.ends_with("… Devamı kısaltıldı."));
    assert_eq!(call("", "ListMcp\nx", &parse(b"{}").unwrap()), "ListMcp x");
    // Wherever a wide character falls, a shortened value says so.
    for pad in 0..4 {
        let text = format!("{}{}", "x".repeat(pad), "😀".repeat(INPUT));
        assert!(json(&Value::String(text.into())).ends_with("kısaltıldı."));
    }
}

#[test]
fn content_blocks_become_lines() {
    let v = parse(
        r#"[{"type":"text","text":"Bir"},{"type":"image","data":"AAAA"},
        {"type":"content","content":{"type":"text","text":"İki\n"}},
        {"type":"resource","resource":{"uri":"file:///x","text":"Üç"}},
        {"type":"resource_link","uri":"file:///y","name":"y"},
        {"type":"text_result","title":"Başlık","url":"https://a.b","snippet":"-"},
        {"tool_use_id":"s","content":[{"title":"İç","url":"https://c.d"}]},
        "Düz metin",{"type":"diff","path":"x","newText":"y"},7]"#
            .as_bytes(),
    )
    .unwrap();
    let mut tail = Tail::default();
    tail.blocks(v.items());
    assert_eq!(
        tail.text(),
        "Bir\n[Görsel]\nİki\nÜç\nfile:///y\nBaşlık\nhttps://a.b\nİç\nhttps://c.d\nDüz metin"
    );
}
