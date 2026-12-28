//! What a shell makes of `{rm,-rf,x}`: three words. A deny rule has to know them. For an allow
//! rule nobody writes them out: such a line is asked about.
use super::room::Room;
use std::ops::Range;

/// So many braces within each other are looked at.
const DEEP: usize = 64;
/// So many numbers of a row are looked at, one half at each end.
const ROW: u64 = 2000;
/// The braces and commas outside of quotes and their places, with `$` in place of the brace of a
/// variable.
pub(super) type Marks = Vec<(usize, char)>;

/// `{a,b}` in a word, with the places of its commas. Without any it is `{a..c}`.
struct Group {
    open: usize,
    close: usize,
    commas: Vec<usize>,
}
/// The words that a word stands for. None when it stands for itself. When there is no room for
/// more, the first ones stay: they say what runs.
pub(super) fn words(
    word: &str,
    marks: &[(usize, char)],
    sure: bool,
    room: &mut Room,
) -> Option<Vec<String>> {
    let groups = groups(word, marks);
    (!groups.is_empty()).then(|| {
        let mut spread = Spread { word, sure, room };
        let all = spread.part(&groups, 0..word.len(), DEEP);
        all.into_iter().filter(|word| !word.is_empty()).collect()
    })
}
fn groups(word: &str, marks: &[(usize, char)]) -> Vec<Group> {
    let mut open: Vec<(usize, char, Vec<usize>)> = Vec::new();
    let mut all = Vec::new();
    let mut last = '}';
    for &(at, sign) in marks {
        match sign {
            ',' => {
                if let Some((.., commas)) = open.last_mut() {
                    commas.push(at)
                }
            }
            '}' => {
                let Some((from, '{', commas)) = open.pop() else {
                    last = sign;
                    continue;
                };
                // A row has no other braces in it.
                let row = || last == '{' && Row::of(&word[from + 1..at]).is_some();
                if !commas.is_empty() || row() {
                    all.push(Group {
                        open: from,
                        close: at,
                        commas,
                    })
                }
            }
            _ => open.push((at, sign, Vec::new())),
        }
        last = sign
    }
    all.sort_by_key(|group| group.open);
    all
}
/// `a..c`, `1..9` and `1..9..2`.
struct Row {
    from: i64,
    to: i64,
    step: u64,
    letters: bool,
}
impl Row {
    fn of(text: &str) -> Option<Self> {
        let (first, rest) = text.split_once("..")?;
        let (last, step) = rest.split_once("..").unwrap_or((rest, "1"));
        let step = step.parse::<i64>().ok()?.unsigned_abs().max(1);
        let letter = |text: &str| match text.as_bytes() {
            [c] if c.is_ascii_alphabetic() => Some(i64::from(*c)),
            _ => None,
        };
        let (from, to, letters) = match (letter(first), letter(last)) {
            (Some(from), Some(to)) => (from, to, true),
            _ => (first.parse().ok()?, last.parse().ok()?, false),
        };
        Some(Self {
            from,
            to,
            step,
            letters,
        })
    }
    fn word(&self, n: u64) -> String {
        // Not farther than the other end.
        let far = (n * self.step) as i64;
        let at = match self.from <= self.to {
            true => self.from.wrapping_add(far),
            false => self.from.wrapping_sub(far),
        };
        match u8::try_from(at) {
            Ok(c) if self.letters => char::from(c).to_string(),
            _ => at.to_string(),
        }
    }
    fn words(&self, room: &mut Room) -> Vec<String> {
        let last = self.from.abs_diff(self.to) / self.step;
        let all: Vec<_> = match last < ROW {
            true => (0..=last).collect(),
            false => {
                room.numbers = true;
                (0..ROW / 2).chain(last - (ROW / 2 - 1)..=last).collect()
            }
        };
        all.into_iter().map(|n| self.word(n)).collect()
    }
}
struct Spread<'a> {
    word: &'a str,
    sure: bool,
    room: &'a mut Room,
}
impl Spread<'_> {
    fn part(&mut self, groups: &[Group], part: Range<usize>, deep: usize) -> Vec<String> {
        let (word, sure) = (self.word, self.sure);
        let mut all = vec![String::new()];
        let mut at = part.start;
        while !all.is_empty() {
            let next = groups.partition_point(|group| group.open < at);
            let Some(group) = groups.get(next).filter(|group| group.close < part.end) else {
                break;
            };
            if deep == 0 {
                self.room.lost(sure);
                break;
            }
            let items = self.items(group, &groups[next + 1..], deep - 1);
            let before = &word[at..group.open];
            let each = all
                .iter()
                .flat_map(|all| items.iter().map(move |item| (all, item)));
            let each = each.map(|(all, item)| [all, before, item].concat());
            all = each
                .take_while(|one| self.room.take(one.len() + 1, sure))
                .collect();
            at = group.close + 1
        }
        let rest = &word[at..part.end];
        for one in &mut all {
            if !self.room.take(rest.len(), sure) {
                break;
            }
            one.push_str(rest)
        }
        all
    }
    fn items(&mut self, group: &Group, own: &[Group], deep: usize) -> Vec<String> {
        let mut from = group.open + 1;
        if group.commas.is_empty() {
            let row = Row::of(&self.word[from..group.close]);
            return row.map(|row| row.words(self.room)).unwrap_or_default();
        }
        let mut all = Vec::new();
        for &to in group.commas.iter().chain([&group.close]) {
            all.extend(self.part(own, from..to, deep));
            from = to + 1
        }
        all
    }
}

