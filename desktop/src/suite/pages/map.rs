//! The files of the project with what is defined in them and who has changed them.
use super::prelude::*;
use crate::{
    seek::plain,
    suite::map::{Action, State, msg},
};
use huddlemux_core::time;
use iced::widget::column;
use std::collections::BTreeSet;

const PAGE: usize = 25;
/// Lines of the file that are shown from a definition on.
const LINES: usize = 14;

impl App {
    pub(in crate::suite) fn map_page(&self, c: Ink) -> Page<'_> {
        let s = &self.extra.suite.map;
        if s.project.as_ref() != Some(&self.automation_project(self.current())) {
            let open = press("Haritayı çıkar", Look::Primary, Some(msg(Action::Open)));
            let words = "Başka bir projeye geçtin.";
            return Page::new(column![nothing("branch", words, Some(open), c)]);
        }
        if let Some(path) = &s.detail {
            return file(s, path, c);
        }
        let find = field("Dosya, işlev veya asistan ara", &s.query)
            .on_input(|q| msg(Action::Query(q)))
            .on_submit(msg(Action::Search));
        let which = [
            ("Tüm dosyalar", !s.changed, msg(Action::Changed(false))),
            ("Değişenler", s.changed, msg(Action::Changed(true))),
        ];
        let top = row![
            container(crate::kit::searching(find, c)).width(Fill),
            segmented(which, c)
        ];
        Page::new(self.map_files(s, c))
            .top(top.spacing(10).align_y(Center))
            .refresh(msg(Action::Open), s.busy)
    }
    fn map_files<'a>(&self, s: &'a State, c: Ink) -> Column<'a, Msg> {
        if !s.error.is_empty() {
            let again = press_small("Yeniden dene", Look::Outline, Some(msg(Action::Open)));
            return column![trouble(s.error.as_str(), Some(again), c)];
        }
        let paths = matching(s);
        if paths.is_empty() {
            return column![match (s.busy, s.changed) {
                (true, _) => waits("Proje okunuyor…", c),
                (false, true) =>
                    nothing("file", "Açık sohbetler henüz dosya değiştirmedi.", None, c),
                (false, false) => {
                    let words = "Bu aramayla eşleşen yok. Enter’a basarsan tüm projede aranır.";
                    nothing("search", words, None, c)
                }
            }];
        }
        let total = paths.len();
        let pages = total.div_ceil(PAGE);
        let page = s.page.min(pages - 1);
        let from = page * PAGE;
        let shown = paths.into_iter().skip(from).take(PAGE);
        let list = shown.map(|path| listed(s, path, c));
        let list = part("Dosyalar", Some(count(total, c)), list, c);
        let pager = (pages > 1).then(|| {
            let before = page.checked_sub(1).map(|n| msg(Action::Page(n)));
            let after = (page + 1 < pages).then(|| msg(Action::Page(page + 1)));
            pager(
                from as u64..(from + PAGE) as u64,
                total as u64,
                before,
                after,
                c,
            )
        });
        let cut = (s.cut || self.current().ssh.is_some()).then(|| {
            let words = "Proje büyük olduğu için bir kısmı görünüyor. Aradığın yoksa adını yazıp Enter’a bas.";
            hint(words, c)
        });
        column![list, pager, cut]
    }
}
fn matching(s: &State) -> BTreeSet<&String> {
    let query = plain(s.query.trim());
    let fits = |words: &str| plain(words).contains(&query);
    let shown = |path: &&String| {
        let (hits, visits) = (s.index.get(*path), s.activity.get(*path));
        (!s.changed || visits.is_some())
            && (query.is_empty()
                || fits(path)
                || hits.is_some_and(|all| all.iter().any(|h| fits(&h.name)))
                || visits.is_some_and(|all| all.iter().any(|v| fits(&v.agent))))
    };
    let all = s.index.keys().chain(s.activity.keys());
    all.filter(shown).collect()
}
fn listed<'a>(s: &State, path: &str, c: Ink) -> El<'a> {
    let defined = s.index.get(path).map_or(0, Vec::len);
    let last = s.activity.get(path).and_then(|all| all.first());
    let note = match defined {
        0 => String::new(),
        n => format!("{n} tanım"),
    };
    let item = Item::code(path).sign("file", c.muted).note(note, c);
    let item = match last {
        Some(visit) => item.state(format!("{} değiştirdi", visit.agent), c.success),
        None => item,
    };
    let open = (!s.busy).then(|| msg(Action::File(path.to_owned())));
    item.opens(open).view(c)
}
/// One file: who has changed it, what it needs, and what is in it.
fn file<'a>(s: &'a State, path: &str, c: Ink) -> Page<'a> {
    let error = (!s.error.is_empty()).then(|| {
        let again = msg(Action::File(path.to_owned()));
        let again = press_small("Yeniden dene", Look::Outline, Some(again));
        trouble(s.error.as_str(), Some(again), c)
    });
    let visits = s.activity.get(path).map(|all| {
        let rows = all.iter().take(6).enumerate().map(|(n, visit)| {
            let when = match visit.time {
                0 => "—".into(),
                at => time::told(at, time::now()),
            };
            let open = Some(msg(Action::Visit(n)));
            Item::own(visit.agent.clone())
                .note(when, c)
                .act(press_small("Farkı gör", Look::Outline, open))
                .view(c)
        });
        part("Bu dosyayı değiştirenler", None, rows, c)
    });
    let source = (!s.source.is_empty()).then(|| {
        let lines = s.source.lines().enumerate().skip(s.line - 1).take(LINES);
        let lines = lines.map(|(n, line)| format!("{:>4}  {line}", n + 1));
        output(lines.collect::<Vec<_>>().join("\n"), 340., c)
    });
    let hits = s.index.get(path).filter(|all| !all.is_empty()).map(|all| {
        let rows = all.iter().take(80).map(|hit| {
            let here = s.line == hit.line;
            let show = (!here).then(|| msg(Action::Line(hit.line)));
            Item::code(hit.signature.clone())
                .state(
                    format!("{}. satır", hit.line),
                    if here { c.mint } else { c.muted },
                )
                .opens(show)
                .view(c)
        });
        part("İçindekiler", Some(count(all.len(), c)), rows, c)
    });
    let edges = (!s.edges.is_empty()).then(|| {
        let rows = s.edges.iter().take(16).map(|edge| {
            Item::code(edge.clone())
                .sign("arrow", c.muted)
                .opens(msg(Action::File(edge.clone())))
                .view(c)
        });
        part("Kullandığı dosyalar", None, rows, c)
    });
    let busy = s.busy.then(|| waits("Dosya okunuyor…", c));
    Page::new(column![error, busy, visits, source, hits, edges]).part(path, msg(Action::Back))
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::symbols::SymbolHit;

    #[test]
    fn a_file_is_found_by_every_letter_of_turkish() {
        let hit = SymbolHit {
            name: "IŞIK".into(),
            kind: "fn".into(),
            path: "b.rs".into(),
            line: 1,
            signature: String::new(),
        };
        let mut s = State {
            index: [("İş takibi.rs".into(), vec![]), ("b.rs".into(), vec![hit])].into(),
            ..Default::default()
        };
        for (query, file) in [("iş t", "İş takibi.rs"), ("ışık", "b.rs"), ("B.RS", "b.rs")] {
            s.query = query.into();
            let found: Vec<_> = matching(&s).into_iter().collect();
            assert_eq!(found, [file], "{query}");
        }
    }
}
