//! Files with a conflict. Git leaves both versions in the file, between marks, or only one of them
//! when the other side deleted it. Somebody chooses, and then the file counts as solved.
use super::patch::{inside, reached};
use super::run::{self, Place};
use super::{Path, PathBuf, Result};
use crate::{cache::hash, model::clean};
use std::{collections::HashMap, fs, ops::Range, sync::Arc};

/// Larger texts are solved in an editor.
const MOST: u64 = 32 * 1024 * 1024;
const CHANGED: &str = "Dosya bu arada değişti. Yeni haline bakıp tekrar seç.";
const SOLVED: &str = "Bu dosyada artık çakışma yok. Listeyi yenile.";

/// Which of the two versions stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// The one of HEAD. In a rebase that is the branch onto which the commits move.
    Here,
    There,
    /// First the one from here, then the other.
    Both,
}

/// What is known about a file with a conflict.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tear {
    /// Where both versions stand between marks: the lines of the first marks, counted from 1.
    pub places: Vec<u32>,
    /// A mark stands there without the others that belong to it.
    pub loose: bool,
    /// HEAD has a version of the file, and so has the other side.
    pub here: bool,
    pub there: bool,
    /// Something with this name is on disk.
    pub exists: bool,
    /// Git can put marks into it. A picture holds the version of HEAD instead.
    pub text: bool,
    /// What is on disk is neither of the two versions: somebody has worked on it since. Marks
    /// tell more, so this is known only for files that cannot have any.
    pub edited: bool,
    /// Tells whether it is still the same content.
    print: u64,
}
impl Tear {
    /// Nobody has to choose between two versions any more.
    pub fn whole(&self) -> bool {
        self.places.is_empty() && !self.loose
    }
}

/// A choice that was made. It can be taken back as long as nobody else writes to the file.
#[derive(Clone, Debug)]
pub struct Chosen {
    file: PathBuf,
    /// Tells whether the file is still as the choice left it.
    print: u64,
    /// What stands there now, and what stood there before.
    new: Range<usize>,
    old: Arc<[u8]>,
    /// Places where nobody has chosen yet.
    pub left: usize,
}
impl Chosen {
    pub fn undo(&self) -> Result<()> {
        let mut text = fs::read(&self.file).map_err(unread)?;
        if hash(&text) != self.print {
            return Err("Dosya bu arada değişti, seçim geri alınmadı.".into());
        }
        text.splice(self.new.clone(), self.old.iter().copied());
        fs::write(&self.file, &text).map_err(unwritten)
    }
}

/// What stands under a name.
enum Held {
    Nothing,
    /// A link, a folder or a binary file. Git puts no marks into these.
    Other,
    Text(Vec<u8>),
    Large,
}
fn unread(e: std::io::Error) -> String {
    format!("Dosya okunamadı. İznini kontrol et. {e}")
}
fn unwritten(e: std::io::Error) -> String {
    format!("Dosya yazılamadı. İznini ve diskteki yeri kontrol et. {e}")
}
fn held(root: &Path, path: &str) -> Result<Held> {
    inside(path)?;
    let file = root.join(path);
    let Ok(meta) = file.symlink_metadata() else {
        return Ok(Held::Nothing);
    };
    if !reached(root, path) {
        return Err(CHANGED.into());
    }
    if !meta.is_file() {
        return Ok(Held::Other);
    }
    let mut text = Vec::new();
    let read = fs::File::open(&file).and_then(|file| {
        use std::io::Read;
        file.take(MOST + 1).read_to_end(&mut text)
    });
    read.map_err(unread)?;
    // Git looks at the same part to tell a binary file.
    Ok(if text[..text.len().min(8000)].contains(&0) {
        Held::Other
    } else if text.len() as u64 > MOST {
        Held::Large
    } else {
        Held::Text(text)
    })
}