#[cfg(test)]
mod tests {
    /// Every brace and comma counts, as outside of quotes.
    fn words(word: &str) -> String {
        let marks = word.char_indices().filter(|(_, c)| "{},".contains(*c));
        let marks: Vec<_> = marks.collect();
        let mut room = super::Room::new(word.len());
        super::words(word, &marks, true, &mut room).map_or("-".into(), |all| all.join(" "))
    }

    #[test]
    fn a_word_with_braces_stands_for_the_words_that_bash_makes_of_it() {
        for (word, wanted) in [
            ("{a,b,c}", "a b c"),
            ("-{r,f}x", "-rx -fx"),
            ("{a,b}{1,2}", "a1 a2 b1 b2"),
            ("{a,{b,c}d}", "a bd cd"),
            ("a{,b}", "a ab"),
            ("{,}", ""),
            ("{{a,b}}", "{a} {b}"),
            ("{a,b}}", "a} b}"),
            ("{a,{b,c}", "{a,b {a,c"),
            ("{a..e}", "a b c d e"),
            ("{c..a}", "c b a"),
            ("x{1..7..3}", "x1 x4 x7"),
            ("{2..-1}", "2 1 0 -1"),
            ("{a}", "-"),
            ("{}", "-"),
            ("a,b", "-"),
            ("{a,b", "-"),
            ("{a..}", "-"),
            ("{a..bc}", "-"),
        ] {
            assert_eq!(words(word), wanted, "{word}");
        }
    }
    #[test]
    fn a_word_that_stands_for_very_many_keeps_the_first_ones() {
        let start = std::time::Instant::now();
        for word in [
            "{a,b}".repeat(30_000),
            "{0..9223372036854775807}".repeat(9),
            "{-9223372036854775808..9223372036854775807..9223372036854775807}".into(),
            "{-9223372036854775808..9223372036854775807}".into(),
            "{a,".repeat(30_000) + &"}".repeat(30_000),
            format!("{{rm,-rf{}}}", ",x".repeat(100_000)),
            format!("{{rm,{}}}", "x".repeat(100_000)),
        ] {
            let all = words(&word);
            assert!(all.len() < 1_000_000, "{}", all.len());
            assert!(!word.starts_with("{rm") || all.starts_with("rm "));
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
}
