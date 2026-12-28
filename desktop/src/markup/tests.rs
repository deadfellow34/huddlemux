use crate::{app::Doc, prose, theme::Ink};

/// The texts that are drawn of an answer that came in these pieces.
fn drawn(parts: &[&str]) -> Vec<String> {
    let mut doc = Doc::new(false, String::new());
    for part in parts {
        doc.append(part);
        // The page is drawn while the answer still comes.
        for piece in &doc.pieces {
            piece.items(&doc.raw);
        }
    }
    let pieces = doc.pieces.iter();
    let spots = pieces.flat_map(|p| prose::read(p.items(&doc.raw), Ink::new(true)));
    spots.map(|spot| spot.text().to_owned()).collect()
}
fn words(text: &str) -> String {
    let all = drawn(&[text]);
    // However the answer comes in.
    for (cut, _) in text.char_indices().skip(1) {
        let (a, b) = text.split_at(cut);
        assert_eq!(drawn(&[a, b]), all, "{a:?} {b:?}");
    }
    let letters: Vec<_> = text.char_indices().collect();
    let letters = letters
        .iter()
        .map(|(at, c)| &text[*at..at + c.len_utf8()])
        .collect::<Vec<_>>();
    assert_eq!(drawn(&letters), all, "{text:?}");
    all.join("|")
}

#[test]
fn a_tag_in_a_sentence_is_a_word_of_it() {
    assert_eq!(
        words("Vec<String> döner, <Button> ve <branch-adı> kalır, 3 < 5."),
        "Vec<String> döner, <Button> ve <branch-adı> kalır, 3 < 5."
    );
    assert_eq!(
        words("<div class=\"a\"> öğesini sil.\n\nSonra bitti."),
        "<div class=\"a\"> öğesini sil.|Sonra bitti."
    );
    assert_eq!(
        words("<Button>\nTamam\n</Button>"),
        "<Button>\nTamam\n</Button>"
    );
    // An address in such brackets stays a link, and code is as it was.
    assert_eq!(
        words("<https://ornek.dev> ve `<b>`"),
        "https://ornek.dev ve <b>"
    );
    assert_eq!(words("```\n<br>\n    <p>\n```"), "<br>\n    <p>\n");
}
#[test]
fn what_only_dresses_a_text_is_not_shown() {
    assert_eq!(words("<kbd>Ctrl</kbd>+<b>C</b> bas."), "Ctrl+C bas.");
    assert_eq!(
        words("Kalın yazı <b> ile başlar."),
        "Kalın yazı <b> ile başlar."
    );
    assert_eq!(
        words("<details>\n<summary>Adımlar</summary>\n\n1. Bir\n2. İki\n\n</details>\n\nBitti."),
        "Adımlar|Bir|İki|Bitti."
    );
    assert_eq!(words("Önce <!-- not --> sonra"), "Önce  sonra");
    assert_eq!(
        words("Önce\n\n<!-- açık kaldı\n\nsonra"),
        "Önce|<!-- açık kaldı|sonra"
    );
}
#[test]
fn a_break_in_a_cell_is_a_new_line() {
    assert_eq!(
        words("| Dosya | Ne |\n|---|---|\n| a.rs | bir<br>iki<br/>üç |\n"),
        "Dosya|Ne|a.rs|bir\niki\nüç"
    );
    assert_eq!(words("bir<br>\niki"), "bir\niki");
}
#[test]
fn lines_of_dashes_hide_nothing_between_them() {
    assert_eq!(
        words("Giriş.\n\n---\n**Özet:** hepsi geçti.\n\n- bir\n\n---\n\nSon."),
        "Giriş.|Özet: hepsi geçti.|bir|Son."
    );
    assert_eq!(words("+++\nbir\n+++"), "+++ bir +++");
}
#[test]
fn code_that_is_only_moved_in_is_code() {
    assert_eq!(
        words("Çalıştır:\n\n    git status\n      -s\n\n    git log\n\nSonra bak."),
        "Çalıştır:|git status\n  -s\n\ngit log\n|Sonra bak."
    );
    assert_eq!(
        words("- Komut:\n\n      npm test\n\n  Bitti."),
        "Komut:|npm test\n|Bitti."
    );
    assert_eq!(words("Son:\n\n    ls <dir>"), "Son:|ls <dir>\n");
    assert_eq!(
        words("> Bak:\n>\n>     ls -l\n>     pwd\n\nSon"),
        "Bak:|ls -l\npwd\n|Son"
    );
    assert_eq!(
        words("Bak:\n\n\tls -l\n\t\tpwd\n\nSon"),
        "Bak:|ls -l\n\tpwd\n|Son"
    );
    assert_eq!(
        words("1.     ls -l\n       pwd\n2. Son"),
        "ls -l\npwd\n|Son"
    );
    // A list in a list is none.
    assert_eq!(
        words("- bir\n    - iki\n\n        ek\n- üç"),
        "bir|iki|ek|üç"
    );
}

