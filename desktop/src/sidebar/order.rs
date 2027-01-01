//! Which section a chat stands in, and in which order.
use crate::app::ArchiveRow;
use huddlemux_core::time;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// Sections of the list, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Active,
    Pinned,
    Today,
    Yesterday,
    Week,
    Month,
    Older,
    /// Put away by the user, folded at the end of the list.
    Away,
}
impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Active => "Etkin",
            Self::Pinned => "Sabitlenenler",
            Self::Today => "Bugün",
            Self::Yesterday => "Dün",
            Self::Week => "Son 7 gün",
            Self::Month => "Son 30 gün",
            Self::Older => "Daha eski",
            Self::Away => "Arşiv",
        }
    }
}
/// What decides where a chat belongs.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// Working, or stopped until the user answers.
    pub active: bool,
    pub waiting: bool,
    pub pinned: bool,
    pub away: bool,
    pub last: i64,
    /// Its place among the active ones.
    pub rank: usize,
}
impl Spot {
    fn section(&self, today: i64) -> Section {
        if self.active {
            return Section::Active;
        }
        if self.away {
            return Section::Away;
        }
        if self.pinned {
            return Section::Pinned;
        }
        match today - time::day(self.last) {
            ..=0 => Section::Today,
            1 => Section::Yesterday,
            2..=6 => Section::Week,
            7..=29 => Section::Month,
            _ => Section::Older,
        }
    }
}
/// Puts chats into sections, newest first. Active ones keep their rank, the
/// waiting ones on top, so rows do not trade places while several answers
/// stream in. `shelf` shows the chats that were put away.
pub fn arrange(chats: Vec<(ArchiveRow, Spot)>, now: i64, shelf: bool) -> Vec<ArchiveRow> {
    let today = time::day(now);
    // Looking up the local day can call the OS. Do it once per chat, never
    // inside the comparison. Folded archive rows need no sorting at all.
    let mut away = 0;
    let mut chats: Vec<_> = chats
        .into_iter()
        .filter_map(|(row, spot)| {
            let section = spot.section(today);
            if section == Section::Away {
                away += 1;
                if !shelf {
                    return None;
                }
            }
            let (order, rank) = if spot.active {
                (i64::from(!spot.waiting), spot.rank)
            } else {
                (spot.last.saturating_neg(), 0)
            };
            Some((row, section, order, rank))
        })
        .collect();
    chats.sort_by_key(|&(_, section, order, rank)| (section, order, rank));
    let mut rows = Vec::with_capacity(chats.len() + 8);
    let mut open = None;
    for (row, section, _, _) in chats {
        let first = open.replace(section) != Some(section);
        if section == Section::Away {
            if first {
                rows.push(ArchiveRow::Shelf(away))
            }
        } else if first {
            rows.push(ArchiveRow::Group(section.title()))
        }
        rows.push(row)
    }
    if away > 0 && !shelf {
        rows.push(ArchiveRow::Shelf(away));
    }
    rows
}

