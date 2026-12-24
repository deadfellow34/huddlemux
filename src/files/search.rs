//! Ranks project files for the text typed after "@". This runs on every key
//! press, so no path costs an allocation and highlights are worked out only
//! for the rows that are returned. 50,000 paths take 2 to 4 ms in a release
//! build on an Apple M4 and up to 11 ms if every one has Turkish letters.
use super::Files;
use std::ops::Range;

/// A found path and the bytes in it that matched, for highlighting. The ranges
/// are in order, do not touch each other and never split a character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match<'a> {
    pub path: &'a str,
    pub ranges: Vec<Range<usize>>,
}

/// How a path matched, best first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// The whole name of a file.
    Name,
    /// The name up to a dot, or of a folder: "view" for "view.rs",
    /// "view.test.ts" and "view/".
    Stem,
    Prefix,
    /// The beginning of a later word: "view" for "turn_view.rs".
    Word,
    /// The beginnings of several words: "tv" or "tuvi" for "turn_view.rs".
    Initials,
    InName,
    InPath,
    /// All letters in order with others in between.
    LooseName,
    LoosePath,
}
impl Class {
    /// The smallest sort key of this class.
    fn key(self) -> u64 {
        (self as u64) << 60
    }
}

/// Low bits of a sort key, the place in the list. It keeps equal matches in
/// order and leads back to the path.
const INDEX: u32 = 28;

/// The best `limit` paths for what was typed after "@". Case and the marks on
/// letters make no difference: "odeme" finds "Ödeme.rs", "ŞABLON" finds
/// "sablon.html", and "I", "ı", "İ" and "i" are one letter. Equal matches are
/// ordered by length, then depth, then their place in the list. A file comes
/// before the folder of the same name beside it, unless the query is a path:
/// then the folder comes before all it holds. An empty query returns the
/// shallowest entries, hidden ones after the others.
pub fn search<'a>(files: &'a Files, query: &str, limit: usize) -> Vec<Match<'a>> {
    let query = Query::new(query);
    let mut buffers = Buffers::default();
    let mut best = Best::new(limit);
    for (i, path) in files.paths.iter().take(1 << INDEX).enumerate() {
        let key = if query.wide.tight.is_empty() {
            Some(shallow(path))
        } else {
            buffers.rank(path, &query, best.worst)
        };
        if let Some(key) = key {
            best.add(key | i as u64);
        }
    }
    best.trim();
    best.keys.sort_unstable();
    (best.keys.iter())
        .map(|key| {
            let path = files.paths[(key & ((1 << INDEX) - 1)) as usize].as_str();
            let ranges = buffers.ranges(path, &query);
            Match { path, ranges }
        })
        .collect()
}

/// Sort key for an empty query.
fn shallow(path: &str) -> u64 {
    let depth = path.trim_end_matches('/').matches('/').count() as u64;
    let hidden = path.starts_with('.') || path.contains("/.");
    depth << (INDEX + 1) | u64::from(hidden) << INDEX
}

/// The smallest sort keys so far.
struct Best {
    keys: Vec<u64>,
    limit: usize,
    /// Only smaller keys are still of use. Most paths of a large project are
    /// done with a look at this.
    worst: u64,
}
impl Best {
    fn new(limit: usize) -> Self {
        let (keys, worst) = (Vec::new(), u64::MAX);
        Self { keys, limit, worst }
    }

    fn add(&mut self, key: u64) {
        if key < self.worst {
            self.keys.push(key);
            if self.keys.len() / 4 >= self.limit.max(128) {
                self.trim();
            }
        }
    }

    fn trim(&mut self) {
        if self.keys.len() > self.limit {
            self.worst = *self.keys.select_nth_unstable(self.limit).1;
            self.keys.truncate(self.limit);
        }
    }
}

