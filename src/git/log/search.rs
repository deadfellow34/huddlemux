//! Looks for commits with whatever somebody remembers of them: words of the message, the
//! author, a file, a day or the beginning of an id, all typed into one field.
use super::{Entry, FIELDS, QUIET, lacking, row};
use crate::{
    git::{
        Path, Result,
        run::{self, Place},
        status::head,
    },
    json::{Value, quote},
    time,
};
use std::collections::HashSet;

/// So many commits are read for one search. The answer says when there were more.
const SCANNED: usize = if cfg!(test) { 40 } else { 20_000 };
/// So many come at once at most.
const MOST: usize = 200;
/// Words of one search, and letters of a field.
const WORDS: usize = 8;
const LONG: usize = 200;
/// Files that one word can stand for.
const FILES: usize = 200;
/// The same as for a list, with the address of the author and the whole message behind it.
const FORMAT: &str = "--format=%H%x00%P%x00%ct%x00%an%x00%s%x00%at%x00%ae%x00%b%x00%x00";
const MORE: usize = FIELDS + 2;

/// What is looked for. Nothing in it means every commit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// Each of these words has to be somewhere in a commit.
    pub words: String,
    pub author: String,
    /// A file or folder, or a part of its name.
    pub path: String,
    /// A local branch instead of the open one.
    pub branch: String,
    /// Not older than this moment. Zero: from the first one on.
    pub since: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub commits: Vec<Entry>,
    /// There are more that fit.
    pub more: bool,
    /// Older commits than these were not looked at.
    pub cut: bool,
}
impl Query {
    pub fn empty(&self) -> bool {
        let texts = [&self.words, &self.author, &self.path, &self.branch];
        texts.iter().all(|t| t.trim().is_empty()) && self.since == 0
    }
    /// The fields of a request, without the brackets around them.
    pub fn write(&self) -> String {
        format!(
            r#""words":{},"author":{},"path":{},"branch":{},"since":{}"#,
            quote(&self.words),
            quote(&self.author),
            quote(&self.path),
            quote(&self.branch),
            self.since
        )
    }
    pub fn read(v: &Value) -> Self {
        let field = |key: &str| v[key].text().chars().take(LONG).collect::<String>();
        Self {
            words: field("words"),
            author: field("author"),
            path: field("path"),
            branch: field("branch"),
            since: v["since"].number().unwrap_or_default(),
        }
    }
}

/// Letters as people type them in a hurry: no capitals and no Turkish marks.
fn fold(text: &str) -> String {
    let plain = |c: char| match c {
        'İ' | 'I' | 'ı' => 'i',
        'Ş' | 'ş' => 's',
        'Ç' | 'ç' => 'c',
        'Ğ' | 'ğ' => 'g',
        'Ö' | 'ö' => 'o',
        'Ü' | 'ü' => 'u',
        c => c,
    };
    text.chars()
        .map(plain)
        .flat_map(char::to_lowercase)
        .collect()
}

/// A day as it is typed: `2026-12-28`, `2026-12`, `28.12.2026`, `28.12`, `bugün` or `dün`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Day {
    year: Option<i64>,
    month: i64,
    day: Option<i64>,
}
impl Day {
    fn read(word: &str, now: i64) -> Option<Self> {
        let back = match word {
            "bugun" | "today" => Some(0),
            "dun" | "yesterday" => Some(1),
            _ => None,
        };
        if let Some(back) = back {
            let (year, month, day) = time::civil(time::day(now) - back);
            return Some(Self {
                year: Some(year),
                month: month as i64,
                day: Some(day),
            });
        }
        let digits = |c: char| c.is_ascii_digit() || matches!(c, '-' | '.');
        if !word.chars().all(digits) {
            return None;
        }
        let sign = if word.contains('-') { '-' } else { '.' };
        let parts: Vec<_> = word.trim_end_matches('.').split(sign).collect();
        let parts: Option<Vec<i64>> = parts.iter().map(|p| p.parse().ok()).collect();
        let (year, month, day) = match parts?[..] {
            [year, month] if sign == '-' => (Some(year), month, None),
            [year, month, day] if sign == '-' => (Some(year), month, Some(day)),
            [day, month] => (None, month, Some(day)),
            [day, month, year] => (Some(year), month, Some(day)),
            _ => return None,
        };
        let sound = (1..=12).contains(&month)
            && day.is_none_or(|d| (1..=31).contains(&d))
            && year.is_none_or(|y| (1970..=9999).contains(&y));
        sound.then_some(Self { year, month, day })
    }
    fn holds(self, at: i64) -> bool {
        let (year, month, day) = time::civil(time::day(at));
        self.year.is_none_or(|y| y == year)
            && self.month == month as i64
            && self.day.is_none_or(|d| d == day)
    }
}

