//! What a program has printed, without its orders to a terminal: colours, places and titles.
//! Without their first sign they would stand between the words as "[0;91m".

const ESC: char = '\u{1b}';

pub(super) fn bare(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut signs = text.chars().peekable();
    while let Some(c) = signs.next() {
        if c != ESC {
            out.push(c);
            continue;
        }
        match signs.next_if(|c| !c.is_control()) {
            // "ESC [ 0 ; 91 m": it ends with the first letter.
            Some('[') => {
                while signs.next_if(|c| (' '..='?').contains(c)).is_some() {}
                signs.next_if(|c| ('@'..='~').contains(c));
            }
            // A title or a link: up to a bell or "ESC \". One without an end ends with its line.
            Some(']' | 'P' | '^' | '_') => {
                while signs
                    .next_if(|c| !matches!(*c, '\u{7}' | '\n' | ESC))
                    .is_some()
                {}
                match signs.peek() {
                    Some('\u{7}') => drop(signs.next()),
                    Some(&ESC) => {
                        let mut ahead = signs.clone();
                        ahead.next();
                        if ahead.next() == Some('\\') {
                            signs = ahead
                        }
                    }
                    _ => {}
                }
            }
            // "ESC ( B"
            Some(' '..='/') => {
                signs.next_if(|c| !c.is_control());
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_to_a_terminal_are_no_words() {
        for (told, words) in [
            (
                "\u{1b}[0;91mERROR: \u{1b}[1;97mNo tty detected!\nx\u{1b}[0m",
                "ERROR: No tty detected!\nx",
            ),
            ("\u{1b}[?25l\u{1b}[2J\u{1b}[1;1Hğ[1m]", "ğ[1m]"),
            ("\u{1b}]0;başlık\u{7}bir", "bir"),
            ("\u{1b}]8;;https://a.b\u{1b}\\bağ\u{1b}]8;;\u{1b}\\", "bağ"),
            ("\u{1b}]yarım\niki", "\niki"),
            ("\u{1b}(Büç\u{1b}[", "üç"),
            ("\u{1b}\nson\u{1b}", "\nson"),
        ] {
            assert_eq!(bare(told), words, "{told:?}");
        }
    }
}
