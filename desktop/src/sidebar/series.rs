//! Chats that a program began over and over with the same words, such as a script that asks
//! Claude something every hour. Nobody reads them one by one: they share a folder of the list,
//! and their answers are no news.
use crate::app::{App, ArchiveRow};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    path::Path,
};

/// The heading over them. It is not one of the folders that the user has made.
pub(super) const FOLDER: &str = "Otomatik çalıştırmalar";
/// So many that begin alike are no coincidence any more, if so many letters are the same.
const FEW: usize = 3;
const SAME: usize = 40;

/// A chat that a program began.
pub(crate) struct Run<'a> {
    pub key: &'a str,
    pub dir: &'a Path,
    pub name: &'a str,
    /// The first words, as far as they are kept.
    pub words: &'a str,
}
/// The keys of those that belong to a series: they lie in one folder and look the same.
pub(crate) fn find<'a>(runs: impl Iterator<Item = Run<'a>>) -> HashSet<String> {
    let mut alike: HashMap<(&Path, &str, &str), Vec<&str>> = HashMap::new();
    for run in runs {
        // The first letter that no longer has to be the same.
        let end = run.words.char_indices().nth(SAME - 1);
        let Some((end, last)) = end else { continue };
        let words = &run.words[..end + last.len_utf8()];
        let same = alike.entry((run.dir, run.name, words)).or_default();
        same.push(run.key)
    }
    let series = alike.into_values().filter(|keys| keys.len() >= FEW);
    series.flatten().map(str::to_owned).collect()
}
/// Whether a folder shows its chats. The user closes their own ones and opens this one.
pub(super) fn shows(folder: &str, turned: &[String]) -> bool {
    turned.iter().any(|name| name == folder) == (folder == FOLDER)
}

