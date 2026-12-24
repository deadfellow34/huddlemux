//! The folders of this account that have chats, for whoever sits here or has full SSH
//! rights. The bridge never comes this way: a key that is good for `ortak remote stdio`
//! only neither learns the name of a folder that is not open nor opens one.
use super::bridge::{
    self, Root,
    chats::{report, shown},
};
use crate::{cache, index::Index, json::quote};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

const CHANGED: &str = "Klasör listesi bu arada değişti. Listeyi yenileyip yeniden seç.";
const NONE: &str = "Hangi klasörün açılacağını yaz: huddlemux remote allow --id KİMLİK. Kimlikleri huddlemux remote folders gösterir.";

pub struct Folder {
    /// Stands for the path where a command cannot carry it.
    pub id: String,
    pub dir: PathBuf,
    pub chats: usize,
    pub last: i64,
    /// Its id for the bridge, None while it is not open.
    pub project: Option<String>,
}
impl Folder {
    fn encode(&self) -> String {
        format!(
            r#"{{"id":{},"dir":{},"chats":{},"last":{},"open":{},"project":{}}}"#,
            quote(&self.id),
            quote(&self.dir.to_string_lossy()),
            self.chats,
            self.last,
            self.project.is_some(),
            quote(self.project.as_deref().unwrap_or_default())
        )
    }
}
fn id(dir: &Path) -> String {
    format!("{:016x}", cache::hash(dir))
}
/// The last used ones first, no more than can be open.
fn of(index: &Index, roots: &[Root]) -> Vec<Folder> {
    let report = report(index);
    let mut all: Vec<Folder> = Vec::new();
    let mut places: HashMap<PathBuf, usize> = HashMap::new();
    for (dir, _, chat) in shown(&report) {
        if let Some(&i) = places.get(&dir) {
            all[i].chats += 1;
            continue;
        }
        if all.len() == bridge::ROOTS || !bridge::fits(&dir) {
            continue;
        }
        places.insert(dir.clone(), all.len());
        all.push(Folder {
            id: id(&dir),
            dir,
            chats: 1,
            last: chat.last,
            project: None,
        })
    }
    mark(&mut all, roots);
    all
}
fn mark(all: &mut [Folder], roots: &[Root]) {
    for f in all {
        let open = roots.iter().find(|r| r.dir == f.dir);
        f.project = open.map(|r| r.id.clone())
    }
}
/// Only a folder that is meant by its id and by no other one's.
fn chosen(all: &[Folder], ids: &[String]) -> Result<Vec<PathBuf>, String> {
    let one = |id: &String| {
        let mut same = all.iter().filter(|f| f.id == *id);
        let found = same.next().filter(|_| same.next().is_none());
        found.map(|f| f.dir.clone()).ok_or(CHANGED.to_owned())
    };
    ids.iter().map(one).collect()
}
pub fn list() -> Result<Vec<Folder>, String> {
    let mut index = Index::new()?;
    index.preview();
    Ok(of(&index, &bridge::roots()?))
}
/// Opens folders of the list as it is now, and gives it back.
pub fn open(ids: &[String]) -> Result<Vec<Folder>, String> {
    if ids.is_empty() {
        return Err(NONE.into());
    }
    let mut all = list()?;
    // Each one goes to the top, so the first that was asked for comes last.
    for dir in chosen(&all, ids)?.iter().rev() {
        bridge::register(dir, true)?;
    }
    mark(&mut all, &bridge::roots()?);
    Ok(all)
}
/// One line for a program.
pub fn encode(all: &[Folder]) -> String {
    let rows: Vec<_> = all.iter().map(Folder::encode).collect();
    format!(
        r#"{{"v":1,"version":"{}","folders":[{}]}}"#,
        env!("CARGO_PKG_VERSION"),
        rows.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{json, remote::bridge::chats::tests::Place};

    #[test]
    fn every_folder_with_chats_is_listed_once_with_the_last_used_one_on_top() {
        let p = Place::new("folders", &["açık", "kapalı", "silinmiş"]);
        let index = Index::of(vec![
            p.log("açık", "a", 10),
            p.log("kapalı", "b", 20),
            p.log("kapalı", "c", 30),
            p.log("silinmiş", "d", 40),
        ]);
        std::fs::remove_dir_all(p.0.join("silinmiş")).unwrap();
        let all = of(&index, &[p.root("açık", 'a')]);
        let rows = all.iter().map(|f| (f.chats, f.last, f.project.is_some()));
        let rows: Vec<_> = rows.collect();
        assert_eq!(rows, [(2, 30, false), (1, 10, true)]);
        assert_eq!(all[0].dir, p.0.join("kapalı"));
        assert!(all.iter().all(|f| f.id.len() == 16));
        let text = encode(&all);
        let v = json::parse(text.as_bytes()).unwrap();
        let row = &v["folders"].items()[1];
        assert_eq!(row["project"].text(), "a".repeat(24));
        assert!(row["open"].yes() && !text.contains('\n'));
    }
    #[test]
    fn a_folder_is_opened_by_an_id_of_the_list_and_by_nothing_else() {
        let p = Place::new("chosen", &["bir", "iki"]);
        let index = Index::of(vec![p.log("bir", "a", 10), p.log("iki", "b", 20)]);
        let mut all = of(&index, &[]);
        let ids: Vec<_> = all.iter().map(|f| f.id.clone()).collect();
        assert_eq!(
            chosen(&all, &ids).unwrap(),
            [p.0.join("iki"), p.0.join("bir")]
        );
        for wrong in [
            p.0.join("bir").display().to_string(),
            "..".into(),
            "0".repeat(16),
        ] {
            assert_eq!(chosen(&all, &[ids[0].clone(), wrong]).unwrap_err(), CHANGED);
        }
        // Two that share an id cannot be told apart.
        all[1].id = ids[0].clone();
        assert!(chosen(&all, &ids[..1]).is_err());
    }
}