/// One conflict in a text, by the places of its parts.
#[derive(Debug, PartialEq, Eq)]
struct Spot {
    /// The line of its first mark.
    line: u32,
    /// From the first mark to the end of the last one.
    all: Range<usize>,
    here: Range<usize>,
    there: Range<usize>,
}
/// So many signs are in a row of a mark, unless a project wants another number.
pub(super) const ROW: usize = 7;
/// How long the marks are in those of these files that have another length than usual.
pub(super) fn rows(root: &Path, paths: &[&str]) -> Result<HashMap<String, usize>> {
    let mut git = run::local(root);
    git.args(["check-attr", "--stdin", "-z", "conflict-marker-size"]);
    let names: String = paths.iter().map(|path| format!("{path}\0")).collect();
    let answer = run::gather(&mut git, names.into_bytes())?;
    if answer.code != Some(0) {
        return Err(run::explain(&answer.err));
    }
    // The name of the file, that of the attribute, and its value.
    let told: Vec<_> = answer.out.split(|b| *b == 0).collect();
    let told = told.as_chunks().0.iter().filter_map(|[name, _, row]| {
        let row = std::str::from_utf8(row).ok()?.parse().ok()?;
        (row > 0).then(|| (String::from_utf8_lossy(name).into_owned(), row))
    });
    Ok(told.collect())
}
/// The sign of a line that Git writes around the versions. A longer row of the same signs is the
/// underline of a heading, or the conflict inside of another one.
pub fn mark(line: &[u8]) -> Option<u8> {
    mark_of(line, ROW)
}
/// The same where a mark has so many signs.
pub(super) fn mark_of(line: &[u8], size: usize) -> Option<u8> {
    let sign = *line.first()?;
    let row = line.iter().take_while(|b| **b == sign).count();
    let ends = line.get(row).is_none_or(u8::is_ascii_whitespace);
    (b"<|=>".contains(&sign) && row == size && ends).then_some(sign)
}
/// A conflict of which only the beginning was read.
struct Open {
    line: u32,
    first: Range<usize>,
    /// Where the version from here ends, and where the other one begins.
    here: Option<usize>,
    there: Option<usize>,
}
/// Every conflict of a text, and the marks that are left over.
fn spots(text: &[u8], size: usize) -> (Vec<Spot>, Vec<Range<usize>>) {
    let (mut found, mut loose) = (Vec::new(), Vec::new());
    let (mut open, mut at): (Option<Open>, usize) = (None, 0);
    for (number, line) in (1..).zip(text.split_inclusive(|b| *b == b'\n')) {
        let next = at + line.len();
        match (mark_of(line, size), &mut open) {
            (Some(b'<'), old) => {
                loose.extend(old.take().map(|o| o.first));
                *old = Some(Open {
                    line: number,
                    first: at..next,
                    here: None,
                    there: None,
                })
            }
            // The version that both sides come from. It is no choice.
            (Some(b'|'), Some(o)) if o.there.is_none() => {
                o.here.get_or_insert(at);
            }
            (Some(b'='), Some(o)) if o.there.is_none() => {
                o.here.get_or_insert(at);
                o.there = Some(next)
            }
            (Some(b'>'), old) => match old.take() {
                Some(Open {
                    line,
                    first,
                    here: Some(here),
                    there: Some(there),
                }) => found.push(Spot {
                    line,
                    all: first.start..next,
                    here: first.end..here,
                    there: there..at,
                }),
                half => {
                    loose.extend(half.map(|o| o.first));
                    loose.push(at..next)
                }
            },
            _ => {}
        }
        at = next
    }
    loose.extend(open.map(|o| o.first));
    (found, loose)
}
/// The lines of a text without their ends, which Git may turn around on the way to the disk.
fn lines(text: &[u8]) -> Vec<&[u8]> {
    let bare = |line: &'_ [u8]| {
        let end = line.iter().rev().take_while(|b| b"\r\n".contains(b));
        line.len() - end.count()
    };
    let all = text.split_inclusive(|b| *b == b'\n');
    all.map(|line| &line[..bare(line)]).collect()
}
/// The objects of both versions, that of HEAD first. One is missing when that side deleted the file.
type Both = [Option<String>; 2];
/// The conflicts that are left in a file, and whether there is a mark without its partners. What
/// one of the versions has already is a part of the text: a guide can show how a conflict looks.
fn left(root: &Path, path: &str, both: &Both, text: &[u8]) -> Result<(Vec<Spot>, bool)> {
    let size = rows(root, &[path])?.remove(path).unwrap_or(ROW);
    let (mut found, mut loose) = spots(text, size);
    if found.is_empty() && loose.is_empty() {
        return Ok((found, false));
    }
    for id in both.iter().flatten() {
        let blob = run::gather(run::local(root).args(["cat-file", "blob", id]), Vec::new())?;
        if blob.code != Some(0) || blob.cut {
            continue;
        }
        let known = lines(&blob.out);
        let marks = || (0..known.len()).filter(|&i| mark_of(known[i], size).is_some());
        let marks: Vec<usize> = marks().collect();
        if marks.is_empty() {
            continue;
        }
        let own = |part: &Range<usize>| {
            let part = lines(&text[part.clone()]);
            marks.iter().any(|&i| known[i..].starts_with(&part))
        };
        found.retain(|spot| !own(&spot.all));
        loose.retain(|line| !own(line))
    }
    Ok((found, !loose.is_empty()))
}

