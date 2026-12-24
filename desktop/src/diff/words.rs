//! Which words of a line really changed. Removed and added lines that stand
//! next to each other are paired when they are much alike, and then compared
//! word by word.
use super::{
    letters::walk,
    lines::{ends, near},
    patch::Kind,
};
use std::ops::Range;

/// Words of a line that are compared one by one. A longer line, such as a
/// minified one, is only compared from both of its ends.
const WORDS: usize = 400;
/// Words that may differ before two lines count as different.
const EDITS: usize = 120;
/// So many pairs of lines are weighed against each other. In a larger change
/// only lines close to each other can belong together.
const PAIRS: usize = 2500;
const CLOSE: usize = 12;
/// How much alike two lines have to be, and how much of them may differ.
const ALIKE: f32 = 0.5;
const DIFFER: f32 = 0.75;
/// A line that only grew is the same line when it held at least this much.
const GREW: usize = 5;
/// Steps of all comparisons of one block, a few milliseconds of work.
pub const WORK: usize = 4_000_000;

/// The changed parts of a line, in order.
pub type Parts = Vec<Range<usize>>;

fn part_of_word(c: char) -> bool {
    // Languages without spaces are compared letter by letter.
    c == '_' || c.is_alphanumeric() && c < '\u{2e80}'
}
/// The words of a text. Every space and every sign stands alone.
pub fn split(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut word = false;
    walk(text, |at, c| {
        let more = std::mem::replace(&mut word, part_of_word(c));
        match out.last_mut() {
            Some(last) if more && word => last.end = at.end,
            _ => out.push(at),
        }
    });
    out
}

struct Line<'a> {
    text: &'a str,
    words: Vec<&'a str>,
    /// The words without the spaces, sorted, to weigh what two lines share.
    bag: Vec<&'a str>,
    weight: usize,
}
impl<'a> Line<'a> {
    fn new(text: &'a str, work: &mut usize) -> Self {
        let mut line = Self {
            text,
            words: Vec::new(),
            bag: Vec::new(),
            weight: 0,
        };
        if !spend(work, text.len()) {
            return line;
        }
        line.words = split(text).into_iter().map(|at| &text[at]).collect();
        if !line.long() {
            let ink = line.words.iter().filter(|w| !w.trim().is_empty());
            line.bag = ink.copied().collect();
            line.bag.sort_unstable();
            line.weight = line.bag.iter().map(|w| weight(w)).sum()
        }
        line
    }
    fn long(&self) -> bool {
        self.words.len() > WORDS
    }
}
/// False once the work is used up.
fn spend(work: &mut usize, steps: usize) -> bool {
    let enough = *work >= steps;
    *work = work.saturating_sub(steps);
    enough
}

/// Signs are alike in many lines that have nothing to do with each other.
fn weight(word: &str) -> usize {
    if word.contains(part_of_word) { 2 } else { 1 }
}