/// What was typed, folded like the paths it is compared with.
struct Query {
    wide: Terms<char>,
    /// Missing when it has letters that no ASCII path contains.
    ascii: Option<Terms<u8>>,
}
struct Terms<T> {
    full: Vec<T>,
    /// Without blanks, for matches with gaps: "turn view" finds "turn_view".
    tight: Vec<T>,
}
impl Query {
    fn new(text: &str) -> Self {
        let mut text = text.trim();
        while let Some(rest) = text.strip_prefix("./") {
            text = rest;
        }
        let separator = |c| if cfg!(windows) && c == '\\' { '/' } else { c };
        let full: Vec<char> = text
            .chars()
            .filter(|c| !mark(*c))
            .map(|c| base(separator(c)))
            .collect();
        let tight: Vec<char> = (full.iter().copied())
            .filter(|c| !c.is_whitespace())
            .collect();
        let bytes = |text: &[char]| text.iter().map(|c| *c as u8).collect();
        Self {
            ascii: full.iter().all(char::is_ascii).then(|| Terms {
                full: bytes(&full),
                tight: bytes(&tight),
            }),
            wide: Terms { full, tight },
        }
    }
}

/// Combining marks. Some systems store "ö" as "o" followed by one.
fn mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}')
}

/// A letter without its case and marks.
fn base(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    // "İ" becomes "i" and a mark here, the first one is the letter.
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        _ => c,
    }
}

/// One letter of a path. The rules run on bytes for ASCII paths, which are most
/// of them and need no decoding, and on characters for the others.
trait Letter: Copy + Eq {
    const SLASH: Self;
    const DOT: Self;
    fn low(self) -> Self;
    fn word(self) -> bool;
    fn upper(self) -> bool;
}
impl Letter for u8 {
    const SLASH: Self = b'/';
    const DOT: Self = b'.';
    fn low(self) -> Self {
        self.to_ascii_lowercase()
    }
    fn word(self) -> bool {
        self.is_ascii_alphanumeric()
    }
    fn upper(self) -> bool {
        self.is_ascii_uppercase()
    }
}
impl Letter for char {
    const SLASH: Self = '/';
    const DOT: Self = '.';
    fn low(self) -> Self {
        // Decoding has done it.
        self
    }
    fn word(self) -> bool {
        self.is_alphanumeric()
    }
    fn upper(self) -> bool {
        self.is_uppercase()
    }
}

/// Reused for every path.
#[derive(Default)]
struct Buffers {
    bytes: Vec<u8>,
    raw: Vec<char>,
    low: Vec<char>,
}
impl Buffers {
    /// The sort key of a path that matches better than `worst`.
    fn rank(&mut self, path: &str, query: &Query, worst: u64) -> Option<u64> {
        if path.is_ascii() {
            let (raw, terms) = (path.as_bytes(), query.ascii.as_ref()?);
            let (loose, name) = Self::look(raw, &terms.tight, worst)?;
            return Text::new(raw, self.lower(path), name).rank(terms, loose, worst);
        }
        self.decode(path);
        let (loose, name) = Self::look(&self.low, &query.wide.tight, worst)?;
        Text::new(&self.raw, &self.low, name).rank(&query.wide, loose, worst)
    }

    /// Settles most paths before they are copied.
    fn look<T: Letter>(text: &[T], query: &[T], worst: u64) -> Option<(Loose, Range<usize>)> {
        let loose = loose(text, query, |_| ())?;
        let name = name(text);
        (loose.first >= name.start || Class::InPath.key() < worst).then_some((loose, name))
    }

    fn ranges(&mut self, path: &str, query: &Query) -> Vec<Range<usize>> {
        if path.is_ascii() {
            let Some(terms) = &query.ascii else {
                return Vec::new();
            };
            let raw = path.as_bytes();
            let places = Text::new(raw, self.lower(path), name(raw)).places(terms);
            return join(&places, |i| i);
        }
        self.decode(path);
        let places = Text::new(&self.raw, &self.low, name(&self.raw)).places(&query.wide);
        let starts = path.char_indices().filter(|(_, c)| !mark(*c));
        let starts = starts.map(|(i, _)| i).chain([path.len()]);
        let starts: Vec<usize> = starts.collect();
        join(&places, |i| starts[i])
    }