impl App {
    /// The chat belongs to a series, and the user has not taken it up in any way.
    pub(crate) fn automatic(&self, key: &str) -> bool {
        let noted = || {
            let (notes, pin) = (&self.notes, self.pinned_as(None, Some(key)));
            let named = notes.name(key).or(notes.folder(key)).is_some();
            named || notes.tint(key) != 0 || pin.is_some()
        };
        self.library.series.contains(key) && !noted()
    }
    /// The folder of the list that a chat lies in.
    pub(super) fn folder_of(&self, row: &ArchiveRow) -> Option<String> {
        let key: Cow<'_, str> = self.row_key(*row)?;
        let own = self.notes.folder(&key).map(str::to_owned);
        let run = || matches!(row, ArchiveRow::Session(_)) && self.automatic(&key);
        own.or_else(|| run().then(|| FOLDER.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::{Library, Row},
        elsewhere::Event,
        sidebar::act::Act,
    };
    use huddlemux_core::{
        archive::follow::End,
        chat::Chat,
        connection::Connection,
        index::{Lively, Pulse},
        time,
    };
    use std::sync::Arc;

    const ASKED: &str = "Tarayıcıyı aç ve siparişlerin listesini benim için kontrol et: ";

    fn run<'a>(key: &'a str, words: &'a str) -> Run<'a> {
        let (dir, name) = (Path::new("/projeler/depo"), "Tarayıcıyı aç");
        Run {
            key,
            dir,
            name,
            words,
        }
    }
    fn keys(runs: Vec<Run<'_>>) -> Vec<String> {
        let mut keys: Vec<_> = find(runs.into_iter()).into_iter().collect();
        keys.sort();
        keys
    }

    #[test]
    fn three_that_begin_alike_in_one_folder_are_a_series() {
        let words: Vec<_> = (0..4).map(|n| format!("{ASKED}{n}")).collect();
        let all = || {
            vec![
                run("a", &words[0]),
                run("b", &words[1]),
                run("c", &words[2]),
            ]
        };
        assert_eq!(keys(all()), ["a", "b", "c"]);
        assert!(keys(all().into_iter().take(2).collect()).is_empty());
        // Another folder, another name or other words are another matter.
        let mut other = all();
        other[2].dir = Path::new("/projeler/site");
        assert!(keys(other).is_empty());
        let mut other = all();
        other[2].name = "Siparişler";
        assert!(keys(other).is_empty());
        let mut other = all();
        other[2].words = "Tarayıcıyı aç, ama bu sefer yalnızca müşterilerin listesine bak";
        assert!(keys(other).is_empty());
        // The user begins several chats with a short word.
        assert!(
            keys(vec![
                run("a", "devam et"),
                run("b", "devam et"),
                run("c", "devam et")
            ])
            .is_empty()
        );
    }

    /// Five chats of which the first four are a series.
    fn app() -> App {
        let (mut a, _) = App::new();
        let rows = (0..5).map(|n| {
            let mut chat = Chat::at(Connection::Claude, "/projeler/depo".into(), None).unwrap();
            chat.id = Some(format!("c{n}"));
            chat.source = Some(format!("/kayit/c{n}.jsonl").into());
            Row {
                title: format!("Sohbet {n}"),
                query: String::new(),
                key: format!("Claude:c{n}"),
                chat,
                last: time::now() - n,
            }
        });
        a.library = Arc::new(Library {
            rows: rows.collect(),
            series: (0..4).map(|n| format!("Claude:c{n}")).collect(),
            ..Library::default()
        });
        a.scanning = false;
        a.arrange();
        a
    }
    fn listed(a: &App) -> Vec<usize> {
        let row = |row: &ArchiveRow| match row {
            ArchiveRow::Session(i) => Some(*i),
            _ => None,
        };
        a.rows.iter().filter_map(row).collect()
    }
    fn heads(a: &App) -> Vec<(String, usize, bool)> {
        let head = |g: &super::super::order::Group| (g.dir.display().to_string(), g.chats, g.open);
        a.groups.iter().filter(|g| g.made).map(head).collect()
    }

    #[test]
    fn a_series_lies_in_a_folder_of_its_own_that_is_closed_at_first() {
        let mut a = app();
        assert_eq!(heads(&a), [(FOLDER.to_owned(), 4, false)]);
        assert_eq!(
            listed(&a),
            [4],
            "only the chat of the user stands in the list"
        );
        let _ = a.update(Act::Close(FOLDER.into()).into());
        assert_eq!(heads(&a), [(FOLDER.to_owned(), 4, true)]);
        assert_eq!(listed(&a).len(), 5);
        let _ = a.update(Act::Close(FOLDER.into()).into());
        assert_eq!(listed(&a), [4]);
        // Whatever the user has given a name, a folder or a colour is theirs.
        a.notes.rename("Claude:c0", "Kargo");
        a.notes.file("Claude:c1", "Depo", 0);
        a.notes.file("Claude:c2", "", 3);
        a.arrange();
        assert_eq!(
            heads(&a),
            [("Depo".into(), 1, true), (FOLDER.to_owned(), 1, false)]
        );
        assert_eq!(listed(&a).len(), 4);
    }

    #[test]
    fn a_working_run_stays_in_the_folder() {
        let mut a = app();
        let said = |n: usize| Lively {
            path: format!("/kayit/c{n}.jsonl").into(),
            last: time::now(),
            end: End {
                runs: true,
                answered: None,
            },
            crew: Default::default(),
        };
        let pulse = Pulse {
            grown: None,
            lively: Some(vec![said(1), said(4)]),
        };
        let _ = a.update(Event::Grew(pulse).into());
        a.arrange();
        assert_eq!(heads(&a), [(FOLDER.to_owned(), 4, false)]);
        assert_eq!(listed(&a), [4], "the chat of the user is still in view");
    }

    #[test]
    fn an_answer_in_a_series_is_no_news() {
        let mut a = app();
        let at = time::now() + 5;
        let said = |n: usize| Lively {
            path: format!("/kayit/c{n}.jsonl").into(),
            last: at,
            end: End {
                runs: false,
                answered: Some(at),
            },
            crew: Default::default(),
        };
        let pulse = Pulse {
            grown: None,
            lively: Some(vec![said(1), said(4)]),
        };
        let _ = a.update(Event::Grew(pulse).into());
        assert!(!a.notes.later("Claude:c1") && a.notes.later("Claude:c4"));
        // One that an older version has marked calls nobody either.
        a.notes.mark("Claude:c1", true);
        a.notes.mark("Claude:c4", false);
        a.prefs.grouped = true;
        a.arrange();
        assert!(a.no_call());
    }
}
