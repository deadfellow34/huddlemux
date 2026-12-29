//! The one key in the settings of Claude Code, and all that has to stay as it is there.
use super::super::settings::{self, NEVER, Source};
use super::*;

fn set(home: &Home, text: &str) {
    fs::write(home.places.claude.join("settings.json"), text).unwrap()
}
fn text(home: &Home) -> String {
    fs::read_to_string(home.places.claude.join("settings.json")).unwrap()
}
fn write(home: &Home, days: Option<u32>) -> Result<(), String> {
    settings::write(&home.places.claude, &home.places.managed, days)
}

#[test]
fn a_new_key_stands_like_the_others_and_all_else_stays() {
    let home = Home::new("key");
    let old = "{\n    \"model\": \"opus\",\n    \"permissions\": {\"allow\": [ \"Bash(ls:*)\" ]},\n    \"n\": 1.50\n}\n";
    set(&home, old);
    write(&home, Some(90)).unwrap();
    let new = old.replace("1.50\n", "1.50,\n    \"cleanupPeriodDays\": 90\n");
    assert_eq!(text(&home), new);
    let period = home.places.period();
    assert_eq!((period.days, period.source), (90, Source::User));
    write(&home, Some(365)).unwrap();
    assert_eq!(text(&home), new.replace("90", "365"));
    write(&home, None).unwrap();
    assert_eq!(text(&home), old);
    assert_eq!(home.places.period().source, Source::Usual);
}
#[test]
fn the_key_is_found_wherever_it_stands() {
    let cases = [
        (
            "{\"cleanupPeriodDays\": 20, \"a\": 1}",
            "{\"cleanupPeriodDays\": 60, \"a\": 1}",
            "{\"a\": 1}",
        ),
        (
            "{\"a\": 1,\"cleanupPeriodDays\":20}",
            "{\"a\": 1,\"cleanupPeriodDays\":60}",
            "{\"a\": 1}",
        ),
        (
            "{ \"cleanupPeriodDays\" : 20 }",
            "{ \"cleanupPeriodDays\" : 60 }",
            "{ }",
        ),
        // Another one with this name belongs to somebody else.
        (
            "{\"x\":{\"cleanupPeriodDays\":20},\"b\":[1,{\"c\":\"},\\\"\"}]}",
            "{\"x\":{\"cleanupPeriodDays\":20},\"b\":[1,{\"c\":\"},\\\"\"}],\"cleanupPeriodDays\": 60}",
            "{\"x\":{\"cleanupPeriodDays\":20},\"b\":[1,{\"c\":\"},\\\"\"}]}",
        ),
    ];
    for (old, with, without) in cases {
        let home = Home::new("where");
        set(&home, old);
        write(&home, Some(60)).unwrap();
        assert_eq!(text(&home), with);
        write(&home, None).unwrap();
        assert_eq!(text(&home), without);
    }
}
#[test]
fn a_file_of_windows_keeps_its_ends_of_lines_and_its_mark() {
    let home = Home::new("windows");
    let old = "\u{feff}{\r\n\t\"model\": \"opus\"\r\n}";
    set(&home, old);
    write(&home, Some(NEVER)).unwrap();
    let new = "\u{feff}{\r\n\t\"model\": \"opus\",\r\n\t\"cleanupPeriodDays\": 36500\r\n}";
    assert_eq!(text(&home), new);
    assert!(home.places.period().never() && home.places.period().ends().is_none());
    write(&home, None).unwrap();
    assert_eq!(text(&home), old);
}
#[test]
fn without_a_file_there_is_one_with_the_key_alone() {
    let home = Home::new("new");
    write(&home, None).unwrap();
    assert!(!home.places.claude.join("settings.json").exists());
    write(&home, Some(180)).unwrap();
    assert_eq!(text(&home), "{\n  \"cleanupPeriodDays\": 180\n}\n");
    set(&home, "{}");
    write(&home, Some(180)).unwrap();
    assert_eq!(text(&home), "{\n  \"cleanupPeriodDays\": 180\n}");
}
#[test]
fn a_broken_file_is_told_and_not_touched() {
    for bad in [
        "{\"model\": \"opus\",}",
        "{",
        "[1]",
        "// not\n{\"a\":1}",
        "{\"a\":1} fazla",
    ] {
        let home = Home::new("broken");
        set(&home, bad);
        let period = home.places.period();
        assert!(period.broken && period.ends().is_none(), "{bad}");
        assert!(write(&home, Some(60)).unwrap_err().contains("bozuk"));
        assert!(write(&home, None).is_err(), "{bad}");
        assert_eq!(text(&home), bad);
    }
}
#[test]
fn days_that_claude_does_not_take_are_none() {
    let home = Home::new("days");
    for bad in ["0", "-3", "\"30\""] {
        set(&home, &format!("{{\"cleanupPeriodDays\": {bad}}}"));
        assert!(home.places.period().broken, "{bad}");
        // This is what is wrong with it, so the choice of the user mends it.
        write(&home, Some(45)).unwrap();
        assert_eq!(text(&home), "{\"cleanupPeriodDays\": 45}");
    }
    assert!(write(&home, Some(0)).is_err());
}
#[test]
fn whoever_manages_the_computer_comes_first() {
    let home = Home::new("managed");
    set(&home, "{\"cleanupPeriodDays\": 300}");
    fs::write(home.dir.join("managed.json"), "{\"cleanupPeriodDays\": 14}").unwrap();
    let period = home.places.period();
    assert_eq!((period.days, period.source), (14, Source::Managed));
    let change = Change {
        days: Some(Some(60)),
        ..Change::default()
    };
    assert!(
        apply(&home.places, change, Default::default())
            .unwrap_err()
            .contains("kuruluş")
    );
    assert_eq!(text(&home), "{\"cleanupPeriodDays\": 300}");
}
#[test]
#[cfg(unix)]
fn a_link_stays_one_and_the_rights_stay_too() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = Home::new("link");
    let real = home.dir.join("dotfiles.json");
    fs::write(&real, "{\"a\": 1}").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    let link = home.places.claude.join("settings.json");
    symlink(&real, &link).unwrap();
    write(&home, Some(60)).unwrap();
    assert!(link.is_symlink());
    assert_eq!(
        fs::read_to_string(&real).unwrap(),
        "{\"a\": 1,\"cleanupPeriodDays\": 60}"
    );
    assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o640);
    // One that leads nowhere is not replaced by a new file.
    fs::remove_file(&real).unwrap();
    assert!(home.places.period().broken && write(&home, Some(60)).is_err());
    assert!(link.is_symlink() && !real.exists());
}
#[test]
fn a_change_goes_over_the_wire_as_it_is() {
    let all = [
        Change::default(),
        Change {
            days: Some(None),
            limit: Some(0),
            archive: Some(false),
        },
        Change {
            days: Some(Some(NEVER)),
            limit: Some(20 * GB),
            archive: Some(true),
        },
    ];
    for change in all {
        let text = change.encode();
        let v = crate::json::parse(text.as_bytes()).unwrap();
        assert_eq!(Change::parse(&v), Some(change));
    }
    for bad in [
        "{\"days\":-1}",
        "{\"limit\":\"x\"}",
        "{\"days\":99999999999}",
    ] {
        assert!(
            Change::parse(&crate::json::parse(bad.as_bytes()).unwrap()).is_none(),
            "{bad}"
        );
    }
}
#[test]
fn a_file_that_changes_at_the_last_moment_is_not_written_over() {
    let home = Home::new("race");
    let file = home.places.claude.join("settings.json");
    fs::write(&file, "{}").unwrap();
    let told = system::overwrite_if(&file, b"eski", &|| {
        fs::write(&file, "yeni").unwrap();
        fs::read_to_string(&file).unwrap() == "{}"
    });
    assert_eq!(told.unwrap_err().kind(), io::ErrorKind::ResourceBusy);
    assert_eq!(all(&home.places.claude).len(), 1, "nothing is left over");
    assert_eq!(fs::read_to_string(&file).unwrap(), "yeni");
}