/// The versions that Git keeps of a file. None when the file has no conflict.
fn versions(root: &Path, path: &str) -> Result<Option<Both>> {
    let mut found: Option<Both> = None;
    let mut git = run::local(root);
    git.args(["ls-files", "--unmerged", "-z", "--", path]);
    run::records(&mut git, &mut |record| {
        let record = String::from_utf8_lossy(record);
        // "mode id stage", a tab and the name.
        if let Some((about, name)) = record.split_once('\t')
            && name == path
        {
            let both = found.get_or_insert_default();
            let mut about = about.split(' ').skip(1);
            let id = about.next().map(str::to_owned);
            match about.next() {
                Some("2") => both[0] = id,
                Some("3") => both[1] = id,
                _ => {}
            }
        }
        true
    })?;
    Ok(found)
}

/// Looks at a file from the list of changes that has a conflict. Whoever shows it to somebody
/// looks first and reads the patch after that: then a choice cannot hit a newer text unseen.
pub fn look(dir: &Path, path: &str) -> Result<Tear> {
    let root = Place::find(dir)?.root;
    let held = held(&root, path)?;
    let both = versions(&root, path)?.ok_or(SOLVED)?;
    let mut tear = Tear {
        here: both[0].is_some(),
        there: both[1].is_some(),
        exists: !matches!(held, Held::Nothing),
        text: matches!(held, Held::Text(_) | Held::Large),
        ..Tear::default()
    };
    if tear.exists && (!tear.text || tear.here != tear.there) {
        tear.edited = !own(&root, path, &both)?
    }
    match held {
        Held::Text(text) => {
            let (spots, loose) = left(&root, path, &both, &text)?;
            tear.places = spots.iter().map(|spot| spot.line).collect();
            (tear.loose, tear.print) = (loose, hash(&text))
        }
        Held::Large => tear.loose = true,
        _ => {}
    }
    Ok(tear)
}

/// Puts what stays in the place of the conflict that begins in this line. The rest of the file
/// remains byte for byte.
pub fn choose(dir: &Path, path: &str, line: u32, keep: Keep, seen: &Tear) -> Result<Chosen> {
    let root = Place::find(dir)?.root;
    let Held::Text(text) = held(&root, path)? else {
        return Err(CHANGED.into());
    };
    if hash(&text) != seen.print {
        return Err(CHANGED.into());
    }
    let both = versions(&root, path)?.ok_or(SOLVED)?;
    let spots = left(&root, path, &both, &text)?.0;
    let spot = spots.iter().find(|s| s.line == line).ok_or(CHANGED)?;
    let mut kept = Vec::new();
    if keep != Keep::There {
        kept.extend_from_slice(&text[spot.here.clone()])
    }
    if keep != Keep::Here {
        kept.extend_from_slice(&text[spot.there.clone()])
    }
    let (from, len) = (spot.all.start, kept.len());
    let mut whole = text.clone();
    let old: Vec<u8> = whole.splice(spot.all.clone(), kept).collect();
    let file = root.join(path);
    // In place: the file keeps its rights and its links. Git still has both versions.
    fs::write(&file, &whole).map_err(unwritten)?;
    Ok(Chosen {
        print: hash(&whole),
        new: from..from + len,
        old: old.into(),
        left: spots.len() - 1,
        file,
    })
}