    fn lower(&mut self, path: &str) -> &[u8] {
        self.bytes.clear();
        self.bytes.extend_from_slice(path.as_bytes());
        self.bytes.make_ascii_lowercase();
        &self.bytes
    }

    fn decode(&mut self, path: &str) {
        self.raw.clear();
        self.raw.extend(path.chars().filter(|c| !mark(*c)));
        self.low.clear();
        self.low.extend(self.raw.iter().map(|c| base(*c)));
    }
}

/// Positions as byte ranges. A letter reaches up to the next one, so the marks
/// that belong to it are covered.
fn join(places: &[usize], at: impl Fn(usize) -> usize) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for &i in places {
        match ranges.last_mut() {
            Some(last) if last.end == at(i) => last.end = at(i + 1),
            _ => ranges.push(at(i)..at(i + 1)),
        }
    }
    ranges
}

/// A path as written and folded, letter by letter.
struct Text<'t, T> {
    raw: &'t [T],
    low: &'t [T],
    name: Range<usize>,
    /// Where the extension starts, behind its dot.
    extension: usize,
}
/// The letters of the query in order, but not necessarily side by side.
#[derive(Clone, Copy)]
struct Loose {
    first: usize,
    /// How many pieces they are in.
    runs: u64,
}
struct Hit {
    class: Class,
    /// Where a match without gaps starts.
    at: usize,
    /// Only for matches with gaps. Fewer pieces are better: "ui/comp" means
    /// "ui/src/comp.rs".
    runs: u64,
}
impl<'t, T: Letter> Text<'t, T> {
    fn new(raw: &'t [T], low: &'t [T], name: Range<usize>) -> Self {
        let dot = raw[name.clone()].iter().rposition(|c| *c == T::DOT);
        Self {
            raw,
            low,
            extension: match dot {
                Some(dot) if dot > 0 => name.start + dot + 1,
                _ => usize::MAX,
            },
            name,
        }
    }

    fn folder(&self) -> bool {
        self.name.end < self.raw.len()
    }

    /// Sort key without the place in the list.
    fn rank(&self, query: &Terms<T>, loose: Loose, worst: u64) -> Option<u64> {
        let hit = self.hit(query, loose, worst)?;
        let folders = &self.raw[..self.name.start];
        let depth = folders.iter().filter(|c| **c == T::SLASH).count();
        // Longer than an extension, so "git.rs" comes before "git/". A folder
        // that was typed with its path would end up among its own files.
        let named = !matches!(hit.class, Class::InPath | Class::LoosePath);
        let length = self.raw.len() + if named && self.folder() { 8 } else { 0 };
        Some(
            hit.class.key()
                | hit.runs.min(0xff) << 52
                | (length as u64).min(0xffff) << 36
                | (depth as u64).min(0xff) << INDEX,
        )
    }

    /// The best kind of match, or nothing if it cannot be better than `worst`.
    fn hit(&self, query: &Terms<T>, loose: Loose, worst: u64) -> Option<Hit> {
        let inside = loose.first >= self.name.start;
        if inside && let Some((class, at)) = self.named(query, worst) {
            return Some(Hit { class, at, runs: 0 });
        }
        if Class::InPath.key() > worst {
            return None;
        }
        // A single piece is the last place already.
        let place = if loose.runs == 1 && query.full.len() == query.tight.len() {
            Some(loose.first)
        } else {
            find(self.low, &query.full).next_back()
        };
        Some(match place {
            Some(at) => Hit {
                class: Class::InPath,
                at,
                runs: 0,
            },
            None => Hit {
                class: if inside {
                    Class::LooseName
                } else {
                    Class::LoosePath
                },
                at: loose.first,
                runs: loose.runs,
            },
        })
    }