/// How much two lines share, from 0 to 1, wherever in them it stands.
fn like(a: &Line, b: &Line, work: &mut usize) -> f32 {
    if !spend(work, a.bag.len() + b.bag.len()) {
        return 0.;
    }
    let (mut i, mut j, mut both) = (0, 0, 0);
    while let (Some(x), Some(y)) = (a.bag.get(i), b.bag.get(j)) {
        both += if x == y { weight(x) } else { 0 };
        (i, j) = (i + usize::from(x <= y), j + usize::from(y <= x))
    }
    share(a, b, both)
}
/// The same for two lines that have words of this weight in common.
fn share(a: &Line, b: &Line, both: usize) -> f32 {
    let alike = 2. * both as f32 / (a.weight + b.weight).max(1) as f32;
    if both >= GREW && both == a.weight.min(b.weight) {
        return alike.max(ALIKE);
    }
    alike
}
/// Which old line became which new one. Their order stays.
fn pairs(old: &[Line], new: &[Line], work: &mut usize) -> Vec<(usize, usize)> {
    let many = old.len() * new.len() > PAIRS;
    let long = old.iter().chain(new).any(Line::long);
    if old.len() == new.len() && (many || long) {
        let same = |&i: &usize| old[i].long() || like(&old[i], &new[i], work) >= ALIKE;
        return (0..old.len()).filter(same).map(|i| (i, i)).collect();
    }
    if many {
        return close(old, new, work);
    }
    let wide = new.len() + 1;
    // The best that can still come from each pair of lines on.
    let mut best = vec![0f32; (old.len() + 1) * wide];
    let mut alike = vec![0f32; old.len() * wide];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            let at = i * wide + j;
            alike[at] = like(&old[i], &new[j], work);
            let skip = best[at + wide].max(best[at + 1]);
            let pair = alike[at] + best[at + wide + 1];
            best[at] = if alike[at] >= ALIKE {
                pair.max(skip)
            } else {
                skip
            }
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < old.len() && j < new.len() {
        let at = i * wide + j;
        if alike[at] >= ALIKE && best[at] == alike[at] + best[at + wide + 1] {
            out.push((i, j));
            (i, j) = (i + 1, j + 1)
        } else if best[at] == best[at + wide] {
            i += 1
        } else {
            j += 1
        }
    }
    out
}
/// The same for a change of many lines: each takes the best of the next ones.
fn close(old: &[Line], new: &[Line], work: &mut usize) -> Vec<(usize, usize)> {
    let (mut from, mut out) = (0, Vec::new());
    for (i, line) in old.iter().enumerate() {
        let mut best = (ALIKE, None);
        for (j, other) in new.iter().enumerate().skip(from).take(CLOSE) {
            let alike = like(line, other, work);
            if alike > best.0 || alike == best.0 && best.1.is_none() {
                best = (alike, Some(j))
            }
        }
        if let Some(j) = best.1 {
            out.push((i, j));
            from = j + 1
        }
    }
    out
}