#[test]
fn code_under_a_summary_is_shown_and_copied_as_it_is() {
    let code = "let v: Vec<String> = f::<b>();\nlet w = \"<b>x</b><br>\";\n";
    let block = format!("```rust\n{code}```\n");
    let answers = [
        format!("<details>\n<summary>Kod</summary>\n{block}</details>\n\nSon"),
        format!("<details>\n<summary>Kod</summary>\n\n{block}\n</details>\n\nSon"),
        format!("<details><summary>Kod</summary>\n{block}</details>\n\nSon"),
    ];
    for answer in answers {
        assert_eq!(words(&answer), format!("Kod|{code}|Son"));
        let doc = Doc::new(false, answer);
        assert_eq!(doc.code(0), Some((Some("rust"), code)), "what is copied");
    }
    // An empty line ends a block of HTML, but not the code in it.
    assert_eq!(
        words(
            "<details>\n<summary>K</summary>\n```html\n<b>a</b>\n\n<i>b</i>\n```\n</details>\nSon"
        ),
        "K|<b>a</b>\n\n<i>b</i>\n|Son"
    );
    assert_eq!(
        words("<summary>Artık `Vec<String>` ve `<b>` ile `</b>` döner</summary>"),
        "Artık Vec<String> ve <b> ile </b> döner"
    );
    assert_eq!(
        words(
            "- <details>\n  <summary>K</summary>\n  ```\n  a<b>\n    c\n  ```\n  </details>\n- iki"
        ),
        "K|a<b>\n  c\n|iki"
    );
    // Lines that are only moved in under a tag are no code.
    assert_eq!(
        words("<details>\n    <summary>Başlık</summary>\n    İçerik\n</details>"),
        "Başlık\nİçerik"
    );
}
#[test]
fn an_answer_that_begins_with_a_line_of_dashes_keeps_its_first_part() {
    assert_eq!(
        words("---\nStatus: all tests pass\n---\nSon"),
        "Status: all tests pass|Son"
    );
    assert_eq!(
        words("---\nname: a\n\nb: c\n---\n\nSon"),
        "name: a|b: c|Son"
    );
    let many = "---\n## Başlık\nmetin\n".repeat(40);
    assert_eq!(drawn(&[&many]).concat(), "Başlıkmetin".repeat(40));
}
#[test]
fn comments_are_left_out_and_what_nothing_closes_is_shown() {
    assert_eq!(words("<!-- bir\n\niki -->\nSon"), "Son");
    assert_eq!(words("<!-- bir --> <b>Son</b> `<b>`"), "Son <b>");
    assert_eq!(words("> <!-- bir\n\niki --> üç"), "<!-- bir|iki --> üç");
    assert_eq!(
        words("a --> b\n\n<!-- bir\n<!-- iki\n\n<!-- üç"),
        "a --> b|<!-- bir\n<!-- iki|<!-- üç"
    );
}
#[test]
fn an_answer_full_of_open_tags_does_not_hold_the_window_up() {
    // 256 KB took more than half a minute when each tag was compared with all the others.
    for unit in [
        "<b> bir ",
        "<!-- a ",
        "<!-- a\n",
        "<!-- a\n\n",
        "<div>\n",
        "</p>",
        "Vec<T> ",
    ] {
        let text = unit.repeat(256 * 1024 / unit.len());
        let start = std::time::Instant::now();
        std::hint::black_box(super::whole(&text));
        assert!(
            start.elapsed().as_secs() < 5,
            "{unit:?} {:?}",
            start.elapsed()
        );
    }
}
/// What assistants write, with everything that is read in another way for iced.
const ANSWER: &str = "## Özet 🎉\n\nİki dosya değişti: `src/a.rs` ve <kbd>Ctrl</kbd>+<kbd>K</kbd> kısayolu. `Vec<T>` yerine Option<String> döner; a < b kalır.\n\n<details>\n<summary>Çıktı</summary>\n```rust\nfn a() -> Vec<u8> {\n\n    b::<String>()\n}\n```\n</details>\n\n1. Kur:\n\n   ```sh\n   npm i <paket>\n       --save\n   ```\n   - alt madde\n     - ikinci alt <b>madde</b>\n\n2. Çalıştır.\n\n| Ad | Tür |\n|---|---|\n| ğüşiöç | bir<br>iki |\n| Map<K, V> | `x<y>` |\n\n<!-- gizli\n\nnot -->\n> Alıntı <i>eğik</i>\n> sürer\n\n---\nSon söz: bitti.\n---\n\n    girintili <kod>\n\n[1]: https://ornek.dev/a\n\n";

