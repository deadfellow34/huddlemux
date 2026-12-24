//! Finding things by what a person types.
/// Lower case and without the marks of Turkish letters, so that "caba" finds
/// "Çaba" and "ISIK" finds "ışık".
pub fn letters(c: char) -> impl Iterator<Item = char> {
    // macOS writes the marks in the names of files after their letters.
    let apart = |c: &char| ('\u{300}'..='\u{36f}').contains(c);
    let base = |c| match c {
        'ç' => 'c',
        'ğ' => 'g',
        'ı' | 'î' => 'i',
        'ö' => 'o',
        'ş' => 's',
        'ü' | 'û' => 'u',
        'â' => 'a',
        other => other,
    };
    c.to_lowercase().filter(move |c| !apart(c)).map(base)
}
pub fn plain(text: &str) -> String {
    text.chars().flat_map(letters).collect()
}
fn words(plain: &str) -> impl Iterator<Item = &str> {
    plain
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

/// Words beyond this many add nothing to a search.
const WORDS: usize = 8;
/// A shorter word with a slip in it could be any word.
const SLIP: usize = 4;

/// How well one typed word fits one word of a name.
fn fits(typed: &str, word: &str) -> f32 {
    if typed == word {
        1.
    } else if word.starts_with(typed) {
        0.7 + 0.2 * typed.len() as f32 / word.len() as f32
    } else if typed.chars().count() > 1 && word.contains(typed) {
        0.3
    } else {
        0.
    }
}
/// The words differ by one letter that is wrong, missing, added or swapped
/// with its neighbour. What follows in the longer word is not typed yet.
fn slipped(typed: &str, word: &str) -> bool {
    let a: Vec<char> = typed.chars().collect();
    let b: Vec<char> = word.chars().collect();
    if a.len() < SLIP || b.len() + 1 < a.len() || a[0] != b[0] {
        return false;
    }
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let rest = |i: usize, j: usize| {
        b.get(j..)
            .is_some_and(|b| b.starts_with(&a[i.min(a.len())..]))
    };
    let swapped = same + 1 < a.len()
        && b.len() > same + 1
        && a[same] == b[same + 1]
        && a[same + 1] == b[same]
        && rest(same + 2, same + 2);
    swapped || rest(same + 1, same + 1) || rest(same + 1, same) || rest(same, same + 1)
}

/// What was typed, taken apart once for a whole list.
pub struct Query {
    whole: String,
    words: Vec<String>,
}
impl Query {
    pub fn new(typed: &str) -> Self {
        let whole = plain(typed.trim());
        let words = words(&whole).take(WORDS).map(str::to_owned).collect();
        Self { whole, words }
    }
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
    pub fn letters(&self) -> usize {
        self.words.iter().map(|w| w.chars().count()).sum()
    }
    /// How well a thing fits by its names. Each has a weight and has gone
    /// through `plain`. Every typed word must be in one of them.
    pub fn score(&self, names: &[(&str, f32)]) -> Option<f32> {
        self.rate(names, fits)
    }
    /// The same for a list in which nothing was found: a slip of the finger
    /// counts too.
    pub fn guess(&self, names: &[(&str, f32)]) -> Option<f32> {
        self.rate(names, |typed, word| {
            let slip = if slipped(typed, word) { 0.45 } else { 0. };
            fits(typed, word).max(slip)
        })
    }
    fn rate(&self, names: &[(&str, f32)], fits: impl Fn(&str, &str) -> f32) -> Option<f32> {
        let mut sum = 0.;
        for typed in &self.words {
            let of = |&(name, weight): &(&str, f32)| {
                let best = words(name).map(|w| fits(typed, w)).fold(0., f32::max);
                best * weight
            };
            let best = names.iter().map(of).fold(0., f32::max);
            if best == 0. {
                return None;
            }
            sum += best
        }
        // Words that stand together in this order were meant as one name.
        let extra = |&(name, weight): &(&str, f32)| {
            let near = if name == self.whole {
                0.5
            } else if name.starts_with(&self.whole) {
                0.2
            } else if self.words.len() > 1 && name.contains(&self.whole) {
                0.1
            } else {
                0.
            };
            near * weight
        };
        let extra = names.iter().map(extra).fold(0., f32::max);
        Some(sum / self.words.len().max(1) as f32 + extra)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_without_turkish_letters_finds_them() {
        assert_eq!(plain("Çaba düzeyi"), "caba duzeyi");
        assert_eq!(plain("IŞIK İĞNE Ölçü"), plain("isik igne olcu"));
        assert_eq!(plain("kâğıt"), "kagit");
        assert_eq!(plain("src/App.rs"), "src/app.rs");
    }

    /// The names that fit, best first.
    fn found<'a>(typed: &str, names: &[&'a str]) -> Vec<&'a str> {
        let query = Query::new(typed);
        let rate = |n: &&'a str| Some((query.score(&[(&plain(n), 1.)])?, *n));
        let mut hits: Vec<_> = names.iter().filter_map(rate).collect();
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        hits.into_iter().map(|(_, n)| n).collect()
    }

    #[test]
    fn the_start_of_a_name_comes_before_its_middle() {
        let names = ["Alt ajanlar", "Ayarlar", "Tema", "Uzak ayar", "Sayar"];
        assert_eq!(found("ayar", &names), ["Ayarlar", "Uzak ayar", "Sayar"]);
        assert_eq!(found("Ayarlar", &names), ["Ayarlar"]);
        // One letter says too little about the middle of a word.
        assert_eq!(found("a", &names).len(), 3);
        assert!(found("ayar tema", &names).is_empty());
    }

    #[test]
    fn words_that_stand_together_win() {
        let names = [
            "Kargo rapor takip",
            "Takip kargo",
            "Yeni kargo takip hatası",
        ];
        assert_eq!(found("kargo takip", &names)[0], "Yeni kargo takip hatası");
        assert_eq!(found("kargo takip", &names).len(), 3);
    }

    #[test]
    fn a_slip_is_only_a_guess() {
        let query = |typed: &str, name: &str| {
            let (query, name) = (Query::new(typed), plain(name));
            let names = [(name.as_str(), 1.)];
            (query.score(&names).is_some(), query.guess(&names).is_some())
        };
        for typed in ["ayralar", "ayarlr", "ayyarlar", "ayaklar", "ayral"] {
            assert_eq!(query(typed, "Ayarlar"), (false, true), "{typed}");
        }
        for typed in ["ayr", "bayarlar", "ayrklar", "tema"] {
            assert_eq!(query(typed, "Ayarlar"), (false, false), "{typed}");
        }
        assert_eq!(query("ayar", "Ayarlar"), (true, true));
        // Letters outside ASCII are one letter each.
        assert_eq!(query("日本誤学", "日本語学"), (false, true));
    }

    #[test]
    fn a_name_with_less_weight_counts_less() {
        let query = Query::new("ortak");
        let title = query.score(&[("ortak surum", 1.), ("web", 0.4)]);
        let place = query.score(&[("web sitesi", 1.), ("ortak", 0.4)]);
        assert!(title > place && place.is_some());
    }
}
