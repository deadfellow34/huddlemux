//! Texts put together at random from what assistants write, cut at random places. In pieces
//! the same words have to be drawn as in one piece, and none may stand there twice.
use super::*;

struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}
/// "@" becomes a word that has to be drawn. What is not drawn, such as an address, has none.
#[rustfmt::skip]
const PARTS: &[&str] = &[
    "Söz @ğ ve @.\n\n", "Söz @\n", "\n", "\n\n", "\n\n", "\n\n", "- madde @\n", "  - alt @\n",
    "    - derin @\n", "1. bir @\n", "2. iki @\n", "   devam @\n", "    girintili @\n",
    "\n    kod @ <b>\n", "\n\tsekme @\n", "- [ ] iş @\n", "- [x] <b>oldu</b> @\n", "> alıntı @\n",
    "> - içte @\n", "\n#", "\n#@ ", ">\n", ">     kod @\n", "## Başlık @\n", "Alt başlık @\n===\n", "a @  \nb @\n",
    "```rust\nlet a: Vec<@> = b::<b>();\n\n    <br> @\n```\n", "```\n", "~~~\n", "`", "``",
    "  ```sh\n  a @ <x>\n  ```\n", "`kod @` ", "`args[1]` @ ", "`<b>` @ ", "`<ul>\n<li>@</li>\n</ul>` ",
    "| a @ | b @ |\n|---|---|\n| c @ | d @ |\n", "| e @ | `f|@` |\n", "| <br>h @ | i<br>@ |\n",
    "| x @ | y | @ |\n", "|", "| k @", "<details>\n", "<summary>Baş @</summary>\n", "</details>\n",
    "<details><summary>@</summary>\n\n", "</details>\n\n", "<details>\n<summary>@</summary>\n```\n<i>@</i>\n",
    "<b>kalın @", "</b> son @", "<kbd>@</kbd>", "<div>\n", "</div>\n", "<p>@</p>", "bir<br>@", "<br/>\n",
    "<!-- not -->", "<pre>\n", "<pre>\na @\nb @\n</pre>\n", "</pre>\n", "<!-- bir\n\niki -->\n", "<!-- açık @", " --> ", "Option<@> ", "a < b @ ", "<", "<!",
    "**ka @**", "*", "_e @_ ", "---\n", "---\n", "---\n## Bölüm @\n\n", "+++\n", "+++\n@: bir\n", "***\n",
    "--- \n", "---\nanahtar: @\n---\n", "[1]: https://bir.dev/a\n", "[2]: https://iki.dev\n",
    "[1]: https://bir.dev/a\n[2]: https://iki.dev\n[3]: https://uc.dev\n", "[a]: src/a.rs\n",
    "Bak [1] ve [a] @\n", "[bağ @](https://x.dev) ", "[iki @][2] ", "[1]", "[^1]: Not @ dur\n",
    "![ekran @](a.png) ", "Bak: ![ekran @](a.png) böyle @ oldu.\n\n", "[![@](b.svg)](https://x.dev) ",
    "![", "[yarım @", "🎉 @ ", "👩‍👩‍👧 @ ", "İı @ ", "\\", "C:\\proje\\.a @ ", "<https://ornek.dev/a>\n",
    "&lt;@&gt; ", "$x$ @ ", " ", "  ",
    "Uzun bir cümle @ biraz yer tutar, **kalın** söz ve `kod` içerir, sonra biter @.\n\n",
];
fn text(random: &mut Random) -> String {
    let (mut text, mut n) = (String::new(), 0);
    // Half of them are blocks with an empty line between them, as in an answer.
    let blocks = random.below(2) == 0;
    for _ in 0..2 + random.below(14) {
        for part in PARTS[random.below(PARTS.len())].split_inclusive('@') {
            text += part.trim_end_matches('@');
            if part.ends_with('@') {
                n += 1;
                text += &format!("w{n}w")
            }
        }
        if blocks {
            text += "\n\n"
        }
    }
    match random.below(8) {
        0 => text.replace('\n', "\r\n"),
        _ => text,
    }
}
fn cut(text: &str, random: &mut Random) -> Vec<String> {
    let most = [1, 4, 12, 40, 200][random.below(5)];
    let (mut all, mut from) = (Vec::new(), 0);
    while from < text.len() {
        let to = text.ceil_char_boundary(from + 1 + random.below(most));
        all.push(text[from..to].to_owned());
        from = to
    }
    all
}
fn page(parts: &[String]) -> Vec<String> {
    let mut doc = Doc::new(false, String::new());
    for part in parts {
        doc.append(part);
        for piece in &doc.pieces {
            piece.items(&doc.raw);
        }
    }
    let texts = doc.pieces.iter();
    let texts = texts.flat_map(|p| prose::read(p.items(&doc.raw), Ink::new(true)));
    texts.map(|spot| spot.text().to_owned()).collect()
}
/// "w12w", also with a letter right before or behind it.
fn numbered(line: &str) -> Vec<String> {
    let parts: Vec<_> = line.split('w').collect();
    let number = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let inner = parts.get(1..parts.len() - 1).unwrap_or_default();
    let numbers = inner.iter().filter(|part| number(part));
    numbers.map(|n| format!("w{n}w")).collect()
}
/// What is wrong with the words that are drawn of a text in these parts.
fn wrong(parts: &[String]) -> Option<String> {
    let (whole, pieces) = (page(&[parts.concat()]), page(parts));
    let words = |page: &[String]| {
        page.iter()
            .flat_map(|text| numbered(text))
            .collect::<Vec<_>>()
    };
    let came = words(&pieces);
    let twice = |(n, word): (usize, &String)| came[..n].contains(word);
    let right = came == words(&whole) && !came.iter().enumerate().any(twice);
    (!right).then(|| format!("in pieces {pieces:?}\n   in one    {whole:?}"))
}
/// The same error with as few parts as possible.
fn smallest(mut parts: Vec<String>) -> Vec<String> {
    let bad = |parts: &[String]| !parts.is_empty() && wrong(parts).is_some();
    while let Some(less) = (0..parts.len()).find_map(|n| {
        let mut less = parts.clone();
        less.remove(n);
        bad(&less).then_some(less)
    }) {
        parts = less
    }
    parts
}
#[test]
fn random_texts_have_the_same_words_in_pieces() {
    // With these a text between two lines of dashes was lost, and one with a picture doubled.
    for seed in [15u64, 19, 33, 47] {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..200 {
            let parts = cut(&text(&mut random), &mut random);
            if wrong(&parts).is_some() {
                let parts = smallest(parts);
                panic!("{parts:?}\n   {}", wrong(&parts).unwrap_or_default());
            }
        }
    }
}