    /// The kinds of match that depend on the name alone.
    fn named(&self, query: &Terms<T>, worst: u64) -> Option<(Class, usize)> {
        let (start, name) = (self.name.start, &self.low[self.name.clone()]);
        let full = query.full.as_slice();
        if name.starts_with(full) {
            let class = match name.get(full.len()) {
                None if !self.folder() => Class::Name,
                Some(c) if *c != T::DOT => Class::Prefix,
                _ => Class::Stem,
            };
            return Some((class, start));
        }
        if Class::Word.key() > worst {
            return None;
        }
        let mut first = None;
        for i in find(name, full) {
            if self.begins(start + i) {
                return Some((Class::Word, start + i));
            }
            first.get_or_insert(start + i);
        }
        // A single letter would have been found as the beginning of a word.
        if query.tight.len() > 1 && self.initials(&query.tight, |_| ()) {
            return Some((Class::Initials, start));
        }
        first.map(|at| (Class::InName, at))
    }

    /// The matched positions in order.
    fn places(&self, query: &Terms<T>) -> Vec<usize> {
        let hit = loose(self.low, &query.tight, |_| ())
            .and_then(|loose| self.hit(query, loose, u64::MAX));
        let Some(hit) = hit else {
            return Vec::new();
        };
        match hit.class {
            Class::Initials => self.trace(&query.tight),
            Class::LooseName | Class::LoosePath => {
                let mut places = Vec::with_capacity(query.tight.len());
                loose(self.low, &query.tight, |i| places.push(i));
                places.reverse();
                places
            }
            _ => (hit.at..hit.at + query.full.len()).collect(),
        }
    }

    /// Whether a word of the name starts here: after a separator or where the
    /// case changes, as in "turnView" and "HTTPServer". A separator counts too,
    /// it may be typed. The extension does not, or "rs" would list every Rust
    /// file before "review_state.py".
    fn begins(&self, i: usize) -> bool {
        let c = self.raw[i];
        if i == self.name.start || !c.word() {
            return true;
        }
        let before = self.raw[i - 1];
        if !before.word() {
            return i != self.extension;
        }
        let small = |c: &T| c.word() && !c.upper();
        c.upper() && (!before.upper() || self.raw.get(i + 1).is_some_and(small))
    }

    /// Whether the query consists of beginnings of words. `step` receives the
    /// places each letter can have, bit i stands for letter i of the name.
    fn initials(&self, query: &[T], mut step: impl FnMut(u64)) -> bool {
        let start = self.name.start;
        let name = &self.low[start..self.name.end.min(start + 64)];
        let (mut ends, mut later) = (0_u64, u64::MAX);
        for letter in query {
            let same = (name.iter().enumerate())
                .fold(0, |bits, (i, c)| bits | u64::from(c == letter) << i);
            // Right behind the letter before it or at the beginning of a later word.
            let next = same & ends << 1;
            let mut words = same & later & !next;
            ends = next;
            while words != 0 {
                let i = words.trailing_zeros();
                words &= words - 1;
                ends |= u64::from(self.begins(start + i as usize)) << i;
            }
            if ends == 0 {
                return false;
            }
            step(ends);
            later = !below(ends.trailing_zeros() + 1);
        }
        true
    }

    /// One way to place the letters found by `initials`.
    fn trace(&self, query: &[T]) -> Vec<usize> {
        let mut steps = Vec::with_capacity(query.len());
        self.initials(query, |ends| steps.push(ends));
        let mut next = steps.last().map_or(0, |ends| ends.trailing_zeros() + 1);
        let mut places: Vec<usize> = (steps.iter().rev())
            .map(|ends| {
                // The closest place is the one next to it if there is one.
                next = (ends & below(next)).checked_ilog2().unwrap_or(0);
                self.name.start + next as usize
            })
            .collect();
        places.reverse();
        places
    }
}

