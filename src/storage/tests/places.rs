//! Deleting: only what is a chat, and nothing outside its folder.
use super::super::place::{self, Spot};
use super::*;

#[test]
fn only_a_chat_of_claude_has_such_a_name() {
    assert!(place::chat_id(&id(7)));
    for bad in [
        "",
        "a",
        "..",
        "memory",
        "0000000a-1111-4222-8333-44445555666",
        "0000000a/1111-4222-8333-444455556666",
        "0000000g-1111-4222-8333-444455556666",
    ] {
        assert!(!place::chat_id(bad), "{bad}");
    }
}
#[test]
fn a_chat_is_deleted_with_all_that_is_its_own_and_nothing_else() {
    let home = Home::new("delete");
    let (gone, stays) = (home.chat("-is-a", 1, 40), home.chat("-is-a", 2, 40));
    let dir = home.project("-is-a");
    put(&dir.join("memory/MEMORY.md"), "not", 400);
    put(&dir.join("notlar.txt"), "not", 400);
    put(&dir.join(format!("{gone}.jsonl.bak")), "yedek", 400);
    let before = all(&home.places.claude);
    let spot = Spot::new(&home.places.projects(), "-is-a", &gone).unwrap();
    let files = spot.files().unwrap();
    assert_eq!(files.0.len(), 3);
    assert_eq!(files.log().unwrap().name, format!("{gone}.jsonl"));
    spot.delete(&files).unwrap();
    let after = all(&home.places.claude);
    let missing: Vec<_> = before
        .keys()
        .filter(|name| !after.contains_key(*name))
        .collect();
    assert_eq!(missing.len(), 3);
    assert!(missing.iter().all(|name| name.contains(&gone)));
    assert!(!dir.join(&gone).exists() && home.log("-is-a", &stays).is_file());
    assert!(
        dir.join("memory/MEMORY.md").is_file() && dir.join(format!("{gone}.jsonl.bak")).is_file()
    );
}
#[test]
fn a_chat_that_has_changed_since_it_was_looked_at_stays_whole() {
    let home = Home::new("changed");
    let chat = home.chat("-is", 1, 40);
    let spot = Spot::new(&home.places.projects(), "-is", &chat).unwrap();
    let files = spot.files().unwrap();
    let more = home
        .project("-is")
        .join(format!("{chat}/subagents/agent-yeni.jsonl"));
    put(&more, "yeni", 0);
    let before = all(&home.places.claude);
    assert!(spot.delete(&files).is_err());
    assert_eq!(all(&home.places.claude), before);
    fs::remove_file(more).unwrap();
    put(&home.log("-is", &chat), "yeni bir satır", 0);
    assert!(spot.delete(&files).is_err());
    assert!(home.log("-is", &chat).is_file());
}
#[test]
fn no_name_leads_out_of_the_folder_of_the_chats() {
    let home = Home::new("names");
    let chat = home.chat("-is", 1, 40);
    put(
        &home.places.claude.join(format!("{chat}.jsonl")),
        "dışarıda",
        90,
    );
    let projects = home.places.projects();
    for project in [
        "..",
        ".",
        "",
        "/",
        "-is/..",
        "-is/../..",
        "../projects/-is",
        "a\\b",
        "c:",
    ] {
        assert!(Spot::new(&projects, project, &chat).is_none(), "{project}");
    }
    let absolute = home.places.claude.to_string_lossy().into_owned();
    assert!(Spot::new(&projects, &absolute, &chat).is_none());
    for bad in ["..", "*", "memory", ""] {
        assert!(Spot::new(&projects, "-is", bad).is_none(), "{bad}");
    }
    let spot = Spot::new(&projects, "-is", &chat).unwrap();
    for name in ["../x", "memory/MEMORY.md", "/etc/passwd", "baska.jsonl"] {
        assert!(spot.at(name).is_none(), "{name}");
    }
    assert!(spot.at(&format!("{chat}/../baska.jsonl")).is_none());
    assert!(spot.at(&format!("{chat}/subagents/a.jsonl")).is_some());
}
#[test]
#[cfg(unix)]
fn a_link_never_leads_a_deletion_elsewhere() {
    use std::os::unix::fs::symlink;
    let home = Home::new("links");
    let outside = home.dir.join("belgeler");
    put(&outside.join("tez.txt"), "önemli", 900);
    let chat = home.chat("-is", 1, 40);
    put(&outside.join(format!("{chat}.jsonl")), "başka", 900);
    // A folder of a project that is a link.
    symlink(&outside, home.places.projects().join("-link")).unwrap();
    assert!(Spot::new(&home.places.projects(), "-link", &chat).is_none());
    // A folder or a file in a chat that is one.
    let spot = Spot::new(&home.places.projects(), "-is", &chat).unwrap();
    let link = home.project("-is").join(format!("{chat}/tool-results/dış"));
    symlink(&outside, &link).unwrap();
    assert!(spot.files().is_err());
    fs::remove_file(&link).unwrap();
    symlink(outside.join("tez.txt"), &link).unwrap();
    assert!(spot.files().is_err());
    fs::remove_file(&link).unwrap();
    // A log that is one.
    let log = home.log("-is", &chat);
    fs::remove_file(&log).unwrap();
    symlink(outside.join("tez.txt"), &log).unwrap();
    assert!(spot.files().is_err());
    let look = place::look(&home.places.projects());
    assert!(look.chats.is_empty());
    assert_eq!(
        fs::read_to_string(outside.join("tez.txt")).unwrap(),
        "önemli"
    );
}
#[test]
#[cfg(unix)]
fn the_folder_of_the_chats_may_be_a_link_itself() {
    let home = Home::new("moved");
    let chat = home.chat("-is", 1, 40);
    let other = home.dir.join("disk");
    fs::rename(home.places.projects(), &other).unwrap();
    std::os::unix::fs::symlink(&other, home.places.projects()).unwrap();
    let spot = Spot::new(&home.places.projects(), "-is", &chat).unwrap();
    spot.delete(&spot.files().unwrap()).unwrap();
    assert!(!home.log("-is", &chat).exists());
}
#[test]
fn a_look_counts_everything_and_lists_the_chats_by_their_age() {
    let home = Home::new("look");
    let (new, old) = (home.chat("-a", 1, 2), home.chat("-b", 2, 50));
    put(&home.project("-a").join("memory/MEMORY.md"), "1234", 90);
    put(&home.places.projects().join("bir.txt"), "12", 90);
    let look = place::look(&home.places.projects());
    let ids: Vec<_> = look.chats.iter().map(|chat| chat.id.clone()).collect();
    assert_eq!(ids, [old, new]);
    let whole: usize = all(&home.places.projects()).values().map(Vec::len).sum();
    assert_eq!(look.bytes, whole as u64);
    let own: u64 = look.chats.iter().map(|chat| chat.bytes).sum();
    assert_eq!(own + 6, look.bytes);
}
#[test]
fn a_chat_whose_folder_was_used_later_counts_as_used_then() {
    let home = Home::new("later");
    let chat = home.chat("-a", 1, 50);
    put(
        &home
            .project("-a")
            .join(format!("{chat}/subagents/agent-b.jsonl")),
        "x",
        1,
    );
    let look = place::look(&home.places.projects());
    let age = look.chats[0].last.elapsed().unwrap().as_secs() / DAY;
    assert_eq!(age, 1);
    assert_eq!(look.chats[0].log.elapsed().unwrap().as_secs() / DAY, 50);
}