/// Parts with no more than a sign or two between them are read as one.
fn add(parts: &mut Parts, text: &str, part: Range<usize>) {
    if let Some(last) = parts.last_mut() {
        let between = &text[last.end..part.start];
        if between.chars().nth(2).is_none() && !between.contains(part_of_word) {
            last.end = part.end;
            return;
        }
    }
    parts.push(part)
}
/// What differs in two lines, unless that is almost everything.
fn parts(a: &Line, b: &Line, work: &mut usize) -> Option<(Parts, Parts)> {
    let (mut old, mut new) = (Parts::new(), Parts::new());
    if a.long() || b.long() {
        let (head, tail) = ends(&a.words, &b.words);
        let size = |words: &[&str]| words.iter().map(|w| w.len()).sum::<usize>();
        let from = size(&a.words[..head]);
        let tail = size(&a.words[a.words.len() - tail..]);
        old.push(from..a.text.len() - tail);
        new.push(from..b.text.len() - tail)
    } else {
        let steps = near(&a.words, &b.words, EDITS);
        let edits = steps.as_ref().map_or(EDITS, |steps| {
            steps.iter().filter(|(kind, _)| *kind != Kind::Same).count()
        });
        spend(work, a.words.len() + b.words.len() + edits * edits);
        let (mut x, mut y, mut both) = (0, 0, 0);
        for (kind, word) in steps? {
            if kind == Kind::Removed {
                add(&mut old, a.text, x..x + word.len())
            } else if kind == Kind::Added {
                add(&mut new, b.text, y..y + word.len())
            } else if !word.trim().is_empty() {
                both += weight(word)
            }
            x += if kind == Kind::Added { 0 } else { word.len() };
            y += if kind == Kind::Removed { 0 } else { word.len() }
        }
        // They were paired by what they share anywhere. Now the order counts.
        if share(a, b, both) < ALIKE {
            return None;
        }
    }
    let ink = |text: &str| text.bytes().filter(|b| *b != b' ' && *b != b'\t').count();
    let all = ink(a.text) + ink(b.text);
    let inked = |line: &Line, parts: &Parts| -> usize {
        parts.iter().map(|part| ink(&line.text[part.clone()])).sum()
    };
    let changed = inked(a, &old) + inked(b, &new);
    old.retain(|part| !part.is_empty());
    new.retain(|part| !part.is_empty());
    (changed as f32 <= DIFFER * all as f32).then_some((old, new))
}
/// The changed parts of every old and every new line of one change. A line
/// without any is new as a whole, or too different from every other one.
pub fn changed(old: &[&str], new: &[&str], work: &mut usize) -> (Vec<Parts>, Vec<Parts>) {
    let (mut gone, mut come) = (vec![Parts::new(); old.len()], vec![Parts::new(); new.len()]);
    if old.is_empty() || new.is_empty() {
        return (gone, come);
    }
    let old: Vec<_> = old.iter().map(|text| Line::new(text, work)).collect();
    let new: Vec<_> = new.iter().map(|text| Line::new(text, work)).collect();
    for (i, j) in pairs(&old, &new, work) {
        if *work == 0 {
            break;
        }
        if let Some((a, b)) = parts(&old[i], &new[j], work) {
            (gone[i], come[j]) = (a, b)
        }
    }
    (gone, come)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The changed parts in brackets, line by line.
    fn marked(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
        let (a, b): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
        let (gone, come) = changed(&a, &b, &mut WORK.clone());
        let show = |lines: &[&str], all: &[Parts]| {
            let line = |(text, parts): (&&str, &Parts)| {
                let mut out = String::new();
                let mut at = 0;
                for part in parts {
                    out += &format!("{}[{}]", &text[at..part.start], &text[part.clone()]);
                    at = part.end
                }
                out + &text[at..]
            };
            lines.iter().zip(all).map(line).collect()
        };
        (show(&a, &gone), show(&b, &come))
    }
    fn one(old: &str, new: &str) -> (String, String) {
        let (mut a, mut b) = marked(old, new);
        (a.remove(0), b.remove(0))
    }

    #[test]
    fn a_word_is_whole_in_every_writing() {
        let words = |text: &str| -> Vec<String> {
            let words = split(text).into_iter();
            words.map(|at| text[at].to_owned()).collect()
        };
        assert_eq!(words("ağaç_1(İı)"), ["ağaç_1", "(", "İı", ")"]);
        assert_eq!(
            words("sag\u{306}lam  yol"),
            ["sag\u{306}lam", " ", " ", "yol"]
        );
        assert_eq!(words("日本 👩‍💻"), ["日", "本", " ", "👩‍💻"]);
        assert!(words("").is_empty());
    }

    #[test]
    fn whole_words_are_marked_also_with_turkish_letters() {
        assert_eq!(
            one("let kayıt = oku(yol)?;", "let kayıtlar = oku(yol)?;"),
            (
                "let [kayıt] = oku(yol)?;".into(),
                "let [kayıtlar] = oku(yol)?;".into()
            )
        );
        assert_eq!(
            one("Şube İstanbul’da açık.", "Şube İzmir’de açık."),
            (
                "Şube [İstanbul’da] açık.".into(),
                "Şube [İzmir’de] açık.".into()
            )
        );
        // The same letters written in two parts are a word as well.
        assert_eq!(
            one("sag\u{306}lam yol, eski ad", "sag\u{306}lıklı yol, eski ad"),
            (
                "[sag\u{306}lam] yol, eski ad".into(),
                "[sag\u{306}lıklı] yol, eski ad".into()
            )
        );
    }

    #[test]
    fn only_what_is_new_is_marked_in_a_line_that_grew() {
        assert_eq!(
            one("topla(a, b);", "topla(a, b, c);"),
            ("topla(a, b);".into(), "topla(a, b[, c]);".into())
        );
        assert_eq!(
            one(
                "    kaydet(dosya)",
                "    kaydet(dosya).map_err(|hata| format!(\"yazılamadı: {hata}\"))?;"
            )
            .1,
            "    kaydet(dosya)[.map_err(|hata| format!(\"yazılamadı: {hata}\"))?;]"
        );
        // Space at the start and at the end counts, it is easy to miss.
        assert_eq!(
            one("  return a", "      return a "),
            ("  return a".into(), "  [    ]return a[ ]".into())
        );
    }

    #[test]
    fn a_line_finds_its_own_among_others() {
        let old = "let a = bir(x);\nlet b = iki(y);";
        let new = "// önce bakılır\nlet a = bir(z);\nolur();\nlet b = iki(y, 2);";
        assert_eq!(
            marked(old, new),
            (
                vec!["let a = bir([x]);".into(), "let b = iki(y);".into()],
                vec![
                    "// önce bakılır".into(),
                    "let a = bir([z]);".into(),
                    "olur();".into(),
                    "let b = iki(y[, 2]);".into()
                ]
            )
        );
        // The more alike line wins, not the first one that is alike enough.
        let (old, _) = marked("case 2: return b", "case 1: return a\ncase 2: return c");
        assert_eq!(old, ["case 2: return [b]"]);
    }

    #[test]
    fn nothing_is_marked_where_almost_everything_changed() {
        for (old, new) in [
            ("b = baglan()", "with havuz() as b:"),
            ("bir iki üç", "dört beş altı"),
            ("", "yeni"),
            ("a", "b"),
            ("日本語のテキスト", "別の文章です。"),
        ] {
            let (a, b) = marked(old, new);
            assert_eq!((a.join("\n"), b.join("\n")), (old.into(), new.into()));
        }
    }

    #[test]
    fn words_that_only_stand_somewhere_in_both_lines_make_no_pair() {
        let (old, new) = ("let kayıt = bağ.bul(no)?;", "let no = no.trim();");
        assert_eq!(one(old, new), (old.into(), new.into()));
        // Two words that changed places are a change of one line.
        assert_eq!(
            one("topla(a, b);", "topla(b, a);"),
            ("topla([a, b]);".into(), "topla([b, a]);".into())
        );
    }

    #[test]
    fn a_minified_line_shows_the_place_that_changed() {
        let word = "function a(b){return b?c(\"şey\"):null}";
        let line = |middle: &str| [&word.repeat(400), middle, &word.repeat(400)].concat();
        let (old, new) = one(&line("x=eski()"), &line("x=yeni(1)"));
        let part = |text: &str| {
            let from = text.find('[').unwrap();
            text[from..=text.rfind(']').unwrap()].to_owned()
        };
        assert_eq!(
            (part(&old), part(&new)),
            ("[eski(]".into(), "[yeni(1]".into())
        );
    }

    #[test]
    fn a_large_change_costs_no_more_than_its_share() {
        // The same number of lines, and one more: both ways to pair them.
        let line = |word: &str, i: usize| format!("    \"{word}_{i}\": {i},");
        let old: Vec<_> = (0..3000).map(|i| line("eski", i)).collect();
        let new: Vec<_> = (0..3001).map(|i| line("yeni", i)).collect();
        let slices = |all: &[String]| -> Vec<String> { all.to_vec() };
        for count in [3000, 3001] {
            let (old, new) = (slices(&old), slices(&new[..count]));
            let old: Vec<&str> = old.iter().map(String::as_str).collect();
            let new: Vec<&str> = new.iter().map(String::as_str).collect();
            let mut work = WORK;
            let (gone, come) = changed(&old, &new, &mut work);
            assert!(work > 0, "a change of this size has to fit");
            assert!(gone.iter().chain(&come[..3000]).all(|p| p.len() == 1));
            // Without any work left the lines are plain, and nothing breaks.
            let (gone, come) = changed(&old, &new, &mut 5000);
            assert!(gone.last().unwrap().is_empty() && come.last().unwrap().is_empty());
        }
    }

    #[test]
    fn odd_texts_never_cut_a_letter() {
        let odd = [
            "",
            " ",
            "\t",
            "👩‍💻👩‍💻 a",
            "e\u{301}",
            "\u{301}",
            "ab\u{301}c",
            "مرحبا بالعالم",
            "\u{fdfd} x",
            "ıİiI",
            "a\u{200d}b",
        ];
        for a in odd {
            for b in odd {
                // Slicing at a wrong place would stop the test.
                let (old, new) = (
                    format!("sabit metin {a} son"),
                    format!("sabit metin {b} son"),
                );
                let _ = marked(&old, &new);
                let _ = marked(a, b);
            }
        }
    }
}