/// The file counts as solved, just as it is on disk now.
pub fn solve(dir: &Path, path: &str) -> Result<String> {
    let root = Place::find(dir)?.root;
    let both = versions(&root, path)?.ok_or(SOLVED)?;
    let held = held(&root, path)?;
    if matches!(held, Held::Large) {
        return Err("Dosya çok büyük, içinde çakışma işareti kalıp kalmadığına bakılamadı. Çözdüysen terminalde git add ile işaretle.".into());
    }
    let torn = match &held {
        Held::Text(text) => left(&root, path, &both, text)?,
        _ => Default::default(),
    };
    if !torn.0.is_empty() || torn.1 {
        return Err(format!(
            "{} içinde hâlâ çakışma işareti var. Kalacak satırları seç ya da dosyayı düzenle.",
            clean(path)
        ));
    }
    run::feed(
        run::local(&root).args(["add", "--all", "--", path]),
        Vec::new(),
    )?;
    Ok(format!("{} çözüldü.", clean(path)))
}
/// Whether the file is one of the two versions.
fn own(root: &Path, path: &str, both: &Both) -> Result<bool> {
    let meta = root.join(path).symlink_metadata();
    if !meta.is_ok_and(|m| m.is_file()) {
        return Ok(false);
    }
    let own = run::text(root, &["hash-object", "--", path])?;
    Ok(both.contains(&Some(own)))
}
/// Refuses when the file holds something that neither side has: it would be lost.
fn known(root: &Path, path: &str) -> Result<()> {
    let both = versions(root, path)?.ok_or(SOLVED)?;
    if matches!(held(root, path)?, Held::Nothing) {
        return Ok(());
    }
    let meta = root.join(path).symlink_metadata();
    if !meta.is_ok_and(|m| m.is_file()) {
        return Err("Bu normal bir dosya değil. Terminalde çöz.".into());
    }
    if own(root, path, &both)? {
        return Ok(());
    }
    Err(format!(
        "{} içinde iki tarafta da olmayan düzenlemeler var, bu yüzden dokunulmadı. Gerekmiyorsa dosyayı kendin sil, sonra çözüldü olarak işaretle.",
        clean(path)
    ))
}
/// Solves the conflict of a file without marks, such as a picture: one of the versions stays.
pub fn take(dir: &Path, path: &str, keep: Keep) -> Result<String> {
    let root = Place::find(dir)?.root;
    known(&root, path)?;
    let side = match keep {
        Keep::Here => "--ours",
        Keep::There => "--theirs",
        Keep::Both => return Err("Bu dosyada iki hal birlikte duramaz.".into()),
    };
    let args = ["checkout", "--quiet", side, "--", path];
    run::feed(run::local(&root).args(args), Vec::new())?;
    solve(dir, path)
}
/// Solves a conflict in which one side deleted the file: it goes.
pub fn drop(dir: &Path, path: &str) -> Result<String> {
    let root = Place::find(dir)?.root;
    known(&root, path)?;
    run::feed(
        run::local(&root).args(["rm", "--quiet", "--", path]),
        Vec::new(),
    )?;
    Ok(format!("{} silindi, çakışması çözüldü.", clean(path)))
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{ODD, Repo};
    use super::*;

    /// Git makes one conflict of two that are close to each other.
    const FAR: &str = "3\n4\n5\n6\n7\n";
    /// `main` and `yan` have changed the same lines of a.txt, and one has deleted alt/b.txt.
    fn torn() -> Repo {
        let r = Repo::new();
        r.write("a.txt", &format!("baş\nbir\niki\n{FAR}son\n"));
        r.commit("sekiz satır");
        r.git(&["switch", "-q", "-c", "yan"]);
        r.write("a.txt", &format!("baş\nyan bir\nyan iki\n{FAR}yan son\n"));
        r.write("alt/b.txt", "bir\nyan\nüç\n");
        r.commit("yan");
        r.git(&["switch", "-q", "main"]);
        r.write("a.txt", &format!("baş\nana bir\niki\n{FAR}ana son\n"));
        r.remove("alt/b.txt");
        r.commit("ana");
        assert!(r.try_git(&["merge", "yan"]).is_err());
        r
    }
    fn short(tear: &Tear) -> (&[u32], bool, bool, bool, bool) {
        (&tear.places, tear.loose, tear.here, tear.there, tear.exists)
    }

    #[test]
    fn a_choice_takes_the_place_of_one_conflict_and_can_be_taken_back() {
        let r = torn();
        let tear = look(&r.dir, "a.txt").unwrap();
        assert_eq!(short(&tear), (&[2, 14][..], false, true, true, true));
        let whole = r.read("a.txt");
        assert!(solve(&r.dir, "a.txt").unwrap_err().contains("hâlâ"));
        // The conflict is where it was, but one of its versions is another one by now.
        r.write("a.txt", &whole.replace("yan iki", "yan iki buçuk"));
        let late = choose(&r.dir, "a.txt", 2, Keep::There, &tear).unwrap_err();
        assert!(late.contains("bu arada değişti"), "{late}");
        r.write("a.txt", &whole);

        assert!(choose(&r.dir, "a.txt", 3, Keep::There, &tear).is_err());
        let first = choose(&r.dir, "a.txt", 2, Keep::There, &tear).unwrap();
        assert_eq!(first.left, 1);
        let text = r.read("a.txt");
        let chosen = format!("baş\nyan bir\nyan iki\n{FAR}<<<<<<< HEAD\nana son\n");
        assert!(text.starts_with(&chosen), "{text}");
        // What the page showed is old now.
        let late = choose(&r.dir, "a.txt", 2, Keep::Here, &tear).unwrap_err();
        assert!(late.contains("bu arada değişti"), "{late}");
        assert_eq!(r.read("a.txt"), text);
        first.undo().unwrap();
        assert_eq!(r.read("a.txt"), whole);
        assert!(first.undo().is_err(), "it is not as the choice left it");

        choose(&r.dir, "a.txt", 2, Keep::Here, &tear).unwrap();
        let tear = look(&r.dir, "a.txt").unwrap();
        let last = choose(&r.dir, "a.txt", tear.places[0], Keep::Both, &tear).unwrap();
        assert_eq!(last.left, 0);
        let both = format!("baş\nana bir\niki\n{FAR}ana son\nyan son\n");
        assert_eq!(r.read("a.txt"), both);
        let tear = look(&r.dir, "a.txt").unwrap();
        assert!(tear.whole());
        // Somebody has gone on in an editor.
        r.write("a.txt", "baş\nelle\n");
        assert!(last.undo().is_err());
        assert_eq!(r.read("a.txt"), "baş\nelle\n");
        assert_eq!(solve(&r.dir, "a.txt").unwrap(), "a.txt çözüldü.");
        assert_eq!(r.git(&["show", ":a.txt"]), "baş\nelle");
        assert_eq!(look(&r.dir, "a.txt"), Err(SOLVED.into()));
        assert_eq!(solve(&r.dir, "a.txt"), Err(SOLVED.into()));
    }

    #[test]
    fn a_file_that_one_side_deleted_stays_or_goes() {
        let r = torn();
        let tear = look(&r.dir, "alt/b.txt").unwrap();
        assert_eq!(short(&tear), (&[][..], false, false, true, true));
        // A folder is no name for the files in it.
        assert_eq!(look(&r.dir, "alt"), Err(SOLVED.into()));
        assert_eq!(drop(&r.dir, "alt"), Err(SOLVED.into()));
        assert!(!tear.edited);
        // Nobody else has these words.
        r.write("alt/b.txt", "bir\nyan\nbenim\n");
        assert!(look(&r.dir, "alt/b.txt").unwrap().edited);
        let kept = drop(&r.dir, "alt/b.txt").unwrap_err();
        assert!(kept.contains("dokunulmadı"), "{kept}");
        assert!(r.path("alt/b.txt").exists());
        r.write("alt/b.txt", "bir\nyan\nüç\n");
        assert!(drop(&r.dir, "alt/b.txt").unwrap().contains("silindi"));
        assert!(!r.path("alt/b.txt").exists());
        assert_eq!(r.git(&["ls-files", "-u", "--", "alt"]), "");

        let r = torn();
        assert!(solve(&r.dir, "alt/b.txt").is_ok());
        assert_eq!(r.git(&["ls-files", "--", "alt"]), "alt/b.txt");
        // Deleted by hand and then marked.
        let r = torn();
        r.remove("alt/b.txt");
        assert!(!look(&r.dir, "alt/b.txt").unwrap().exists);
        assert!(solve(&r.dir, "alt/b.txt").is_ok());
        assert_eq!(r.git(&["ls-files", "--", "alt"]), "");
    }

    #[test]
    fn one_of_two_pictures_stays() {
        let r = Repo::new();
        let draw = |words: &str| fs::write(r.path("logo.png"), format!("\0{words}")).unwrap();
        draw("ilk");
        r.commit("logo");
        r.git(&["switch", "-q", "-c", "yan"]);
        draw("yan");
        r.commit("yan");
        r.git(&["switch", "-q", "main"]);
        draw("ana");
        r.commit("ana");
        let merge = || assert!(r.try_git(&["merge", "yan"]).is_err());
        merge();
        let tear = look(&r.dir, "logo.png").unwrap();
        assert!(!tear.text && tear.whole() && tear.here && tear.there && !tear.edited);
        assert_eq!(
            take(&r.dir, "logo.png", Keep::There).unwrap(),
            "logo.png çözüldü."
        );
        assert_eq!(r.read("logo.png"), "\0yan");
        r.git(&["merge", "--abort"]);
        merge();
        take(&r.dir, "logo.png", Keep::Here).unwrap();
        assert_eq!(r.read("logo.png"), "\0ana");
        r.git(&["merge", "--abort"]);
        merge();
        draw("elle");
        assert!(look(&r.dir, "logo.png").unwrap().edited);
        let kept = take(&r.dir, "logo.png", Keep::There).unwrap_err();
        assert!(kept.contains("dokunulmadı"), "{kept}");
        assert_eq!(r.read("logo.png"), "\0elle");
        assert!(solve(&r.dir, "logo.png").is_ok());
    }

    #[test]
    fn odd_names_and_other_styles_work_the_same() {
        let r = Repo::empty();
        r.git(&["config", "merge.conflictStyle", "diff3"]);
        r.write(ODD, "bir\r\niki\r\n");
        r.commit("ilk");
        r.git(&["switch", "-q", "-c", "yan"]);
        r.write(ODD, "bir\r\nyan\r\n");
        r.commit("yan");
        r.git(&["switch", "-q", "main"]);
        r.write(ODD, "bir\r\nana\r\n");
        r.commit("ana");
        assert!(r.try_git(&["merge", "yan"]).is_err());
        assert!(r.read(ODD).contains("|||||||"));
        let tear = look(&r.dir, ODD).unwrap();
        assert_eq!(tear.places, [2]);
        let both = choose(&r.dir, ODD, 2, Keep::Both, &tear).unwrap();
        let text = r.read(ODD);
        both.undo().unwrap();
        assert_eq!(look(&r.dir, ODD).unwrap(), tear);
        choose(&r.dir, ODD, 2, Keep::Both, &tear).unwrap();
        assert_eq!(r.read(ODD), text);
        assert_eq!(r.read(ODD), "bir\r\nana\r\nyan\r\n");
        solve(&r.dir, ODD).unwrap();
        assert_eq!(r.git(&["diff", "--name-only", "--diff-filter=U"]), "");
        for name in ["../dışarı.txt", ".git/config", ""] {
            assert!(look(&r.dir, name).is_err() && solve(&r.dir, name).is_err());
        }
    }

    /// Somebody put a link in the place of the folder. What lies behind it is not of this project.
    #[cfg(unix)]
    #[test]
    fn nothing_is_written_through_a_link() {
        let r = Repo::new();
        r.git(&["switch", "-q", "-c", "yan"]);
        r.write("alt/b.txt", "bir\nyan\nüç\n");
        r.commit("yan");
        r.git(&["switch", "-q", "main"]);
        r.write("alt/b.txt", "bir\nana\nüç\n");
        r.commit("ana");
        assert!(r.try_git(&["merge", "yan"]).is_err());
        let tear = look(&r.dir, "alt/b.txt").unwrap();
        let away = r.beside("başka");
        fs::rename(r.path("alt"), &away).unwrap();
        std::os::unix::fs::symlink(&away, r.path("alt")).unwrap();
        let text = r.read("alt/b.txt");
        assert!(look(&r.dir, "alt/b.txt").is_err());
        assert!(choose(&r.dir, "alt/b.txt", tear.places[0], Keep::Here, &tear).is_err());
        assert!(take(&r.dir, "alt/b.txt", Keep::Here).is_err());
        assert_eq!(r.read("alt/b.txt"), text);
    }

    #[test]
    fn an_example_of_a_conflict_is_a_part_of_the_text() {
        let r = Repo::empty();
        let guide = "<<<<<<< x\nörnek\n=======\nbaşka\n>>>>>>> y\n>>>>>>> alıntı\n4\n5\n6\n7\n";
        let write = |last: &str| r.write("a.md", &format!("{guide}{last}\n"));
        write("bir");
        r.commit("ilk");
        r.git(&["switch", "-q", "-c", "yan"]);
        write("yan");
        r.commit("yan");
        r.git(&["switch", "-q", "main"]);
        write("ana");
        r.commit("ana");
        assert!(r.try_git(&["merge", "yan"]).is_err());
        let tear = look(&r.dir, "a.md").unwrap();
        assert_eq!((&tear.places[..], tear.loose), (&[11][..], false));
        assert!(choose(&r.dir, "a.md", 1, Keep::There, &tear).is_err());
        let chosen = choose(&r.dir, "a.md", 11, Keep::There, &tear).unwrap();
        assert_eq!((chosen.left, r.read("a.md")), (0, format!("{guide}yan\n")));
        assert!(look(&r.dir, "a.md").unwrap().whole());
        // Somebody has deleted too little.
        r.write("a.md", &format!("{guide}<<<<<<< HEAD\nana\n"));
        assert!(look(&r.dir, "a.md").unwrap().loose);
        assert!(solve(&r.dir, "a.md").unwrap_err().contains("hâlâ"));
        write("ana");
        assert!(solve(&r.dir, "a.md").is_ok());

        // Both have changed the example itself.
        let r = Repo::empty();
        let write = |line: &str| r.write("a.md", &guide.replace("örnek", line));
        write("örnek");
        r.commit("ilk");
        r.git(&["switch", "-q", "-c", "yan"]);
        write("yan");
        r.commit("yan");
        r.git(&["switch", "-q", "main"]);
        write("ana");
        r.commit("ana");
        assert!(r.try_git(&["merge", "yan"]).is_err());
        let tear = look(&r.dir, "a.md").unwrap();
        assert_eq!((&tear.places[..], tear.loose), (&[2][..], false));
        choose(&r.dir, "a.md", 2, Keep::Here, &tear).unwrap();
        assert_eq!(r.read("a.md"), guide.replace("örnek", "ana"));
        assert!(solve(&r.dir, "a.md").is_ok());
    }

    #[test]
    fn marks_of_another_length_are_marks_as_well() {
        let r = Repo::empty();
        r.write(".gitattributes", "*.md conflict-marker-size=12\n");
        let write = |line: &str| r.write("a.md", &format!("Başlık\n=======\n{line}\n"));
        write("bir");
        r.commit("ilk");
        r.git(&["switch", "-q", "-c", "yan"]);
        write("yan");
        r.commit("yan");
        r.git(&["switch", "-q", "main"]);
        write("ana");
        r.commit("ana");
        assert!(r.try_git(&["merge", "yan"]).is_err());
        assert!(r.read("a.md").contains("\n<<<<<<<<<<<< HEAD\n"));
        let tear = look(&r.dir, "a.md").unwrap();
        assert_eq!((&tear.places[..], tear.loose), (&[3][..], false));
        assert!(solve(&r.dir, "a.md").unwrap_err().contains("hâlâ"));
        // The look before a commit finds them too.
        let found = super::super::check(&r.dir, Some("a.md")).unwrap().findings;
        assert!(found.iter().any(|f| f.rank() == 0), "{found:?}");
        choose(&r.dir, "a.md", 3, Keep::There, &tear).unwrap();
        assert_eq!(r.read("a.md"), "Başlık\n=======\nyan\n");
        assert!(solve(&r.dir, "a.md").is_ok());
    }

    #[test]
    fn marks_without_their_partners_are_no_choice() {
        let all = |text: &str| {
            let (spots, loose) = spots(text.as_bytes(), ROW);
            let part = |r: &Range<usize>| text[r.clone()].to_owned();
            let spots = spots.iter().map(|s| (part(&s.here), part(&s.there)));
            (spots.collect::<Vec<_>>(), !loose.is_empty())
        };
        assert_eq!(all("Başlık\n=======\n>>>>>>>> alıntı\n"), (vec![], false));
        assert_eq!(all("a\n<<<<<<< HEAD\nb\n"), (vec![], true));
        assert_eq!(all("a\n>>>>>>> yan\nb\n"), (vec![], true));
        assert_eq!(all("<<<<<<< x\na\n>>>>>>> yan\n"), (vec![], true));
        let two = "<<<<<<< x\n<<<<<<< x\na\n=======\n=======\nb\n>>>>>>> yan";
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(all(two), (vec![pair("a\n", "=======\nb\n")], true));
        // Nothing stands on one side.
        let empty = "<<<<<<< x\n=======\nb\n>>>>>>> yan\n";
        assert_eq!(all(empty), (vec![pair("", "b\n")], false));
        // A merge of two older merges has a smaller conflict inside of its own.
        let inner = "<<<<<<< x\na\n||||||| b\n<<<<<<<<< o\ne\n=========\nf\n>>>>>>>>> o\n=======\nc\n>>>>>>> y\n";
        assert_eq!(all(inner), (vec![pair("a\n", "c\n")], false));
    }
}