/// So many chats of a project stand in the list until the user asks for all.
const FEW: usize = 5;
/// A project over its chats.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub dir: PathBuf,
    pub chats: usize,
    pub open: bool,
    /// A folder that the user has made. `dir` is its name then.
    pub made: bool,
}
/// How the user wants to see a project.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    pub folded: bool,
    /// All of its chats, however many.
    pub whole: bool,
}
/// The same chats by project, the one that was used last on top. What works and what is
/// pinned stands over them as in the list by time.
pub fn by_project(
    chats: Vec<(ArchiveRow, Spot, PathBuf)>,
    now: i64,
    shelf: bool,
    shown: impl Fn(&Path) -> Shown,
) -> (Vec<ArchiveRow>, Vec<Group>) {
    let filed = |spot: &Spot| !(spot.active || spot.pinned || spot.away);
    let mut projects: HashMap<PathBuf, Vec<(ArchiveRow, i64)>> = HashMap::new();
    let mut others = Vec::new();
    for (row, spot, dir) in chats {
        match filed(&spot) {
            true => projects.entry(dir).or_default().push((row, spot.last)),
            false => others.push((row, spot)),
        }
    }
    let mut projects: Vec<_> = projects.into_iter().collect();
    for (_, rows) in &mut projects {
        rows.sort_by_key(|(_, last)| last.saturating_neg())
    }
    let newest = |rows: &[(ArchiveRow, i64)]| rows.first().map_or(0, |(_, last)| *last);
    projects.sort_by(|a, b| newest(&b.1).cmp(&newest(&a.1)).then_with(|| a.0.cmp(&b.0)));

    let mut rows = arrange(others, now, shelf);
    let away = rows.iter().position(|r| matches!(r, ArchiveRow::Shelf(_)));
    let end = rows.split_off(away.unwrap_or(rows.len()));
    let mut groups = Vec::with_capacity(projects.len());
    for (dir, chats) in projects {
        let Shown { folded, whole } = shown(&dir);
        let project = groups.len();
        rows.push(ArchiveRow::Project(project));
        // A line that stands for one chat takes no less room than the chat.
        let few = match (folded, whole || chats.len() <= FEW + 1) {
            (true, _) => 0,
            (_, true) => chats.len(),
            _ => FEW,
        };
        rows.extend(chats[..few].iter().map(|(row, _)| *row));
        if !folded && few < chats.len() {
            rows.push(ArchiveRow::More(project, chats.len() - few))
        }
        groups.push(Group {
            dir,
            chats: chats.len(),
            open: !folded,
            made: false,
        })
    }
    rows.extend(end);
    (rows, groups)
}
/// Takes out the chats that lie in a folder of the user. What works or was put away stays
/// where it would be without one.
pub fn filed(
    mut chats: Vec<(ArchiveRow, Spot)>,
    folder: impl Fn(&ArchiveRow) -> Option<String>,
) -> (Vec<(ArchiveRow, Spot)>, Folders) {
    let mut folders = Folders::new();
    chats.retain(|(row, spot)| {
        if !spot.active
            && !spot.away
            && let Some(name) = folder(row)
        {
            folders.entry(name).or_default().push((*row, spot.last));
            return false;
        }
        true
    });
    (chats, folders)
}
/// The chats of each folder, with the time of their last message.
pub type Folders = std::collections::BTreeMap<String, Vec<(ArchiveRow, i64)>>;
/// Puts the folders below what is active and pinned.
pub fn with_folders(
    rows: &mut Vec<ArchiveRow>,
    groups: &mut Vec<Group>,
    folders: Folders,
    closed: &[String],
) {
    if folders.is_empty() {
        return;
    }
    let above = [Section::Active.title(), Section::Pinned.title()];
    let ends = |row: &ArchiveRow| match row {
        ArchiveRow::Group(title) => !above.contains(title),
        row => !row.chat(),
    };
    let at = rows.iter().position(ends).unwrap_or(rows.len());
    let mut new = Vec::new();
    for (name, mut chats) in folders {
        chats.sort_by_key(|(_, last)| last.saturating_neg());
        let open = super::series::shows(&name, closed);
        new.push(ArchiveRow::Project(groups.len()));
        groups.push(Group {
            dir: name.into(),
            chats: chats.len(),
            open,
            made: true,
        });
        if open {
            new.extend(chats.into_iter().map(|(row, _)| row))
        }
    }
    rows.splice(at..at, new);
}

/// "2dk" for a recent chat, "12 Ara" for an older one.
pub fn when(last: i64, now: i64) -> String {
    if time::day(now) - time::day(last) < 7 {
        return time::age(now - last);
    }
    let date = time::calendar(last);
    let mut parts = date.split(' ');
    let (day, month) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    format!("{day} {}", month.chars().take(3).collect::<String>())
}