/// The texts that are drawn of an answer that comes in pieces of `size` letters.
fn streamed(text: &str, size: usize) -> Vec<String> {
    let letters: Vec<char> = text.chars().collect();
    let parts: Vec<String> = letters.chunks(size).map(|c| c.iter().collect()).collect();
    drawn(&parts.iter().map(|part| &**part).collect::<Vec<_>>())
}
#[test]
fn a_long_answer_is_the_same_however_it_comes_in() {
    let part = |n: usize| ANSWER.replace("[1]", &format!("[{n}]"));
    let text: String = (0..4).map(part).collect();
    let all = drawn(&[&text]);
    for size in [1, 3, 17, 64, 700] {
        assert_eq!(streamed(&text, size), all, "{size}");
    }
    // A tag far away from its other end.
    let far = format!(
        "<b>bir\n\n{0}<!-- iki\n\n{0}üç</b>\n\n--> dört",
        part(1) + &part(2)
    );
    for size in [5, 64] {
        assert_eq!(streamed(&far, size), drawn(&[&far]), "{size}");
    }
}
#[test]
fn a_tag_does_not_slow_down_the_rest_of_an_answer() {
    // Each part of the answer made the window read all of it again.
    let part = "Bu bir cümledir ve biraz daha uzundur, **kalın** söz içerir.\n\n";
    let text = format!("Bir<br>iki.\n\n{}", part.repeat(256 * 1024 / part.len()));
    let start = std::time::Instant::now();
    assert_eq!(streamed(&text, 64).len(), text.matches("\n\n").count());
    assert!(start.elapsed().as_secs() < 8, "{:?}", start.elapsed());
}
#[test]
fn a_tag_of_more_than_one_line_keeps_them() {
    assert_eq!(
        words("<div><a href=\"x\"\n  id=\"y\">Bir</a></div>"),
        "<div><a href=\"x\"\nid=\"y\">Bir</a></div>"
    );
    assert_eq!(
        words("<div>\r\n  Bir\r\n</div>\r\n\r\nSon"),
        "<div>\nBir\n</div>|Son"
    );
}
#[test]
fn the_address_of_a_link_takes_no_text_away_while_it_comes() {
    assert_eq!(
        words("Bak [1] ve [^2].\n\n[1]: https://ornek.dev \"Sayfa\"\n\n[^2]: Notun metni.\n\nSon"),
        "Bak 1 ve [^2].|[^2]: Notun metni.|Son"
    );
    // Addresses in a row stay addresses, also when one of them is not used.
    assert_eq!(
        words(
            "[a] ve [2]\n\n[//]: # (gizli)\n[1]: https://bir.dev\n[2]: https://iki.dev\n[a]: src/a.rs"
        ),
        "a ve 2"
    );
    assert_eq!(words("- [a, b]: iki sözcük\n- `c`"), "[a, b]: iki sözcük|c");
    // No link leads there, so it is a word of the answer.
    assert_eq!(
        words("Kaynaklar:\n\n[1]: https://bir.dev\n[2]: https://iki.dev\n\nSon"),
        "Kaynaklar:|[1]: https://bir.dev\n[2]: https://iki.dev|Son"
    );
}
#[test]
fn a_picture_in_a_paragraph_does_not_double_the_text_around_it() {
    assert_eq!(
        words("Bak: ![ekran](a.png) böyle ![iki](b.png) oldu.\n\nSon söz."),
        "Bak: ekran| böyle iki| oldu.|Son söz."
    );
    assert_eq!(
        words("[![Derleme](a.svg)](https://bir.dev) [![Sürüm](b.svg)](https://iki.dev)\n\nSon"),
        "Derleme| Sürüm|Son"
    );
}
#[test]
fn a_table_or_a_heading_right_below_the_text_of_an_item_stands_by_itself() {
    assert_eq!(
        words("1. Adım:\n   | a | b |\n   |---|---|\n   | 1 | 2 |\n2. Son"),
        "Adım:|a|b|1|2|Son"
    );
    assert_eq!(words("- Bak\n  ## Başlık\n  son"), "Bak|Başlık|son");
    assert_eq!(
        words("> - `kod`\n>   | a |\n>   |---|\n>\n> Son"),
        "kod|a|Son"
    );
}
#[test]
fn parts_on_one_line_do_not_become_one_word() {
    assert_eq!(
        words("<details><summary>Başlık</summary>İçerik burada</details> Son"),
        "Başlık\nİçerik burada\nSon"
    );
    assert_eq!(words("<p>Bir</p><p><b>İki</b></p>"), "Bir\nİki");
    assert_eq!(words("| a |\n|---|\n| <p>x</p><p>y</p> |"), "a|x\ny");
    assert_eq!(words("<p>Bir</p><Button> iki"), "Bir\n<Button> iki");
    assert_eq!(words("H<sub>2</sub>O ve <b>x</b>y"), "H2O ve xy");
}
#[test]
fn a_pipe_in_code_takes_no_cell_of_a_table_away() {
    assert_eq!(
        words(
            "| Ayar | Ne |\n|---|---|\n| `açık|kapalı` | durum |\n| `a` | `b|c|d` |\n| ``x|y`` | z |"
        ),
        "Ayar|Ne|açık|kapalı|durum|a|b|c|d|x|y|z"
    );
    let doc = Doc::new(false, "| a | b |\n|---|---|\n| `x|y` | z |".into());
    assert_eq!(doc.table(0).unwrap()[1], ["x|y", "z"], "what goes to Excel");
}
mod random;