/// An author by the name and by what stands before the @ of the address, and the address.
fn known_as(name: &str, mail: &str) -> (String, String) {
    let own = mail.split('@').next().unwrap_or_default();
    (fold(&format!("{name} {own}")), fold(mail))
}
/// The domain counts only for whoever types an address: many authors share one.
fn named((name, mail): &(String, String), wanted: &str) -> bool {
    name.contains(wanted) || wanted.contains('@') && mail.contains(wanted)
}

/// One word of a search with everything that it can mean.
struct Word {
    plain: String,
    day: Option<Day>,
    /// The beginning of an id.
    id: bool,
    /// The commits that touched a file of this name. None: it does not look like one.
    files: Option<HashSet<String>>,
}
impl Word {
    fn read(root: &Path, from: &str, typed: &str, now: i64) -> Result<Self> {
        let plain = fold(typed);
        let day = Day::read(&plain, now);
        let hex = plain.bytes().all(|b| b.is_ascii_hexdigit());
        // A folder has a slash, and a file an ending with letters.
        let ending = plain.rsplit_once('.').is_some_and(|(name, end)| {
            !name.is_empty() && !end.is_empty() && end.chars().all(char::is_alphanumeric)
        });
        let file = day.is_none() && (plain.contains('/') || ending);
        Ok(Self {
            files: match file {
                true => Some(touching(root, from, &plain)?),
                false => None,
            },
            id: hex && (4..=64).contains(&plain.len()),
            day,
            plain,
        })
    }
    fn fits(&self, e: &Entry, text: &str) -> bool {
        text.contains(&self.plain)
            || self.id && e.id.starts_with(&self.plain)
            || self.day.is_some_and(|day| day.holds(e.at))
            || self.files.as_ref().is_some_and(|ids| ids.contains(&e.id))
    }
}
/// The commits that changed files whose path has this in it.
fn touching(root: &Path, from: &str, plain: &str) -> Result<HashSet<String>> {
    let mut files = Vec::new();
    let mut git = run::local(root);
    git.args(["ls-tree", "-r", "-z", "--name-only", "--full-tree", from]);
    let wanted = plain.trim_matches('/');
    run::records(&mut git, &mut |name| {
        // A name that is no text cannot be typed either.
        if let Ok(name) = std::str::from_utf8(name)
            && fold(name).contains(wanted)
        {
            files.push(name.to_owned())
        }
        files.len() < FILES
    })?;
    let mut found = HashSet::new();
    // Windows takes no longer command.
    for some in files.chunks(100) {
        let most = format!("--max-count={SCANNED}");
        let mut args = vec!["rev-list", &most, from, "--"];
        args.extend(some.iter().map(String::as_str));
        found.extend(run::text(root, &args)?.lines().map(Into::into))
    }
    Ok(found)
}

/// The commit at which the search begins, and the branch that it is on.
fn start(root: &Path, branch: &str) -> Result<(Option<String>, String)> {
    if branch.is_empty() {
        let (head, oid) = head(root)?;
        return Ok((head.branch().map(Into::into), oid));
    }
    let full = format!("refs/heads/{branch}");
    if run::maybe(root, &["check-ref-format", &full])?.is_none() {
        return Err("Geçersiz dal adı.".into());
    }
    let oid = run::maybe(root, &["rev-parse", "--verify", "--quiet", &full])?;
    let oid = oid.ok_or("Bu adda bir dal yok.")?;
    Ok((Some(branch.into()), oid))
}

