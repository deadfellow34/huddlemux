use super::*;
const CLAUDE: Provider = Provider::Claude;

#[test]
fn without_a_further_account_nothing_is_there_and_nothing_is_made() {
    let place = Place::new("none");
    assert_eq!(place.shelf.all().unwrap(), []);
    assert!(place.shelf.homes(CLAUDE).is_empty());
    assert!(absent(&place.shelf.root()));
    assert_eq!(place.shelf.name(CLAUDE, Account::default()).unwrap(), USUAL);
}
#[test]
fn a_name_is_only_a_label_and_never_a_path() {
    let place = Place::new("label");
    let id = place.add(CLAUDE, "  ../../İş \n\u{202e} ");
    let home = place.home(CLAUDE, id);
    assert!(home.starts_with(place.shelf.root()) && home.is_dir());
    assert!(!home.to_string_lossy().contains("İş"));
    let all = place.shelf.all().unwrap();
    assert_eq!((all.len(), &*all[0].name), (1, "../../İş"));
    assert_eq!(place.shelf.find(CLAUDE, "../../iş"), Ok(id));
    assert_eq!(place.shelf.find(CLAUDE, &id.to_string()), Ok(id));
    assert_eq!(
        place.shelf.find(CLAUDE, "varsayılan"),
        Ok(Account::default())
    );
    // The same name of another assistant is another account.
    assert!(place.shelf.find(Provider::Codex, "../../iş").is_err());
}
#[test]
fn two_accounts_of_an_assistant_do_not_share_a_name() {
    let place = Place::new("same");
    let id = place.add(CLAUDE, "İş");
    for name in ["iş", " İŞ ", "Varsayılan", "", " \n", &"a".repeat(33)] {
        assert!(place.shelf.add(CLAUDE, name).is_err(), "{name:?}");
    }
    place.add(Provider::Codex, "İş");
    let other = place.add(CLAUDE, "Kişisel");
    assert!(place.shelf.rename(CLAUDE, other, "iş").is_err());
    assert_eq!(place.shelf.rename(CLAUDE, id, "iş").unwrap().name, "iş");
    let names: Vec<_> = place.shelf.all().unwrap();
    let names: Vec<_> = names.iter().map(|e| (e.provider, &*e.name)).collect();
    assert!(names.contains(&(CLAUDE, "iş")) && names.contains(&(CLAUDE, "Kişisel")));
    assert_eq!(names.len(), 3);
}
#[test]
fn a_number_is_read_only_as_it_was_written() {
    assert_eq!(Account::parse(""), Some(Account::default()));
    let id = fresh();
    assert_eq!(Account::parse(&id.to_string()), Some(id));
    for bad in [
        "0",
        "0000000000000000",
        "../../../../etc/x",
        "ABCDEF0123456789",
        "+123456789abcdef",
    ] {
        assert_eq!(Account::parse(bad), None, "{bad}");
    }
}
#[test]
fn a_new_chat_falls_back_to_the_ordinary_account_and_says_so() {
    let place = Place::new("broken");
    let id = place.add(CLAUDE, "İş");
    let other = place.add(CLAUDE, "Kişisel");
    assert_eq!(place.shelf.usable(CLAUDE, id), (id, None));
    for broken in [
        "",
        "{",
        "[]",
        "{\"v\":1,\"name\":\"\",\"made\":1}",
        "{\"v\":2,\"name\":\"a\",\"made\":1}",
    ] {
        fs::write(place.shelf.dir(CLAUDE, id).join(CARD), broken).unwrap();
        let (used, told) = place.shelf.usable(CLAUDE, id);
        assert_eq!(used, Account::default(), "{broken}");
        assert!(told.unwrap().contains(USUAL));
    }
    // Its chats stay in the lists, and the others do not notice.
    assert_eq!(place.shelf.homes(CLAUDE).len(), 2);
    assert_eq!(place.shelf.usable(CLAUDE, other), (other, None));
    // One that is gone, and one of another assistant.
    for (p, id) in [(CLAUDE, fresh()), (Provider::Codex, other)] {
        let (used, told) = place.shelf.usable(p, id);
        assert!(used.usual() && told.is_some());
    }
    // A new name makes it whole again.
    place.shelf.rename(CLAUDE, id, "İş").unwrap();
    assert_eq!(place.shelf.usable(CLAUDE, id), (id, None));
}
#[cfg(unix)]
#[test]
fn a_folder_that_leads_elsewhere_or_is_open_to_others_is_not_used() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let place = Place::new("links");
    let id = place.add(CLAUDE, "İş");
    let home = place.home(CLAUDE, id);
    let rights = |dir: &Path| fs::metadata(dir).unwrap().permissions().mode() & 0o777;
    assert_eq!([rights(&home), rights(&place.shelf.root())], [0o700; 2]);
    // Closed again before anything is started there.
    fs::set_permissions(&home, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(place.shelf.checked(CLAUDE, id).is_ok());
    assert_eq!(rights(&home), 0o700);

    let elsewhere = place.dir.join("başka");
    fs::rename(&home, &elsewhere).unwrap();
    symlink(&elsewhere, &home).unwrap();
    assert!(place.shelf.checked(CLAUDE, id).is_err());
    assert!(place.shelf.homes(CLAUDE).is_empty());
    assert!(place.shelf.usable(CLAUDE, id).0.usual());

    // The folder of all of them can be such a link too.
    let root = place.shelf.root();
    fs::rename(&root, place.dir.join("hesaplar")).unwrap();
    symlink(place.dir.join("hesaplar"), &root).unwrap();
    assert!(place.shelf.all().is_err());
    assert!(place.shelf.add(CLAUDE, "Kişisel").is_err());
}