/// Where a folder is, without its own name.
pub fn above(dir: &Path) -> String {
    dir.parent().map(short).unwrap_or_default()
}
/// The path of a folder, with "~" for the home folder.
pub fn short(dir: &Path) -> String {
    let home = huddlemux_core::model::home().map(std::path::PathBuf::from);
    match home.as_deref().and_then(|home| dir.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => dir.display().to_string(),
    }
}
pub fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .unwrap_or(dir.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = time::DAY;
    /// 10:40 in Turkey on 21 December 2026.
    const NOW: i64 = 1_797_838_800;

    fn idle(last: i64) -> Spot {
        Spot {
            active: false,
            waiting: false,
            pinned: false,
            away: false,
            last,
            rank: 0,
        }
    }
    fn placed(chats: &[Spot]) -> Vec<ArchiveRow> {
        let rows = chats
            .iter()
            .enumerate()
            .map(|(i, spot)| (ArchiveRow::Session(i), *spot))
            .collect();
        arrange(rows, NOW, false)
    }

    #[test]
    fn chats_are_filed_by_day_with_the_newest_first() {
        let _clock = time::pin(|_| time::ISTANBUL);
        use ArchiveRow::{Group, Session};
        let rows = placed(&[
            idle(NOW - 40 * DAY),
            idle(NOW - 3600),
            idle(NOW - DAY),
            idle(NOW - 60),
            idle(NOW - 6 * DAY),
            idle(NOW - 7 * DAY),
        ]);
        assert_eq!(
            rows,
            [
                Group("Bugün"),
                Session(3),
                Session(1),
                Group("Dün"),
                Session(2),
                Group("Son 7 gün"),
                Session(4),
                Group("Son 30 gün"),
                Session(5),
                Group("Daha eski"),
                Session(0),
            ]
        );
        assert!(placed(&[]).is_empty());
    }

    #[test]
    fn a_new_day_starts_at_local_midnight() {
        let _clock = time::pin(|_| time::ISTANBUL);
        // 00:10 in Turkey: ten minutes ago is today, twenty is yesterday.
        let now = NOW - 10 * 3600 - 30 * 60;
        assert_eq!(time::clock(now), "00:10");
        let today = time::day(now);
        assert_eq!(idle(now - 600).section(today), Section::Today);
        assert_eq!(idle(now - 1200).section(today), Section::Yesterday);
        // A clock running ahead must not hide a chat.
        assert_eq!(idle(now + DAY).section(today), Section::Today);
    }

    #[test]
    fn active_chats_come_first_and_do_not_trade_places() {
        let _clock = time::pin(|_| time::ISTANBUL);
        use ArchiveRow::{Group, Session};
        let working = |last| Spot {
            active: true,
            ..idle(last)
        };
        let waiting = Spot {
            waiting: true,
            ..working(NOW - 900)
        };
        let pinned = Spot {
            pinned: true,
            ..idle(NOW - 90 * DAY)
        };
        // The first one has the older event; the order stays as given.
        let rows = placed(&[idle(NOW), working(NOW - 500), working(NOW), waiting, pinned]);
        assert_eq!(
            rows,
            [
                Group("Etkin"),
                Session(3),
                Session(1),
                Session(2),
                Group("Sabitlenenler"),
                Session(4),
                Group("Bugün"),
                Session(0),
            ]
        );
        let busy_pin = Spot {
            pinned: true,
            ..working(NOW)
        };
        assert_eq!(placed(&[busy_pin])[0], Group("Etkin"));
    }

    #[test]
    fn put_away_chats_fold_into_one_line_at_the_end() {
        use ArchiveRow::{Group, Session, Shelf};
        let away = |last| Spot {
            away: true,
            pinned: true,
            ..idle(last)
        };
        let working = Spot {
            active: true,
            ..away(NOW)
        };
        let chats = [away(NOW - 90), idle(NOW - 90 * DAY), away(NOW), working];
        let rows = |shelf| {
            let rows = chats.iter().enumerate();
            let rows = rows.map(|(i, spot)| (Session(i), *spot)).collect();
            arrange(rows, NOW, shelf)
        };
        let folded = [
            Group("Etkin"),
            Session(3),
            Group("Daha eski"),
            Session(1),
            Shelf(2),
        ];
        assert_eq!(rows(false), folded);
        assert_eq!(rows(true)[..5], folded);
        assert_eq!(rows(true)[5..], [Session(2), Session(0)]);
    }

    #[test]
    fn chats_can_stand_under_their_projects() {
        use ArchiveRow::{Group, More, Project, Session, Shelf};
        let chat = |i: usize, dir: &str, spot: Spot| (Session(i), spot, PathBuf::from(dir));
        let mut chats = vec![
            chat(0, "/isler/kargo", idle(NOW - 9 * DAY)),
            chat(1, "/isler/rapor", idle(NOW - DAY)),
            chat(2, "/isler/kargo", idle(NOW - 60)),
            chat(
                3,
                "/isler/rapor",
                Spot {
                    active: true,
                    ..idle(NOW)
                },
            ),
            chat(
                4,
                "/isler/kargo",
                Spot {
                    pinned: true,
                    ..idle(NOW)
                },
            ),
            chat(
                5,
                "/isler/eski",
                Spot {
                    away: true,
                    ..idle(NOW)
                },
            ),
        ];
        let all = |_: &Path| Shown::default();
        let (rows, groups) = by_project(chats.clone(), NOW, false, all);
        let above = [
            Group("Etkin"),
            Session(3),
            Group("Sabitlenenler"),
            Session(4),
        ];
        assert_eq!(rows[..4], above);
        let kargo = [Project(0), Session(2), Session(0)];
        assert_eq!(rows[4..7], kargo);
        assert_eq!(rows[7..], [Project(1), Session(1), Shelf(1)]);
        let named = groups.iter().map(|g| (g.dir.to_str().unwrap(), g.chats));
        assert!(named.eq([("/isler/kargo", 2), ("/isler/rapor", 1)]));

        // A long one shows its newest, and a folded one nothing.
        chats.extend((6..16).map(|i| chat(i, "/isler/kargo", idle(NOW - i as i64 * DAY))));
        let folded = |dir: &Path| Shown {
            folded: dir.ends_with("rapor"),
            ..Default::default()
        };
        let (rows, groups) = by_project(chats.clone(), NOW, true, folded);
        let kargo = [Session(2), Session(6), Session(7), Session(8), Session(0)];
        assert_eq!(rows[5..10], kargo);
        assert_eq!(rows[10..], [More(0, 7), Project(1), Shelf(1), Session(5)]);
        assert_eq!((groups[0].open, groups[1].open), (true, false));
        let whole = |_: &Path| Shown {
            whole: true,
            ..Default::default()
        };
        let rows = by_project(chats, NOW, false, whole).0;
        assert!(!rows.iter().any(|r| matches!(r, More(..))));
        assert_eq!(rows.len(), 4 + 13 + 2 + 1);
        assert!(by_project(vec![], NOW, false, whole).0.is_empty());
    }

    #[test]
    fn folders_stand_below_the_pinned_chats_and_can_be_closed() {
        use ArchiveRow::{Group, Project, Session};
        let (pinned, active, away) = (
            Spot {
                pinned: true,
                ..idle(NOW)
            },
            Spot {
                active: true,
                ..idle(NOW)
            },
            Spot {
                away: true,
                ..idle(NOW)
            },
        );
        let chats = [idle(NOW), pinned, idle(NOW - 9), active, idle(NOW), away];
        let chats = chats.iter().enumerate();
        let chats = chats.map(|(i, spot)| (Session(i), *spot)).collect();
        let folder = |row: &ArchiveRow| matches!(row, Session(2..)).then(|| "Müşteri".into());
        let (others, folders) = filed(chats, folder);
        let rows = arrange(others, NOW, false);
        let show = |closed: &[String]| {
            let (mut rows, mut groups) = (rows.clone(), Vec::new());
            with_folders(&mut rows, &mut groups, folders.clone(), closed);
            (rows, groups)
        };
        let (rows, groups) = show(&[]);
        assert_eq!(
            rows[..4],
            [
                Group("Etkin"),
                Session(3),
                Group("Sabitlenenler"),
                Session(1)
            ]
        );
        assert_eq!(rows[4..7], [Project(0), Session(4), Session(2)]);
        assert_eq!(rows[7..9], [Group("Bugün"), Session(0)]);
        assert!(groups[0].made && groups[0].chats == 2);
        assert_eq!(
            show(&["Müşteri".into()]).0[4..6],
            [Project(0), Group("Bugün")]
        );
    }

    #[test]
    fn older_chats_show_a_date_instead_of_an_age() {
        let _clock = time::pin(|_| time::ISTANBUL);
        assert_eq!(when(NOW - 120, NOW), "2dk");
        assert_eq!(when(NOW - 6 * DAY, NOW), "6g");
        assert_eq!(when(NOW - 9 * DAY, NOW), "12 Ara");
        assert_eq!(when(NOW - 122 * DAY, NOW), "21 Ağu");
    }

    #[test]
    fn a_drive_root_still_has_a_name() {
        assert_eq!(folder_name(Path::new("/isler/kargo takip")), "kargo takip");
        assert_eq!(folder_name(Path::new("/")), "/");
    }
}