/// Newest first, without the first `skip` that fit.
pub fn search(dir: &Path, query: &Query, skip: usize, count: usize) -> Result<Found> {
    let place = Place::find(dir)?;
    let root = &place.root;
    let (branch, oid) = start(root, query.branch.trim())?;
    let mut found = Found::default();
    if oid.is_empty() {
        return Ok(found);
    }
    let now = time::now();
    let words = query.words.split_whitespace().take(WORDS);
    let words = words.map(|word| Word::read(root, &oid, word, now));
    let words = words.collect::<Result<Vec<_>>>()?;
    let path = fold(query.path.trim());
    let files = match path.trim_matches('/') {
        "" => None,
        path => Some(touching(root, &oid, path)?),
    };
    let author = fold(query.author.trim());
    let count = count.clamp(1, MOST);
    let mut git = run::local(root);
    git.arg("log").args(QUIET);
    if query.since > 0 {
        git.arg(format!("--max-age={}", query.since));
    }
    git.args([&format!("--max-count={}", SCANNED + 1), FORMAT, &oid, "--"]);
    let (mut fields, mut seen, mut left) = (Vec::new(), 0, skip);
    run::records(&mut git, &mut |field| {
        fields.push(String::from_utf8_lossy(field).into_owned());
        if fields.len() < MORE {
            return true;
        }
        let entry = row(&fields, &HashSet::new());
        let who = known_as(&fields[3], &fields[6]);
        let text = format!("{}\n{}", fold(&fields[4]), fold(&fields[7]));
        fields.clear();
        seen += 1;
        if seen > SCANNED {
            found.cut = true;
            return false;
        }
        let fits = named(&who, &author)
            && files.as_ref().is_none_or(|ids| ids.contains(&entry.id))
            && words
                .iter()
                .all(|word| word.fits(&entry, &text) || named(&who, &word.plain));
        match (fits, left) {
            (false, _) => {}
            (true, 1..) => left -= 1,
            _ if found.commits.len() == count => found.more = true,
            _ => found.commits.push(entry),
        }
        !found.more
    })?;
    // Only those that are shown, and no further back than somebody has read.
    let unsent = lacking(root, branch.as_deref(), &[&oid], seen as u32)?;
    for entry in &mut found.commits {
        entry.unsent = unsent.contains(&entry.id)
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{git::fixture::Repo, json};

    fn repo() -> Repo {
        let r = Repo::new();
        for (name, words, who, date) in [
            (
                "src/app.rs",
                "Düğme rengi değişti\n\nKırmızı oldu.",
                "Ayşe Işık",
                "2026-03-02",
            ),
            ("src/git.rs", "fix: liste kaymıyor", "Ali", "2026-03-05"),
            ("notlar.md", "Notlar", "Ali", "2026-04-02"),
        ] {
            r.write(name, words);
            r.git(&["add", "-A"]);
            r.git(&["config", "user.name", who]);
            // The day in every time zone.
            let date = format!("--date={date}T12:00:00Z");
            r.git(&["commit", "-q", &date, "-m", words]);
        }
        r
    }
    fn subjects(r: &Repo, query: Query) -> Vec<String> {
        let found = search(&r.dir, &query, 0, 50).unwrap();
        found.commits.into_iter().map(|e| e.subject).collect()
    }
    fn words(r: &Repo, words: &str) -> Vec<String> {
        subjects(
            r,
            Query {
                words: words.into(),
                ..Query::default()
            },
        )
    }

    #[test]
    fn a_word_is_found_in_the_message_the_author_a_path_and_an_id() {
        let r = repo();
        assert_eq!(words(&r, "").len(), 4);
        for typed in [
            "DUGME",
            "kırmızı",
            "ışık",
            "ayse renk rengi",
            "src/app.rs",
            "app.rs",
        ] {
            let found = words(&r, typed);
            let fine = found == ["Düğme rengi değişti"];
            assert!(fine || typed.contains("renk"), "{typed}: {found:?}");
        }
        assert_eq!(words(&r, "ali src/"), ["fix: liste kaymıyor"]);
        let id = r.head();
        assert_eq!(words(&r, &id[..7]), ["Notlar"]);
        assert!(words(&r, "hiçbiri").is_empty() && words(&r, "example").is_empty());
        assert_eq!(words(&r, "deneme@example").len(), 4);
        // Nothing that is typed becomes an option of Git.
        assert!(words(&r, "--all -n1").is_empty());
    }

    #[test]
    fn fields_narrow_the_search_down() {
        let r = repo();
        let by = |author: &str, path: &str, branch: &str| {
            subjects(
                &r,
                Query {
                    author: author.into(),
                    path: path.into(),
                    branch: branch.into(),
                    ..Query::default()
                },
            )
        };
        assert_eq!(by("ali", "", ""), ["Notlar", "fix: liste kaymıyor"]);
        assert_eq!(
            by("", "src", ""),
            ["fix: liste kaymıyor", "Düğme rengi değişti"]
        );
        r.git(&["branch", "eski", "HEAD~2"]);
        assert_eq!(by("", "", "eski").len(), 2);
        let odd = Query {
            branch: "--all".into(),
            ..Query::default()
        };
        assert!(search(&r.dir, &odd, 0, 10).is_err());
        let since = Query {
            since: time::now() + 100,
            ..Query::default()
        };
        assert!(subjects(&r, since).is_empty());
    }

    #[test]
    fn a_day_is_read_as_people_write_it() {
        let now = time::parse("2026-12-29T12:00:00Z").unwrap();
        let day = |word: &str| Day::read(word, now);
        let at = |text: &str| time::parse(text).unwrap();
        let noon = at("2026-03-05T12:00:00Z");
        for fits in ["2026-03-05", "2026-03", "05.03.2026", "5.3", "5.3."] {
            assert!(day(fits).unwrap().holds(noon), "{fits}")
        }
        for other in ["2026-03-04", "2025-03", "5.4"] {
            assert!(!day(other).unwrap().holds(noon), "{other}")
        }
        assert!(day("bugun").unwrap().holds(now) && !day("dun").unwrap().holds(now));
        for none in ["1.2.3.4", "v1.2", "42", "13.13", "-", "."] {
            assert_eq!(day(none), None, "{none}")
        }
    }

    #[test]
    fn pages_follow_each_other_and_a_long_history_says_that_it_was_cut() {
        let r = Repo::new();
        for n in 0..SCANNED + 5 {
            r.commit(&format!("iş {n}"));
        }
        let query = Query {
            words: "iş".into(),
            ..Query::default()
        };
        let first = search(&r.dir, &query, 0, 10).unwrap();
        assert!(first.commits.len() == 10 && first.more && !first.cut);
        let next = search(&r.dir, &query, 10, 10).unwrap();
        assert_ne!(first.commits[9].id, next.commits[0].id);
        assert_eq!(next.commits[0].subject, format!("iş {}", SCANNED - 6));
        let rare = Query {
            words: "ilk".into(),
            ..Query::default()
        };
        let far = search(&r.dir, &rare, 0, 10).unwrap();
        assert!(far.commits.is_empty() && far.cut);
    }

    #[test]
    fn a_question_travels_whole() {
        let query = Query {
            words: "a \"b\"".into(),
            author: "Ayşe".into(),
            path: "src/".into(),
            branch: "iş".into(),
            since: 12,
        };
        let text = format!("{{{}}}", query.write());
        assert_eq!(Query::read(&json::parse(text.as_bytes()).unwrap()), query);
        assert!(!query.empty() && Query::default().empty());
    }
}
