//! What a note may say. A title or a body can hold text that a model or a web
//! page wrote, and the system draws it outside of Ortak's own window.

/// Characters a title and a body are cut to.
pub const TITLE: usize = 80;
pub const BODY: usize = 200;
/// How much of a long text is looked at, as a multiple of its limit. A provider
/// can send megabytes of blanks.
const SCAN: usize = 20;

/// `text` as one line of at most `max` characters, without anything that is
/// invisible or reorders the rest. Empty if nothing is left.
pub fn line(text: &str, max: usize) -> String {
    let mut chars: Vec<char> = Vec::new();
    let mut rest = text.chars();
    let mut gap = false;
    for c in rest.by_ref().take(max * SCAN) {
        if c.is_whitespace() {
            gap = !chars.is_empty();
        } else if !hidden(c) {
            if std::mem::take(&mut gap) {
                chars.push(' ')
            }
            chars.push(c);
            if chars.len() > max {
                return shorten(&chars, max);
            }
        }
    }
    if rest.next().is_some() {
        return shorten(&chars, max);
    }
    chars.into_iter().collect()
}
/// The start of `chars` and a sign that more followed.
fn shorten(chars: &[char], max: usize) -> String {
    if chars.is_empty() {
        return String::new();
    }
    let mut end = chars.len().min(max.saturating_sub(1));
    // An accent stays with its letter, a joined emoji stays whole.
    while end > 0 && end < chars.len() && (joins(chars[end]) || chars[end - 1] == '\u{200d}') {
        end -= 1
    }
    // Half a word reads badly, but a very long one may be all there is.
    let space = chars.iter().take(end + 1).rposition(|c| *c == ' ');
    if let Some(space) = space.filter(|space| *space >= max / 2) {
        end = space
    }
    let kept: String = chars[..end].iter().collect();
    format!("{}…", kept.trim_end_matches([' ', '.', ',', ';', ':', '…']))
}
/// Control characters, marks and overrides of the writing direction, characters
/// without a shape, and code points that XML does not allow. The joiners stay:
/// Persian words and many emoji need them.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{61c}'
                | '\u{180e}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
                | '\u{fdd0}'..='\u{fdef}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
        )
        || c as u32 & 0xfffe == 0xfffe
}
/// Whether `c` belongs to the character before it.
fn joins(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36f}'
            | '\u{200c}'..='\u{200d}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{1f3fb}'..='\u{1f3ff}'
    )
}
/// For text between the tags of XML or of the markup that Linux desktops read.
/// Not enough for an attribute. Quotes stay as they are, because some desktops
/// would show their entities.
#[cfg_attr(target_os = "macos", allow(dead_code))] // macOS takes plain text.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_becomes_one_plain_line() {
        assert_eq!(
            line("  Sınama\r\n\tbitti.  \u{a0} Çok\u{2028}iyi \n", 80),
            "Sınama bitti. Çok iyi"
        );
        assert_eq!(line("", 80), "");
        assert_eq!(line(" \n\t ", 80), "");
        // The letters of the interface and a joined emoji survive.
        for kept in [
            "İıŞşĞğÜüÖöÇç",
            "👩\u{200d}💻 ve ❤\u{fe0f}",
            "می\u{200c}خواهم",
        ] {
            assert_eq!(line(kept, 80), kept)
        }
    }
    #[test]
    fn nothing_hidden_or_reordering_stays() {
        assert_eq!(line("a\0b\x07c\x1b[31md\u{7f}e\u{9b}f", 80), "abc[31mdef");
        assert_eq!(line("fatura\u{202e}fdp.exe\u{202c}", 80), "faturafdp.exe");
        for c in [
            '\u{ad}',
            '\u{61c}',
            '\u{200b}',
            '\u{200e}',
            '\u{200f}',
            '\u{202a}',
            '\u{202b}',
            '\u{202d}',
            '\u{2060}',
            '\u{2066}',
            '\u{2067}',
            '\u{2068}',
            '\u{2069}',
            '\u{feff}',
            '\u{fdd0}',
            '\u{fff9}',
            '\u{fffe}',
            '\u{ffff}',
            '\u{1fffe}',
            '\u{e0041}',
        ] {
            assert_eq!(line(&format!("a{c}b"), 80), "ab", "{}", c.escape_unicode())
        }
        assert_eq!(line("\u{202e}\u{200b}\0", 80), "");
    }
    #[test]
    fn a_long_text_ends_at_a_word_with_a_sign() {
        let exact = "a".repeat(80);
        assert_eq!(line(&exact, 80), exact);
        assert_eq!(line("bir iki üç dört", 15), "bir iki üç dört");
        assert_eq!(line("bir iki üç dört", 14), "bir iki üç…");
        assert_eq!(line("Sınama bitti. Sonra", 15), "Sınama bitti…");
        // The last word fits exactly.
        assert_eq!(line("bir iki üçü dörde", 12), "bir iki üçü…");
        // One word longer than the room is cut inside.
        assert_eq!(line(&"a".repeat(81), 80), "a".repeat(79) + "…");
        assert_eq!(line("ab cdefghijklmnop", 10), "ab cdefgh…");
        for (text, max) in [("ş ".repeat(500), TITLE), ("şu kelime ".repeat(90), BODY)] {
            let short = line(&text, max);
            assert!(short.chars().count() <= max, "{short}");
            assert!(short.ends_with('…') && !short.ends_with(" …"), "{short}")
        }
    }
    #[test]
    fn a_cut_keeps_letters_and_emoji_whole() {
        // "ş" written as a letter and a mark: both stay or both go.
        let text = "s\u{327}".repeat(20);
        let short = line(&text, 10);
        assert_eq!(short, "s\u{327}".repeat(4) + "…");
        let text = "👩\u{200d}💻".repeat(9);
        assert_eq!(line(&text, 6), "👩\u{200d}💻…");
        // Marks without an end have no letter to stay with.
        assert_eq!(line(&"\u{301}".repeat(500), 80), "…");
    }
    #[test]
    fn a_huge_text_costs_little() {
        // Reading stops long before the end, so what follows is not seen.
        let blank = " ".repeat(5_000_000) + "son";
        assert_eq!(line(&blank, BODY), "");
        assert_eq!(line(&format!("ilk{blank}"), BODY), "ilk…");
        assert_eq!(line(&"\u{200b}".repeat(5_000_000), BODY), "");
        assert_eq!(line(&"a".repeat(5_000_000), BODY).chars().count(), BODY)
    }
    #[test]
    fn markup_is_shown_and_not_obeyed() {
        assert_eq!(
            escape("<b>Tom & Jerry</b> &amp; Ali’nin 'işi'"),
            "&lt;b&gt;Tom &amp; Jerry&lt;/b&gt; &amp;amp; Ali’nin 'işi'"
        );
        assert_eq!(
            escape("</text><image src=\"http://a\"/>")
                .matches('<')
                .count(),
            0
        )
    }
}