/// Where the name is, without the slash at the end of a folder.
fn name<T: Letter>(path: &[T]) -> Range<usize> {
    let end = path.len() - usize::from(path.last() == Some(&T::SLASH));
    let slash = path[..end].iter().rposition(|c| *c == T::SLASH);
    slash.map_or(0, |i| i + 1)..end
}

/// Finds the letters in order. It starts at the end, so the name is preferred
/// to the folders.
fn loose<T: Letter>(text: &[T], query: &[T], mut place: impl FnMut(usize)) -> Option<Loose> {
    let mut letters = query.iter().rev();
    let mut want = letters.next()?;
    let (mut runs, mut next) = (0, usize::MAX);
    for (i, c) in text.iter().enumerate().rev() {
        if c.low() != *want {
            continue;
        }
        place(i);
        runs += u64::from(next != i + 1);
        next = i;
        match letters.next() {
            Some(c) => want = c,
            None => return Some(Loose { first: i, runs }),
        }
    }
    None
}

/// The lowest `n` bits.
fn below(n: u32) -> u64 {
    1_u64.checked_shl(n).map_or(u64::MAX, |bit| bit - 1)
}

/// Where `part` occurs without gaps. It is never empty.
fn find<T: Letter>(text: &[T], part: &[T]) -> impl DoubleEndedIterator<Item = usize> {
    text.windows(part.len().max(1))
        .enumerate()
        .filter(move |(_, w)| w.first() == part.first() && *w == part)
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[impl ToString]) -> Files {
        Files {
            paths: paths.iter().map(|p| p.to_string()).collect(),
            truncated: false,
        }
    }
    fn found(paths: &[impl ToString], query: &str) -> Vec<String> {
        let files = files(paths);
        let hits = search(&files, query, usize::MAX);
        hits.iter().map(|m| m.path.to_owned()).collect()
    }
    /// The path with the highlighted parts in brackets.
    fn marked(path: &str, query: &str) -> String {
        let files = files(&[path]);
        let Some(hit) = search(&files, query, 1).pop() else {
            return String::new();
        };
        let (mut text, mut end) = (String::new(), 0);
        for range in hit.ranges {
            text += &path[end..range.start];
            text += &format!("[{}]", &path[range.clone()]);
            end = range.end;
        }
        text + &path[end..]
    }

    #[test]
    fn better_kinds_of_match_come_first() {
        let names = [
            "view",
            "view.rs",
            "viewer.rs",
            "turn_view.rs",
            "v_into_early_word.rs",
            "review.rs",
            "views/a.rs",
            "v1i1e1w.rs",
            "vi/ew.rs",
        ];
        // Every worse one is shorter and stands before the better ones, so
        // neither rule for equal matches can give this order.
        let path = |(i, name)| format!("{}/{name}", "x".repeat(90 - 9 * i));
        let order: Vec<String> = names.iter().enumerate().map(path).collect();
        let paths: Vec<_> = order.iter().rev().cloned().collect();
        for query in ["view", "VIEW", " view "] {
            assert_eq!(found(&paths, query), order);
        }
        assert!(found(&paths, "viewx").is_empty());
    }

    #[test]
    fn words_begin_at_separators_and_capitals() {
        // The better path is longer and comes last in the list.
        for (query, better, other) in [
            ("tuvi", "turn_view.rs", "atu_xvi.c"),
            ("hs", "HTTPServer.java", "ahxs.c"),
            ("tp", "x_tpl_and_more.java", "HTTPServer.java"),
            ("git", "x/.gitignore", "agit.c"),
            // Every Rust file has this extension.
            ("rs", "x_r_s.py", "a.rs"),
        ] {
            assert_eq!(found(&[other, better], query), [better, other]);
        }
    }

    #[test]
    fn equal_matches_go_by_length_depth_and_place() {
        let paths = [
            "src/deeper/app.rs",
            "a/b/app.rs",
            "zzz/app.rs",
            "aaa/app.rs",
        ];
        let order = [
            "zzz/app.rs",
            "aaa/app.rs",
            "a/b/app.rs",
            "src/deeper/app.rs",
        ];
        assert_eq!(found(&paths, "app"), order);
        // A file before the folder beside it, but not before one much closer.
        let paths = ["src/git/", "tests/", "src/git.rs", "ui/src/tests.rs"];
        assert_eq!(found(&paths, "git"), ["src/git.rs", "src/git/"]);
        assert_eq!(found(&paths, "tests"), ["tests/", "ui/src/tests.rs"]);
        // A folder that was typed with its path comes before what it holds.
        let paths = ["src/git/", "src/git.rs", "src/git/a.rs"];
        assert_eq!(found(&paths, "src/git"), paths);
        assert_eq!(found(&paths, "s/git"), paths);
        // Among matches with gaps the ones in fewer pieces are better.
        let paths = ["ui/c/o/mp.rs", "ui/src/comp.rs"];
        assert_eq!(found(&paths, "ui/comp"), ["ui/src/comp.rs", "ui/c/o/mp.rs"]);
    }

    #[test]
    fn case_and_turkish_letters_match_both_ways() {
        for (a, b) in [
            ("İşlem", "islem"),
            ("ılık", "ILIK"),
            ("ILIK", "ilik"),
            ("Şablon", "sablon"),
            ("ÇÖZÜM", "cozum"),
            ("ağaç", "AGAC"),
            ("kâğıt", "kagit"),
            // The same letters as a base letter and a mark.
            ("go\u{308}ru\u{308}s\u{327}", "görüş"),
            ("Güncelle İşlemi", "guncelleislemi"),
        ] {
            for (name, query) in [(a, b), (b, a)] {
                let path = format!("{name}.md");
                assert_eq!(found(&[&path], query).len(), 1, "{query} in {path}");
            }
        }
        assert!(found(&["islem.md"], "ışlex").is_empty());
        assert!(found(&["islem.md"], "д").is_empty());
    }

    #[test]
    fn highlights_cover_the_letters_that_matched() {
        for (path, query, text) in [
            ("src/view.rs", "view.rs", "src/[view.rs]"),
            ("src/turn_view.rs", "view", "src/turn_[view].rs"),
            ("src/turn_view.rs", "tv", "src/[t]urn_[v]iew.rs"),
            ("src/turn_view.rs", "tuvi", "src/[tu]rn_[vi]ew.rs"),
            ("src/turn_view.rs", "turn view", "src/[turn]_[view].rs"),
            ("turnView.tsx", "tv", "[t]urn[V]iew.tsx"),
            ("HTTPServer.java", "hs", "[H]TTP[S]erver.java"),
            // The first word with the letter is not always the right one.
            ("co_command_cache.rs", "coca", "co_[co]mmand_[ca]che.rs"),
            ("src/git/", "git", "src/[git]/"),
            ("src/git/", "src/git/", "[src/git/]"),
            ("src/git/undo.rs", "git/un", "src/[git/un]do.rs"),
            ("iş 1/iş 1/a.rs", "ş 1/", "iş 1/i[ş 1/]a.rs"),
            #[cfg(windows)]
            ("src/git/undo.rs", r"src\git", "[src/git]/undo.rs"),
            ("ui/src/comp.rs", "ui/comp", "[ui]/src[/comp].rs"),
            ("iç/Ağaç.md", "agac", "iç/[Ağaç].md"),
            ("İş/gör_ev.md", "is/ge", "[İş/g]ör_[e]v.md"),
            // A mark stays with its letter.
            ("go\u{308}rev.md", "gor", "[go\u{308}r]ev.md"),
            ("iş planı.md", "ş p", "i[ş p]lanı.md"),
        ] {
            assert_eq!(marked(path, query), text);
        }
    }

    #[test]
    fn an_empty_query_shows_the_top_of_the_project() {
        let paths = [".github/", "Cargo.toml", "src/", "src/.env", "src/lib.rs"];
        let order = ["Cargo.toml", "src/", ".github/", "src/lib.rs", "src/.env"];
        for query in ["", "  ", "./", "\u{301}"] {
            assert_eq!(found(&paths, query), order);
        }
        assert!(
            search(&files(&paths), "", 5)
                .iter()
                .all(|m| m.ranges.is_empty())
        );
    }

    /// Paths and queries of awkward letters, the same ones in every run.
    fn noise() -> impl FnMut(u32) -> String {
        // No path has a backslash on Windows, and a typed one is a slash there.
        const BACK: char = if cfg!(windows) { '+' } else { '\\' };
        const LETTERS: &[char] = &[
            'a', 'A', 'b', 'B', 'i', 'İ', 'ı', 'ş', 'S', 'ß', '\u{308}', '😀', '1', '/', '/', '.',
            '_', '-', ' ', BACK,
        ];
        let mut state = 7_u32;
        move |longest| {
            let mut next = |n: u32| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (state >> 16) % n
            };
            let len = next(longest + 1);
            let letter = |_| LETTERS[next(LETTERS.len() as u32) as usize];
            (0..len).map(letter).collect()
        }
    }

    #[test]
    fn highlights_always_spell_the_query() {
        let letters = |text: &str| Query::new(&format!("x{text}")).wide.tight[1..].to_vec();
        let mut noise = noise();
        let mut hits = 0;
        for _ in 0..20_000 {
            let (path, query) = (noise(90), noise(5));
            let files = files(&[&path]);
            let spelled = Query::new(&query).wide.tight;
            let mut rest = spelled.iter().peekable();
            for c in letters(&path) {
                rest.next_if(|q| **q == c);
            }
            let found = search(&files, &query, 1);
            assert_eq!(found.len(), usize::from(rest.peek().is_none()));
            let Some(hit) = found.first() else { continue };
            // Slicing panics inside a character.
            let parts: String = hit.ranges.iter().map(|r| &path[r.clone()]).collect();
            assert_eq!(letters(&parts), spelled, "{query:?} in {path:?}");
            assert!(hit.ranges.windows(2).all(|r| r[0].end < r[1].start));
            hits += 1;
        }
        assert!(hits > 5_000);
    }

    #[test]
    fn a_limit_keeps_the_best() {
        let mut noise = noise();
        let paths: Vec<_> = (0..3_000).map(|_| noise(40)).collect();
        let files = files(&paths);
        for query in ["", "a", "ab", "si/", "b1"] {
            let all = search(&files, query, usize::MAX);
            for limit in [0, 1, 7, 200, 2_999, 3_000] {
                let limit = limit.min(all.len());
                assert_eq!(search(&files, query, limit), all[..limit]);
            }
        }
    }

    /// `cargo test --release --lib search_time -- --ignored --nocapture`
    #[test]
    #[ignore = "measures the time of one key press"]
    fn search_time() {
        let words = "agent archive bridge chat client composer config desktop engine event git \
                     history index journal layout message model options panel queue reader session \
                     summary terminal turn usage view worker ödeme şablon";
        let words: Vec<&str> = words.split_whitespace().collect();
        let word = |i: usize| words[i % words.len()];
        let path = |i: usize| {
            let (a, b, c) = (word(i / 7), word(i / 210), word(i * 11));
            format!("src/{a}/{b}/{c}_{}{i}.rs", word(i * 7 + 3))
        };
        let files = files(&(0..50_000).map(path).collect::<Vec<_>>());
        for query in ["", "s", "rs", "tv", "view", "chat/view", "ödeme", "zzz"] {
            let mut times: Vec<_> = (0..31)
                .map(|_| {
                    let start = std::time::Instant::now();
                    std::hint::black_box(search(&files, query, 50));
                    start.elapsed()
                })
                .collect();
            times.sort_unstable();
            println!("{query:>10}  {:?}", times[15]);
        }
    }
}