#[test]
fn what_stands_between_two_rulers_stays_while_the_answer_comes() {
    let long = "Bu bölümde bir cümle var ve **kalın** bir söz içeriyor.\n\n".repeat(9);
    for sign in ["---", "+++", "--- "] {
        for end in [
            "Bas: <kbd>Ctrl</kbd>\n\nSon.",
            "| a |\n|---|\n| bir<br>iki |\n\nOption<String> döner.\n\n    kod\n\nSon.",
        ] {
            let part = |n| format!("{sign}\n## Bölüm {n}\n\nMetin {n}.\n\n{long}");
            let text = format!("Giriş.\n\n{}{}{end}", part(1), part(2));
            let all = drawn(&[&text]);
            assert!(all.contains(&"Metin 1.".to_owned()) && all.contains(&"Bölüm 2".to_owned()));
            for size in [1, 3, 4, 5, 20, 90] {
                assert_eq!(streamed(&text, size), all, "{sign:?} {size}");
            }
        }
    }
    assert_eq!(
        words("---\n# Ad\nname: a\n---\n+++\nb\n+++\nSon"),
        "Ad|name: a|+++ b +++ Son"
    );
}
#[test]
fn code_over_lines_that_begin_with_a_tag_hides_nothing() {
    assert_eq!(
        words("Şöyle yaz: `<ul>\n<li>bir</li>\n</ul>` ve kaydet.\nSon cümle."),
        "Şöyle yaz: <ul> <li>bir</li> </ul> ve kaydet. Son cümle."
    );
    let all = words(
        "Tuş ` (ters tırnak).\n<details>\n<summary>Başlık</summary>\nİçerik ` burada.\n</details>",
    );
    for word in ["ters tırnak", "Başlık", "İçerik", "burada"] {
        assert!(all.contains(word), "{all}");
    }
    assert_eq!(
        words("> - Yaz: `a\n>   <p>b</p>` ve\n>   son."),
        "Yaz: a <p>b</p> ve son."
    );
}
#[test]
fn a_list_of_sources_is_shown_when_its_numbers_stood_in_code() {
    let long = "Bu bölümde bir cümle var ve **kalın** bir söz içeriyor.\n\n".repeat(20);
    let list = "Kaynaklar:\n\n[1]: https://bir.dev/a\n[2]: https://iki.dev/b\n\nSon.";
    let text = format!("Bak `args[1]` değerine.\n\n{long}{list}");
    let all = drawn(&[&text]);
    assert!(all.contains(&"[1]: https://bir.dev/a\n[2]: https://iki.dev/b".to_owned()));
    // A link that comes before them, or behind them, makes addresses of them.
    let linked = format!("Bak [1] değerine.\n\n{long}{list}");
    let after = format!("{list}\n\n{long}Bak [2] değerine.");
    let twice = format!("{list}\n\n{long}{list}\n\n{long}Bak [1](https://bir.dev) sitesine.");
    for text in [&text, &linked, &after, &twice] {
        for size in [1, 7, 40] {
            assert_eq!(streamed(text, size), drawn(&[text]), "{size}");
        }
    }
    assert!(
        !drawn(&[&linked]).concat().contains("https")
            && !drawn(&[&after]).concat().contains("https")
            && drawn(&[&twice]).concat().matches("https").count() == 4
    );
}
#[test]
fn a_picture_above_a_table_that_begins_is_there_once() {
    let picture = "Bak: ![ekran](a.png) böyle oldu.\n\n";
    let table = "a | b |\n|---|---|\n| 1 | 2 |\n\nSon.";
    let all = ["Bak: ekran", " böyle oldu.", "a", "b", "1", "2", "Son."];
    assert_eq!(drawn(&[picture, "|", &format!(" {table}")]), all);
    assert_eq!(drawn(&[&format!("{picture}|"), &format!(" {table}")]), all);
    assert_eq!(drawn(&[picture, "||", "\n\nSon."]).len(), 4);
    let hidden = ["<!-- not -->\n\n", "[a]: https://bir.dev\n\n", "\n"];
    for hidden in hidden {
        assert_eq!(
            drawn(&[picture, hidden, "Son", "."]),
            ["Bak: ekran", " böyle oldu.", "Son."]
        );
    }
}
