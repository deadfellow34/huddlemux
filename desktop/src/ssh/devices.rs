//! The list of the computers that were reached before. Every window changes the
//! file itself, by one computer at a time.
use super::Profile;
use crate::{
    platform::keeps,
    shared::{self, Changes},
};
use huddlemux_core::system;
use serde_json::{Value, json};
use std::path::Path;

const NAME: &str = "ssh-devices.json";
/// More than the list can have.
const MOST: usize = 128 * 1024;
/// So many former addresses of a computer are known.
pub(super) const BEFORE: usize = 4;
static EDITS: Changes<Edit> = Changes::new();

#[derive(Clone, PartialEq)]
pub(super) enum Edit {
    /// It was connected to and comes first. It takes the place of the one with
    /// this id, if one is given.
    Front(Profile, Option<String>),
    /// It was changed and stays where it is, in place of the one with this id.
    Put(Profile, String),
    Forget(String),
}
impl Edit {
    pub fn apply(&self, all: &mut Vec<Profile>) {
        let (new, old, place) = match self {
            Self::Forget(id) => return all.retain(|p| p.id() != *id),
            Self::Front(new, old) => (new, old.as_ref(), 0),
            Self::Put(new, old) => {
                let place = all.iter().position(|p| p.id() == *old);
                (new, Some(old), place.unwrap_or(0))
            }
        };
        let id = new.id();
        let same = |p: &Profile| p.id() == id || Some(&p.id()) == old;
        let known = all.iter().filter(|p| same(p)).flat_map(|p| &p.before);
        let mut before: Vec<String> = Vec::new();
        for old in old.into_iter().chain(known) {
            if *old != id && !before.contains(old) {
                before.push(old.clone())
            }
        }
        before.truncate(BEFORE);
        all.retain(|p| !same(p));
        // Another computer may have got one of these addresses.
        for p in all.iter_mut() {
            p.before.retain(|old| *old != id && !before.contains(old))
        }
        let new = Profile {
            before,
            ..new.clone()
        };
        all.insert(place.min(all.len()), new)
    }
}
fn read_in(home: &Path) -> Result<Vec<Profile>, String> {
    let text = shared::text(&home.join(NAME)).map_err(|e| format!("{NAME} okunamadı. {e}"))?;
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    let list = || serde_json::from_slice::<Vec<Value>>(&text).ok();
    let broken = || format!("{NAME} bozuk. Huddlemux bu dosyaya dokunmaz, düzelt ya da taşı.");
    let list = (text.len() <= MOST).then(list).flatten();
    Ok(Profile::decode(&list.ok_or_else(broken)?))
}
fn store(home: &Path, edits: &[Edit]) -> Result<Vec<Profile>, String> {
    system::private(home).map_err(|_| "Cihaz dizini oluşturulamadı.")?;
    let _lock = shared::hold(home, "ssh-devices")?;
    let mut all = read_in(home)?;
    edits.iter().for_each(|edit| edit.apply(&mut all));
    let list: Vec<_> = all.iter().map(Profile::encode).collect();
    system::atomic(&home.join(NAME), json!(list).to_string().as_bytes())
        .map_err(|_| "Cihaz kaydedilemedi.")?;
    Ok(all)
}
/// Hands over a change. `save` writes it.
pub(super) fn hand_over(edit: Edit) {
    if keeps() {
        EDITS.add(edit)
    }
}
/// Writes what was handed over, and gives the list as it stands in the file now.
/// None when nothing had to be written.
pub(super) fn save() -> Result<Option<Vec<Profile>>, String> {
    EDITS.write(|all| store(&system::own()?, all))
}
/// The list of the file, after everything that was changed here is in it.
pub(crate) fn read() -> Result<Vec<Profile>, String> {
    save()?;
    read_in(&system::own()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::Home;
    use std::fs;

    fn computer(name: &str) -> Profile {
        Profile {
            name: name.into(),
            host: name.to_ascii_lowercase(),
            user: "deniz".into(),
            ..Profile::default()
        }
    }
    fn names(all: &[Profile]) -> Vec<&str> {
        all.iter().map(|p| p.name.as_str()).collect()
    }
    #[test]
    fn two_windows_change_the_same_list() {
        let home = Home::new("devices");
        let add = |name| Edit::Front(computer(name), None);
        store(&home.0, &[add("Depo"), add("Ev"), add("Ofis")]).unwrap();
        assert_eq!(names(&read_in(&home.0).unwrap()), ["Ofis", "Ev", "Depo"]);
        // One window forgets a computer that the other one still shows, and that one
        // renames another.
        store(&home.0, &[Edit::Forget(computer("Ofis").id())]).unwrap();
        let mut ev = computer("Ev");
        ev.name = "Evdeki".into();
        let all = store(&home.0, &[Edit::Put(ev.clone(), ev.id())]).unwrap();
        assert_eq!(names(&all), ["Evdeki", "Depo"]);
        // It was connected to: it comes first, with its last project.
        let mut depo = computer("Depo");
        depo.last = "proje".into();
        let all = store(&home.0, &[Edit::Front(depo, None)]).unwrap();
        assert_eq!(names(&all), ["Depo", "Evdeki"]);
        assert_eq!(read_in(&home.0).unwrap()[0].last, "proje");
    }
    /// What is kept for a computer is found by its address, so the older ones are noted.
    #[test]
    fn a_computer_is_known_by_its_former_addresses() {
        let home = Home::new("devices-before");
        let (ev, ofis) = (computer("Ev"), computer("Ofis"));
        let at = |host: &str| Profile {
            host: host.into(),
            ..ev.clone()
        };
        let id = |host: &str| at(host).id();
        let change = |edit| {
            let all = store(&home.0, &[edit]).unwrap();
            let before = |p: &Profile| (p.host.clone(), p.before.clone());
            all.iter().map(before).collect::<Vec<_>>()
        };
        let office = || ("ofis".to_owned(), Vec::new());
        store(&home.0, &[Edit::Front(ofis.clone(), None)]).unwrap();
        change(Edit::Front(ev.clone(), None));
        let moved = ("ev2".to_owned(), vec![id("ev")]);
        assert_eq!(change(Edit::Put(at("ev2"), id("ev"))), [moved, office()]);
        // It is connected to, and corrected again. A window may not know of the first time.
        let moved = ("ev3".to_owned(), vec![id("ev2"), id("ev")]);
        assert_eq!(
            change(Edit::Front(at("ev3"), Some(id("ev2")))),
            [moved.clone(), office()]
        );
        assert_eq!(change(Edit::Front(at("ev3"), None)), [moved, office()]);
        // Back at an address that it had.
        let back = ("ev2".to_owned(), vec![id("ev3"), id("ev")]);
        assert_eq!(change(Edit::Put(at("ev2"), id("ev3"))), [back, office()]);
        // Another computer gets one of them.
        let left = ("ev2".to_owned(), vec![id("ev")]);
        let other = ("ev3".to_owned(), Vec::new());
        assert_eq!(
            change(Edit::Front(at("ev3"), None)),
            [other, left, office()]
        );
        // Two entries were the same computer.
        let one = ("ofis".to_owned(), vec![id("ev2"), id("ev")]);
        let all = change(Edit::Put(ofis, id("ev2")));
        assert_eq!(all[1], one);
        // Not without an end.
        for n in 0..9 {
            change(Edit::Put(
                at(&format!("yer{}", n + 1)),
                id(&format!("yer{n}")),
            ));
        }
        let all = read_in(&home.0).unwrap();
        let last = all.iter().find(|p| p.host == "yer9").unwrap();
        assert_eq!((last.before.len(), &last.before[0]), (BEFORE, &id("yer8")));
    }
    #[test]
    fn a_broken_list_is_left_alone() {
        let home = Home::new("devices-broken");
        fs::create_dir_all(&home.0).unwrap();
        fs::write(home.0.join(NAME), "[{").unwrap();
        let why = store(&home.0, &[Edit::Front(computer("Ofis"), None)]).err();
        assert!(why.is_some_and(|why| why.contains("bozuk")));
        assert_eq!(fs::read(home.0.join(NAME)).unwrap(), b"[{");
    }
}
