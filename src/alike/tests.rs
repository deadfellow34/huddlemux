use super::*;
use std::path::PathBuf;

struct Home(PathBuf);
impl Home {
    fn new(name: &str) -> Self {
        let dir = format!("hmux-alike-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        let _ = fs::remove_dir_all(&dir);
        Self(dir)
    }
    fn ask(&self, now: i64, ask: &str) -> Result<String, String> {
        answer_in(&self.0, now, &json::parse(ask.as_bytes()).unwrap())
    }
    /// One change: its name, the number that was seen, its age and the value.
    fn put(&self, now: i64, id: &str, one: (&str, u64, i64, &str)) -> String {
        let (key, base, age, v) = one;
        let ask = format!(
            r#"{{"action":"put","doc":"{id}","since":0,"items":[{{"key":"{key}","base":{base},"age":{age},"v":{v}}}]}}"#
        );
        self.ask(now, &ask).unwrap()
    }
    fn file(&self) -> PathBuf {
        self.0.join(FILE)
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn id(told: &str) -> String {
    json::parse(told.as_bytes()).unwrap()["id"].text().into()
}
/// The settings of an answer: name, number and value.
fn items(told: &str) -> Vec<(String, u64, String)> {
    let v = json::parse(told.as_bytes()).unwrap();
    let one = |v: &Value<'_>| {
        let n = v["n"].number().unwrap();
        (v["key"].text().to_owned(), n, v["v"].encode())
    };
    v["items"].items().iter().map(one).collect()
}
fn one(told: &str, key: &str) -> (u64, String) {
    let all = items(told);
    let item = all.into_iter().find(|(own, ..)| own == key).unwrap();
    (item.1, item.2)
}

#[test]
fn a_change_reaches_the_other_window_and_only_what_is_new_is_told() {
    let home = Home::new("new");
    let none = home.ask(100, r#"{"action":"look"}"#).unwrap();
    assert_eq!(none, r#"{"id":"","rev":0,"more":false,"items":[]}"#);
    assert!(!home.0.exists(), "a look leaves nothing behind");
    let told = home.put(100, "", ("desktop/font", 0, 5, "18"));
    let id = id(&told);
    assert_eq!((id.len(), one(&told, "desktop/font").0), (24, 1));
    home.put(110, &id, ("persona/rules", 0, 0, r#""Kısa yaz""#));
    let ask = format!(r#"{{"action":"look","doc":"{id}","since":1}}"#);
    let told = items(&home.ask(120, &ask).unwrap());
    assert_eq!(
        told,
        [("persona/rules".into(), 2, r#""Kısa yaz""#.to_owned())]
    );
}
#[test]
fn of_two_changes_that_did_not_know_of_each_other_the_later_one_counts() {
    let home = Home::new("both");
    let id = id(&home.put(1000, "", ("desktop/font", 0, 0, "16")));
    // Changed 50 s before 2000, and told at once.
    home.put(2000, &id, ("desktop/font", 1, 50, "18"));
    // This one was changed earlier, but its window had no connection.
    let told = home.put(2010, &id, ("desktop/font", 1, 500, "20"));
    assert_eq!(one(&told, "desktop/font"), (2, "18".into()));
    // This one later.
    let told = home.put(2010, &id, ("desktop/font", 1, 10, "14"));
    assert_eq!(one(&told, "desktop/font"), (3, "14".into()));
}
#[test]
fn who_has_seen_a_setting_may_change_it_whatever_the_clocks_say() {
    let home = Home::new("seen");
    let id = id(&home.put(5000, "", ("desktop/font", 0, 0, "16")));
    // The clock of this computer was set back meanwhile.
    let told = home.put(100, &id, ("desktop/font", 1, 0, "18"));
    assert_eq!(one(&told, "desktop/font"), (2, "18".into()));
    // The same value is no change, so nobody hears of it again.
    let told = home.put(200, &id, ("desktop/font", 2, 0, "18"));
    assert_eq!(one(&told, "desktop/font").0, 2);
}
#[test]
fn who_knows_another_file_changes_nothing() {
    let home = Home::new("other");
    home.put(100, "", ("desktop/font", 0, 0, "16"));
    let before = fs::read(home.file()).unwrap();
    for other in ["", "aaaa"] {
        let told = home.put(200, other, ("desktop/font", 1, 0, "20"));
        assert_eq!(one(&told, "desktop/font"), (1, "16".into()));
    }
    assert_eq!(fs::read(home.file()).unwrap(), before);
}
#[test]
fn a_broken_file_is_kept_beside_the_new_one() {
    let home = Home::new("broken");
    home.put(100, "", ("desktop/font", 0, 0, "16"));
    for bad in ["{\"v\":1,\"id\"", "[]", r#"{"v":1,"id":"x","rev":1}"#] {
        fs::write(home.file(), bad).unwrap();
        let none = home.ask(100, r#"{"action":"look","doc":"x"}"#).unwrap();
        assert_eq!((id(&none).as_str(), items(&none).len()), ("", 0));
    }
    // Neither one that is no JSON nor one that is something else is simply gone.
    for bad in ["yarım kaldı", r#"{"v":1,"id":"","items":{}}"#] {
        fs::write(home.file(), bad).unwrap();
        let told = home.put(100, "", ("desktop/font", 0, 0, "17"));
        assert_eq!(one(&told, "desktop/font").1, "17");
        let names = fs::read_dir(&home.0).unwrap().flatten();
        let mut kept = names.filter(|e| e.file_name().to_string_lossy().contains("damaged"));
        let kept = kept.next().expect("a copy").path();
        assert_eq!(fs::read_to_string(&kept).unwrap(), bad);
        fs::remove_file(kept).unwrap()
    }
}
#[test]
fn what_only_a_later_version_knows_stays() {
    let home = Home::new("later");
    fs::create_dir_all(&home.0).unwrap();
    let later = r#"{"v":1,"id":"abc","rev":7,"yeni":{"a":[1]},"items":{"moon/phase":{"n":7,"at":5,"v":{"b":null},"by":"x"},"desktop/font":{"n":3,"at":5,"v":16}}}"#;
    fs::write(home.file(), later).unwrap();
    home.put(100, "abc", ("desktop/font", 3, 0, "18"));
    let text = fs::read_to_string(home.file()).unwrap();
    let v = json::parse(text.as_bytes()).unwrap();
    assert_eq!(v["yeni"].encode(), r#"{"a":[1]}"#);
    let moon = &v["items"]["moon/phase"];
    assert_eq!(moon.encode(), r#"{"n":7,"at":5,"v":{"b":null},"by":"x"}"#);
    // The file of a version that does it in another way is left alone.
    fs::write(home.file(), r#"{"v":2}"#).unwrap();
    let ask = r#"{"action":"put","doc":"abc","items":[]}"#;
    assert_eq!(home.ask(100, ask).unwrap_err(), NEWER);
    assert_eq!(fs::read_to_string(home.file()).unwrap(), r#"{"v":2}"#);
}
#[test]
fn what_is_no_setting_or_too_large_is_refused_as_a_whole() {
    let home = Home::new("bad");
    let good = r#"{"key":"desktop/font","base":0,"age":0,"v":16}"#;
    let large = format!(
        r#"{{"key":"prompt/a","base":0,"age":0,"v":"{}"}}"#,
        "x".repeat(LARGE)
    );
    let bad = [
        r#"{"key":"","base":0,"age":0,"v":1}"#,
        r#"{"key":"font","base":0,"age":0,"v":1}"#,
        r#"{"key":"../x/y","base":0,"age":0,"v":1}"#,
        r#"{"key":"desktop/a\nb","base":0,"age":0,"v":1}"#,
        r#"{"key":"desktop/font","age":0,"v":1}"#,
        r#"{"key":"desktop/font","base":-1,"age":0,"v":1}"#,
        r#"{"key":"desktop/font","base":0,"age":-9,"v":1}"#,
        "7",
        &large,
    ];
    for bad in bad {
        let ask = format!(r#"{{"action":"put","doc":"","items":[{good},{bad}]}}"#);
        assert_eq!(home.ask(100, &ask).unwrap_err(), BAD, "{bad:.60}");
    }
    let many: Vec<_> = (0..=MANY)
        .map(|n| format!(r#"{{"key":"prompt/{n}","base":0,"age":0,"v":1}}"#))
        .collect();
    let ask = format!(
        r#"{{"action":"put","doc":"","items":[{}]}}"#,
        many.join(",")
    );
    assert_eq!(home.ask(100, &ask).unwrap_err(), BAD);
    assert!(home.ask(100, r#"{"action":"drop"}"#).is_err());
    assert!(!home.file().exists());
}
#[test]
fn a_full_file_stays_as_it_is() {
    let home = Home::new("full");
    let value = format!(r#""{}""#, "x".repeat(LARGE - 2));
    let id = id(&home.put(100, "", ("prompt/0", 0, 0, &value)));
    let mut n = 1;
    let why = loop {
        let before = fs::read(home.file()).unwrap();
        let some =
            (n..n + 25).map(|n| format!(r#"{{"key":"prompt/{n}","base":0,"age":0,"v":{value}}}"#));
        let some = some.collect::<Vec<_>>().join(",");
        let ask = format!(r#"{{"action":"put","doc":"{id}","since":999,"items":[{some}]}}"#);
        if let Err(why) = home.ask(100, &ask) {
            assert_eq!(fs::read(home.file()).unwrap(), before);
            break why;
        }
        n += 25
    };
    assert!(why == FULL && n > 100);
    // It is told in pieces, and each one goes on where the last one ended.
    let (mut since, mut seen, mut pieces) = (0, 0, 0);
    loop {
        let ask = format!(r#"{{"action":"look","doc":"{id}","since":{since}}}"#);
        let told = home.ask(100, &ask).unwrap();
        assert!(told.len() < PAGE + 1024);
        let all = items(&told);
        (seen, pieces) = (seen + all.len(), pieces + 1);
        since = all.last().unwrap().1;
        if !json::parse(told.as_bytes()).unwrap()["more"].yes() {
            break;
        }
    }
    assert!(seen == n && pieces > 2, "{seen} of {n} in {pieces}");
}
#[test]
fn what_was_taken_away_is_told_for_a_year() {
    let home = Home::new("gone");
    let id = id(&home.put(100, "", ("prompt/a", 0, 0, r#""x""#)));
    let told = home.put(200, &id, ("prompt/a", 1, 0, "null"));
    assert_eq!(one(&told, "prompt/a"), (2, "null".into()));
    // Something that never was there is not taken away either.
    let told = home.put(300, &id, ("prompt/b", 0, 0, "null"));
    assert_eq!(items(&told).len(), 1);
    let told = home.put(200 + YEAR, &id, ("prompt/c", 0, 0, "1"));
    assert_eq!(items(&told).len(), 1);
}
#[cfg(unix)]
#[test]
fn the_file_is_for_nobody_else_and_no_link_is_followed() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = Home::new("private");
    home.put(100, "", ("desktop/font", 0, 0, "16"));
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&home.file()), mode(&home.0)), (0o600, 0o700));
    let other = home.0.join("other.json");
    fs::rename(home.file(), &other).unwrap();
    symlink(&other, home.file()).unwrap();
    let before = fs::read(&other).unwrap();
    assert_eq!(home.ask(100, r#"{"action":"look"}"#).unwrap_err(), ODD);
    let ask =
        r#"{"action":"put","doc":"","items":[{"key":"desktop/font","base":0,"age":0,"v":9}]}"#;
    assert_eq!(home.ask(100, ask).unwrap_err(), ODD);
    assert_eq!(fs::read(&other).unwrap(), before);
}
#[test]
fn many_windows_at_once_lose_nothing() {
    let home = Home::new("many");
    let id = id(&home.put(100, "", ("desktop/a", 0, 0, "1")));
    thread::scope(|all| {
        for n in 0..8 {
            let (home, id) = (&home, &id);
            all.spawn(move || home.put(100, id, (&format!("prompt/{n}"), 0, 0, "1")));
        }
    });
    let told = home.ask(100, r#"{"action":"look"}"#).unwrap();
    assert_eq!(items(&told).len(), 9);
    let numbers: Vec<_> = items(&told).into_iter().map(|(_, n, _)| n).collect();
    assert_eq!(numbers, (1..=9).collect::<Vec<_>>());
}
