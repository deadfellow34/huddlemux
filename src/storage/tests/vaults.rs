//! The archive: a chat goes in, can be read there, and comes back as it was.
use super::super::place::Spot;
use super::*;

fn pack(home: &Home, project: &str, id: &str) -> io::Result<vault::Vault> {
    let vault = home.places.vault();
    let spot = Spot::new(&home.places.projects(), project, id).unwrap();
    vault.pack(&spot, project, id, true).map(|_| vault)
}
fn remove(home: &Home, project: &str, id: &str) {
    let spot = Spot::new(&home.places.projects(), project, id).unwrap();
    spot.delete(&spot.files().unwrap()).unwrap()
}

#[test]
fn a_chat_comes_back_to_its_place_as_it_was() {
    let home = Home::new("back");
    let chat = home.chat("-is", 1, 40);
    let before = all(&home.places.projects());
    let vault = pack(&home, "-is", &chat).unwrap();
    assert_eq!(
        all(&home.places.projects()),
        before,
        "packing takes nothing away"
    );
    remove(&home, "-is", &chat);
    fs::remove_dir(home.places.projects().join("-is")).unwrap();
    let old = vault.log(&chat);
    assert!(there(&old));

    super::back(Account::default(), &chat).unwrap();
    assert_eq!(all(&home.places.projects()), before);
    // Claude Code must not delete it at once.
    let log = home.log("-is", &chat);
    assert!(
        log.metadata()
            .unwrap()
            .modified()
            .unwrap()
            .elapsed()
            .unwrap()
            .as_secs()
            < 60
    );
    assert!(vault.list().is_empty() && !vault.pack_file(&chat).exists());
    // A list from before still finds it.
    assert!(there(&old));
    assert_eq!(ready(&old).unwrap(), log);
    super::back(Account::default(), &chat).unwrap();
    assert_eq!(all(&home.places.projects()), before);
}
#[test]
fn a_chat_in_the_archive_is_read_like_any_other() {
    let home = Home::new("read");
    let chat = home.chat("-is", 1, 40);
    let live = home.log("-is", &chat);
    let before = fs::read(&live).unwrap();
    let vault = pack(&home, "-is", &chat).unwrap();
    // As long as it is in its place, that one is read.
    assert_eq!(ready(&live).unwrap(), live);
    remove(&home, "-is", &chat);
    // By the path of before, and by that of the list.
    let copy = ready(&live).unwrap();
    assert_eq!(
        (fs::read(&copy).unwrap(), copy),
        (before.clone(), vault.log(&chat))
    );
    assert_eq!(ready(&vault.log(&chat)).unwrap(), vault.log(&chat));
    let beside = vault.log(&chat).with_extension("");
    assert!(beside.join("subagents/agent-a1.jsonl").is_file());
    assert!(beside.join("tool-results/ç.txt").is_file());
    assert!(!live.exists(), "reading does not put it back");
    // A copy that was cleared away is made again.
    fs::remove_dir_all(home.places.own.join("old-chats/open")).unwrap();
    assert_eq!(fs::read(ready(&live).unwrap()).unwrap(), before);
    assert!(!there(&home.log("-is", &id(9))));
    assert!(ready(&vault.log(&id(9))).is_err());
}
#[test]
fn copies_that_nobody_reads_go_and_the_packs_stay() {
    let home = Home::new("tidy");
    let (old, new) = (home.chat("-is", 1, 40), home.chat("-is", 2, 40));
    let vault = pack(&home, "-is", &old).unwrap();
    pack(&home, "-is", &new).unwrap();
    let (a, b) = (vault.open(&old).unwrap(), vault.open(&new).unwrap());
    let open = home.places.own.join("old-chats/open");
    let mark = open.join(&old).join("used");
    put(&mark, &fs::read_to_string(&mark).unwrap(), 5);
    put(&open.join(format!("{old}.tmp-1/yarım")), "x", 5);
    vault.tidy();
    assert!(!a.exists() && b.exists());
    assert_eq!(vault.list().len(), 2);
    assert!(vault.open(&old).unwrap().is_file());
}
#[test]
fn a_chat_that_goes_on_is_packed_anew_and_one_that_lost_something_is_not() {
    let home = Home::new("again");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    let first = vault.card(&chat).unwrap();
    pack(&home, "-is", &chat).unwrap();
    assert_eq!(
        vault.card(&chat).unwrap(),
        first,
        "nothing new, nothing done"
    );
    let log = home.log("-is", &chat);
    let text = fs::read_to_string(&log).unwrap();
    put(&log, &format!("{text}{text}"), 30);
    let copy = vault.open(&chat).unwrap();
    assert_eq!(fs::read_to_string(&copy).unwrap(), text);
    pack(&home, "-is", &chat).unwrap();
    assert_ne!(vault.card(&chat).unwrap().stamp, first.stamp);
    // The copy of the old pack is not taken for the new one.
    assert_eq!(
        fs::read_to_string(vault.open(&chat).unwrap()).unwrap(),
        format!("{text}{text}")
    );
    put(&log, &text[..20], 20);
    assert!(pack(&home, "-is", &chat).is_err());
    assert_eq!(
        fs::read_to_string(vault.open(&chat).unwrap()).unwrap(),
        format!("{text}{text}")
    );
    // The same name in another project is another chat.
    home.chat("-baska", 1, 40);
    assert!(pack(&home, "-baska", &chat).is_err());
}
#[test]
fn nothing_that_stands_in_its_place_is_written_over() {
    let home = Home::new("over");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    let log = home.log("-is", &chat);
    let longer = fs::read_to_string(&log).unwrap() + "{}\n";
    put(&log, &longer, 0);
    super::back(Account::default(), &chat).unwrap();
    assert_eq!(fs::read_to_string(&log).unwrap(), longer);
    assert!(vault.card(&chat).is_none(), "it goes on in its place");
    // A shorter one is left as it is, and the pack with it.
    pack(&home, "-is", &chat).unwrap();
    put(&log, "{}", 0);
    super::back(Account::default(), &chat).unwrap();
    assert_eq!(fs::read_to_string(&log).unwrap(), "{}");
    assert!(vault.card(&chat).is_some());
    // A file beside it that came later stays, too.
    fs::remove_file(&log).unwrap();
    let own = home
        .project("-is")
        .join(format!("{chat}/tool-results/ç.txt"));
    put(&own, "benim", 0);
    super::back(Account::default(), &chat).unwrap();
    assert!(vault.card(&chat).is_some(), "it has the other one");
    assert_eq!(fs::read_to_string(&own).unwrap(), "benim");
    assert_eq!(fs::read_to_string(&log).unwrap(), longer);
}
#[test]
fn a_damaged_pack_puts_nothing_back_and_stays() {
    let home = Home::new("damaged");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    remove(&home, "-is", &chat);
    let file = vault.pack_file(&chat);
    let mut data = fs::read(&file).unwrap();
    let at = data.len() - 6;
    data[at] ^= 1;
    fs::write(&file, &data).unwrap();
    let told = super::back(Account::default(), &chat).unwrap_err();
    assert!(told.contains("bozuk"), "{told}");
    assert!(all(&home.places.projects()).is_empty());
    assert!(vault.open(&chat).is_err() && file.is_file());
    assert!(!vault.log(&chat).exists());
}
#[test]
fn a_pack_of_somebody_else_reaches_no_other_file() {
    let home = Home::new("foreign");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    remove(&home, "-is", &chat);
    let write = |names: &[&str]| {
        let out = gzip::Gzip::new(Vec::new()).unwrap();
        let mut tar = tar::Writer::new(out);
        for name in names {
            tar.add(name, 1, 0, &mut &b"x"[..]).unwrap()
        }
        fs::write(
            vault.pack_file(&chat),
            tar.finish().unwrap().finish().unwrap(),
        )
        .unwrap()
    };
    let log = format!("{chat}.jsonl");
    for names in [
        &["memory/MEMORY.md", &log][..],
        &[&format!("{}.jsonl", id(2)), &log],
        &[&format!("{chat}/a")],
    ] {
        write(names);
        assert!(super::back(Account::default(), &chat).is_err(), "{names:?}");
        assert!(all(&home.places.projects()).is_empty(), "{names:?}");
    }
}
#[test]
fn a_card_of_nonsense_is_no_chat() {
    let home = Home::new("card");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    let file = home.places.own.join(format!("old-chats/packs/{chat}.json"));
    let good = fs::read_to_string(&file).unwrap();
    for bad in [
        "",
        "{}",
        &good.replace("\"-is\"", "\"../..\""),
        &good.replace(&chat, &id(3)),
    ] {
        fs::write(&file, bad).unwrap();
        assert!(vault.card(&chat).is_none(), "{bad}");
    }
    fs::write(&file, &good).unwrap();
    assert!(vault.card(&chat).is_some());
    fs::remove_file(vault.pack_file(&chat)).unwrap();
    assert!(
        vault.card(&chat).is_none(),
        "without its pack there is nothing to open"
    );
}
#[test]
fn the_list_knows_a_chat_of_the_archive_without_opening_it() {
    let home = Home::new("logs");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    let logs = vault.card(&chat).unwrap().logs(&vault, false);
    assert_eq!(
        (logs[0].id.as_str(), logs[0].title.as_str()),
        (chat.as_str(), "Kargo takibi 1")
    );
    assert_eq!(
        (logs[0].cwd.to_str(), logs[0].model.as_str()),
        (Some("/is/-is"), "claude-opus-5-6")
    );
    assert_eq!(
        (logs[0].calls.len(), logs[1].calls.len(), logs.len()),
        (1, 1, 2)
    );
    assert_eq!(logs[1].parent.as_deref(), Some(chat.as_str()));
    assert!(vault.card(&chat).unwrap().logs(&vault, true)[0].partial);
}
#[test]
fn the_index_lists_a_chat_of_the_archive_until_it_is_back() {
    use crate::{
        connection::Source,
        index::{Filter, Index},
        model::Provider,
    };
    let home = Home::new("index");
    let (old, new) = (home.chat("-is", 1, 40), home.chat("-is", 2, 1));
    let mut index = Index::of(Vec::new());
    index.own.clone_from(&home.places.own);
    index.at(&home.places.claude);
    let filter = Filter {
        all: true,
        ..Default::default()
    };
    let seen = |index: &mut Index| {
        index.look();
        let report = index.snapshot(&filter, 0, 2_000_000_000);
        let all = report.sessions.iter().map(|s| {
            let Source::File(path) = &s.log.source else {
                panic!()
            };
            (
                s.log.id.clone(),
                s.label.to_owned(),
                s.agents,
                s.usage.count,
                path.clone(),
            )
        });
        let mut all: Vec<_> = all.collect();
        all.sort();
        all
    };
    let before = seen(&mut index);
    assert_eq!(before.len(), 2);
    let vault = pack(&home, "-is", &old).unwrap();
    // Packed before its time: it is still one chat, in its place.
    assert_eq!(seen(&mut index), before);
    remove(&home, "-is", &old);
    let after = seen(&mut index);
    assert_eq!(after[0].4, vault.log(&old));
    let same = |a: &(String, String, usize, usize, PathBuf)| (a.0.clone(), a.1.clone(), a.2, a.3);
    assert_eq!(
        after.iter().map(same).collect::<Vec<_>>(),
        before.iter().map(same).collect::<Vec<_>>()
    );
    assert_eq!(after[1], before[1]);
    let found = index.transcript(Provider::Claude, &old, Path::new("/is/-is"));
    assert_eq!(found, Some(vault.log(&old)));
    assert!(
        index
            .transcript(Provider::Claude, &old, Path::new("/baska"))
            .is_none()
    );
    super::back(Account::default(), &old).unwrap();
    assert_eq!(seen(&mut index), before);
    assert_eq!(before[1].0, new);
}
#[test]
fn a_search_reads_a_pack_without_opening_a_copy() {
    use crate::{archive::Archive, chat::Chat, model::Provider};
    let home = Home::new("sift");
    let chat = home.chat("-is", 1, 40);
    let log = home.log("-is", &chat);
    let row = |n: usize| {
        format!(
            "{{\"type\":\"user\",\"sessionId\":\"{chat}\",\"message\":{{\"role\":\"user\",\"content\":\"{n}. liman {}\"}}}}\n",
            "gemi ".repeat(50)
        )
    };
    put(&log, &(0..9000).map(row).collect::<String>(), 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    remove(&home, "-is", &chat);
    let about = Chat::new(Provider::Claude, None).unwrap();
    let sift = |word: &str, enough: usize| {
        let raw = crate::seek::Raw::new(&crate::seek::Words::new(word));
        let mut found = Vec::new();
        let mut each = |m: crate::chat::Message| {
            found.push(m.text.split(' ').next().unwrap().to_owned());
            found.len() < enough
        };
        Archive::sift(
            &vault.log(&chat),
            &about,
            &|lines| raw.last(lines),
            &|| true,
            &mut each,
        )
        .unwrap();
        found
    };
    assert_eq!(sift("LİMAN", 2), ["8999.", "8998."]);
    assert_eq!(sift("4321. liman", 9), ["4321."]);
    assert!(sift("tayfun", 1).is_empty());
    assert!(!vault.log(&chat).exists(), "nothing was unpacked for it");
    // Whoever has enough with none of the last lines hears every one.
    assert_eq!(sift("liman", 100_000).len(), 9000 + 64);
    // One that is far from the end, among many that look right, is found as well.
    let mut found = None;
    let mut each = |m: crate::chat::Message| {
        let n: usize = m.text.split('.').next().unwrap().parse().unwrap();
        found = (n % 5000 == 77).then_some(n);
        found.is_none()
    };
    let raw = crate::seek::Raw::new(&crate::seek::Words::new("liman"));
    let last = |lines: &[u8]| raw.last(lines);
    Archive::sift(&vault.log(&chat), &about, &last, &|| true, &mut each).unwrap();
    assert_eq!(found, Some(5077), "the last one of them");
    assert!(!vault.log(&chat).exists(), "nothing was unpacked for that");
}
#[test]
fn lines_are_found_across_the_parts_in_which_they_are_read() {
    let text: String = (0..60_000)
        .map(|n| format!("satır {n} {}\n", "x".repeat(n % 90)))
        .collect();
    let points = |bytes: &[u8]| {
        let text = "satır 1999".as_bytes();
        bytes.windows(text.len()).rposition(|w| w == text)
    };
    let (lines, all) =
        super::super::lines::pointed(&mut text.as_bytes(), &points, &|| true).unwrap();
    let names: Vec<_> = lines
        .iter()
        .map(|line| {
            String::from_utf8_lossy(line)
                .split(' ')
                .nth(1)
                .unwrap()
                .to_owned()
        })
        .collect();
    let own: Vec<_> = (19_990..20_000).map(|n| n.to_string()).collect();
    assert_eq!((names[0].as_str(), &names[1..]), ("1999", &own[..]));
    assert!(all);
    let (lines, _) = super::super::lines::pointed(
        &mut &b"a\nson"[..],
        &|b| b.iter().rposition(|b| *b == b's'),
        &|| true,
    )
    .unwrap();
    assert_eq!(lines, [b"son"]);
}

/// Writes into a file without its age being changed.
fn change(path: &Path, change: impl FnOnce(&mut Vec<u8>)) {
    let at = path.metadata().unwrap().modified().unwrap();
    let mut data = fs::read(path).unwrap();
    change(&mut data);
    fs::write(path, data).unwrap();
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(at).unwrap()
}

#[test]
fn a_replacement_pack_with_the_same_stamp_invalidates_the_old_copy() {
    let home = Home::new("replaced-copy");
    let id = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &id).unwrap();
    let stamp = vault.card(&id).unwrap().stamp;
    let log = home.log("-is", &id);
    let original = fs::read_to_string(vault.open(&id).unwrap()).unwrap();
    let at = original.find("Kargo").unwrap();
    change(&log, |data| data[at] = b'B');
    pack(&home, "-is", &id).unwrap();
    assert_eq!(vault.card(&id).unwrap().stamp, stamp);
    remove(&home, "-is", &id);
    assert_eq!(
        fs::read_to_string(vault.open(&id).unwrap()).unwrap(),
        original.replacen("Kargo", "Bargo", 1)
    );
}

#[test]
fn a_failed_extraction_cannot_return_an_outdated_copy() {
    let home = Home::new("stale-copy");
    let id = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &id).unwrap();
    let copy = vault.open(&id).unwrap();
    let original = fs::read_to_string(&copy).unwrap();
    put(&home.log("-is", &id), &original.repeat(2), 30);
    pack(&home, "-is", &id).unwrap();
    assert_eq!(fs::read_to_string(&copy).unwrap(), original);
    change(&vault.pack_file(&id), |data| data[0] ^= 1);
    assert!(vault.open(&id).is_err());
}

#[test]
fn a_failed_cache_invalidation_stops_replacement() {
    let home = Home::new("blocked-marker");
    let id = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &id).unwrap();
    let copy = vault.open(&id).unwrap();
    let mark = copy.with_file_name("used");
    fs::remove_file(&mark).unwrap();
    fs::create_dir(&mark).unwrap();
    let original = fs::read_to_string(&copy).unwrap();
    let log = home.log("-is", &id);
    put(&log, &original.repeat(2), 30);
    assert!(pack(&home, "-is", &id).is_err());
    assert_eq!(fs::read_to_string(&copy).unwrap(), original);
    assert_eq!(fs::read_to_string(&log).unwrap(), original.repeat(2));
}

fn aside(home: &Home) -> usize {
    let packs = fs::read_dir(home.places.own.join("old-chats/packs")).unwrap();
    let names = packs.map(|f| f.unwrap().file_name().to_string_lossy().into_owned());
    names.filter(|name| name.contains(".damaged-")).count()
}
#[test]
fn what_only_the_pack_has_is_never_lost() {
    let home = Home::new("only");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    let log = home.log("-is", &chat);
    let first = fs::read_to_string(&log).unwrap();
    // It is longer now, but it does not begin with what the pack has.
    let other = first.replace("Kargo", "Fatura") + &first;
    put(&log, &other, 30);
    let told = pack(&home, "-is", &chat).err().unwrap();
    assert_eq!(told.kind(), io::ErrorKind::AlreadyExists);
    super::back(Account::default(), &chat).unwrap();
    assert!(vault.card(&chat).is_some());
    home.policy(|p| (p.limit, p.archive) = (1, true));
    let done = home.sweep(&[]).unwrap();
    assert_eq!((done.deleted, done.failed), (0, 1));
    assert_eq!(fs::read_to_string(&log).unwrap(), other);
    let copy = vault.open(&chat).unwrap();
    assert_eq!(fs::read_to_string(copy).unwrap(), first);
}
#[test]
fn a_file_that_is_missing_beside_the_chat_comes_from_the_pack() {
    let home = Home::new("beside");
    let chat = home.chat("-is", 1, 40);
    let agent = home
        .project("-is")
        .join(format!("{chat}/subagents/agent-a1.jsonl"));
    let words = fs::read_to_string(&agent).unwrap();
    let vault = pack(&home, "-is", &chat).unwrap();
    // It goes on, and has lost its folder.
    let log = home.log("-is", &chat);
    let text = fs::read_to_string(&log).unwrap();
    put(&log, &text.repeat(2), 35);
    fs::remove_dir_all(log.with_extension("")).unwrap();
    pack(&home, "-is", &chat).unwrap();
    assert_eq!(fs::read_to_string(&agent).unwrap(), words);
    let age = agent.metadata().unwrap().modified().unwrap().elapsed();
    assert!(age.unwrap() > FRESH, "it does not count as used today");
    let copy = vault.open(&chat).unwrap().with_extension("");
    assert!(copy.join("subagents/agent-a1.jsonl").is_file());
    // The same when it is not packed anew, but goes on in its place.
    put(&log, &text.repeat(3), 0);
    fs::remove_dir_all(log.with_extension("")).unwrap();
    home.sweep(&[]).unwrap();
    assert!(vault.card(&chat).is_none() && agent.is_file());
    assert_eq!(fs::read_to_string(&log).unwrap(), text.repeat(3));
}
#[test]
fn a_pack_is_read_once_more_before_its_chat_goes() {
    let home = Home::new("sure");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    let before = all(&home.places.projects());
    let good = fs::read(vault.pack_file(&chat)).unwrap();
    change(&vault.pack_file(&chat), |data| {
        let at = data.len() / 2;
        data[at] ^= 0x55
    });
    home.policy(|p| (p.limit, p.archive) = (1, true));
    let done = home.sweep(&[]).unwrap();
    assert_eq!((done.deleted, done.failed), (1, 0));
    assert_eq!(fs::read(vault.pack_file(&chat)).unwrap().len(), good.len());
    assert_eq!(aside(&home), 1, "the damaged one is not thrown away");
    super::back(Account::default(), &chat).unwrap();
    assert_eq!(all(&home.places.projects()), before);
}
#[test]
fn a_damaged_pack_does_not_stop_a_chat_that_goes_on() {
    let home = Home::new("broken");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    let log = home.log("-is", &chat);
    let text = fs::read_to_string(&log).unwrap().repeat(2);
    put(&log, &text, 30);
    change(&vault.pack_file(&chat), |data| data.truncate(60));
    // Without knowing what is in it, it stays when the chat is asked for.
    super::back(Account::default(), &chat).unwrap();
    assert!(vault.has(&chat));
    pack(&home, "-is", &chat).unwrap();
    assert_eq!(aside(&home), 1);
    let copy = vault.open(&chat).unwrap();
    assert_eq!(fs::read_to_string(copy).unwrap(), text);
}
#[test]
#[cfg(unix)]
fn a_link_in_its_place_leads_nothing_out_of_the_folder() {
    let home = Home::new("links");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    remove(&home, "-is", &chat);
    let outside = home.dir.join("baska");
    fs::create_dir_all(&outside).unwrap();
    let dir = home.project("-is").join(&chat);
    let _ = fs::remove_dir_all(&dir);
    std::os::unix::fs::symlink(&outside, &dir).unwrap();
    assert!(super::back(Account::default(), &chat).is_err());
    assert!(all(&outside).is_empty() && !home.log("-is", &chat).exists());
    assert!(vault.card(&chat).is_some());
    fs::remove_file(&dir).unwrap();
    super::back(Account::default(), &chat).unwrap();
    assert!(home.log("-is", &chat).is_file());
}
#[test]
fn what_an_interrupted_return_has_left_goes_with_the_next_one() {
    let home = Home::new("left");
    let chat = home.chat("-is", 1, 40);
    let before = all(&home.places.projects());
    pack(&home, "-is", &chat).unwrap();
    remove(&home, "-is", &chat);
    let dir = home.project("-is");
    let left = [
        format!("{chat}.jsonl.back.tmp-1a"),
        format!("{chat}/subagents/agent-a1.jsonl.back.tmp-1a"),
    ];
    for name in &left {
        put(&dir.join(name), "yarım", 1)
    }
    // That of another chat is not ours to clear away.
    let other = format!("{}.jsonl.back.tmp-1a", id(2));
    put(&dir.join(&other), "x", 1);
    super::back(Account::default(), &chat).unwrap();
    let mut now = all(&home.places.projects());
    assert!(now.remove(&format!("-is/{other}")).is_some());
    assert_eq!(now, before);
}
#[test]
fn a_pack_that_holds_more_than_its_card_says_is_refused() {
    let home = Home::new("bomb");
    let chat = home.chat("-is", 1, 40);
    let vault = pack(&home, "-is", &chat).unwrap();
    remove(&home, "-is", &chat);
    let mut tar = tar::Writer::new(gzip::Gzip::new(Vec::new()).unwrap());
    let large = 4 << 20;
    let mut zeros = io::Read::take(io::repeat(0), large);
    tar.add(&format!("{chat}.jsonl"), large, 0, &mut zeros)
        .unwrap();
    let pack = tar.finish().unwrap().finish().unwrap();
    fs::write(vault.pack_file(&chat), pack).unwrap();
    assert!(vault.open(&chat).is_err() && super::back(Account::default(), &chat).is_err());
    assert!(all(&home.places.projects()).is_empty());
}
#[test]
fn a_search_is_no_use_of_a_chat_and_reading_is() {
    use crate::{archive::Archive, chat::Chat, model::Provider};
    let home = Home::new("used");
    // A chat is noted once in an hour, and other tests read some, too.
    let chat = home.chat("-is", 7001, 40);
    let log = home.log("-is", &chat);
    let about = Chat::new(Provider::Claude, None).unwrap();
    let note = home.places.own.join(SEEN).join(&chat);
    let seek = |path: &Path| {
        let last = |lines: &[u8]| lines.len().checked_sub(1);
        Archive::sift(path, &about, &last, &|| true, &mut |_| true).unwrap()
    };
    seek(&log);
    assert!(!note.exists());
    let vault = pack(&home, "-is", &chat).unwrap();
    remove(&home, "-is", &chat);
    seek(&vault.log(&chat));
    assert!(!note.exists());
    Archive::new(&vault.log(&chat), &about, "").unwrap();
    assert!(note.is_file(), "also while there is no limit yet");
}
#[test]
fn another_folder_of_claude_has_its_own_choices_and_archive() {
    let home = Home::new("mark");
    let usual = home.dir.join(".claude");
    fs::create_dir_all(&usual).unwrap();
    assert_eq!(mark_of(&usual, &home.dir), "");
    assert_eq!(mark_of(&home.dir.join("claude/../.claude"), &home.dir), "");
    let other = mark_of(&home.places.claude, &home.dir);
    assert_eq!(other.len(), 17);
    assert_eq!(other, mark_of(&home.places.claude, &home.dir));
    assert_ne!(other, mark_of(&home.dir.join("claude/projects"), &home.dir));
    // The name stands on disks, so it must be the same in every version.
    let fixed = mark_of(Path::new("/yok/claude"), Path::new("/yok"));
    assert_eq!(fixed, "-8fa7e0defea97a4a");
}

#[test]
fn unreadable_cards_cannot_silently_replace_a_different_chats_only_pack() {
    for missing in [false, true] {
        let home = Home::new(if missing { "card-gone" } else { "card-broken" });
        let chat = home.chat("-original", 45, 40);
        let vault = pack(&home, "-original", &chat).unwrap();
        let bytes = fs::read(vault.pack_file(&chat)).unwrap();
        let info = vault
            .pack_file(&chat)
            .with_file_name(format!("{chat}.json"));
        remove(&home, "-original", &chat);
        if missing {
            fs::remove_file(info).unwrap();
        } else {
            fs::write(info, b"{").unwrap();
        }
        assert_eq!(home.chat("-other", 45, 40), chat);
        assert!(pack(&home, "-other", &chat).is_err());
        assert_eq!(fs::read(vault.pack_file(&chat)).unwrap(), bytes);
        assert!(home.log("-other", &chat).is_file());
    }
}

#[test]
fn quota_rechecks_the_pack_under_lock_after_packing() {
    let home = Home::new("quota-recheck");
    let id = home.chat("-is", 1, 60);
    let spot = Spot::new(&home.places.projects(), "-is", &id).unwrap();
    let vault = home.places.vault();
    let (_, files) = vault.pack(&spot, "-is", &id, true).unwrap();
    // Corruption between the first comparison and quota cleanup keeps the size and age.
    change(&vault.pack_file(&id), |data| data[0] ^= 1);
    let _lock = vault.lock().unwrap();
    let card = vault.card(&id).unwrap();
    assert!(!vault.covers(&card, "-is", &spot, &files));
}

#[test]
fn retention_rechecks_the_pack_even_with_unchanged_size_and_age() {
    let home = Home::new("retention-recheck");
    let id = home.chat("-is", 1, 60);
    settings::write(&home.places.claude, &home.places.managed, Some(90)).unwrap();
    home.policy(|p| (p.archive, p.wish) = (true, Some(30)));
    let vault = home.places.vault();
    let done = sweep(&home.places, &Default::default(), &mut |_, _| {
        change(&vault.pack_file(&id), |data| data[0] ^= 1);
    });
    assert!(done.is_err());
    assert_eq!(home.places.period().days, 90);
    assert_eq!(Policy::read(&home.places).wish, Some(30));
    home.sweep(&[]).unwrap();
    assert_eq!(home.places.period().days, 30);
    assert!(vault.open(&id).is_ok());
}

#[test]
fn a_failed_first_card_write_allows_retry_after_the_chat_grows() {
    let home = Home::new("first-card-write");
    let id = home.chat("-is", 1, 60);
    let vault = home.places.vault();
    let card = vault.pack_file(&id).with_file_name(format!("{id}.json"));
    fs::create_dir_all(&card).unwrap();
    assert!(pack(&home, "-is", &id).is_err());
    fs::remove_dir(card).unwrap();
    let log = home.log("-is", &id);
    let longer = fs::read_to_string(&log).unwrap() + "{}\n";
    put(&log, &longer, 40);
    pack(&home, "-is", &id).unwrap();
    assert_eq!(
        fs::read_to_string(vault.open(&id).unwrap()).unwrap(),
        longer
    );
}

#[test]
fn an_identical_orphan_can_recover_a_missing_but_not_a_corrupt_card() {
    let home = Home::new("orphan-retry");
    let id = home.chat("-is", 1, 60);
    let vault = pack(&home, "-is", &id).unwrap();
    let pack_file = vault.pack_file(&id);
    let bytes = fs::read(&pack_file).unwrap();
    let card = pack_file.with_file_name(format!("{id}.json"));
    fs::write(&card, b"{").unwrap();
    assert!(pack(&home, "-is", &id).is_err());
    assert_eq!(fs::read(&card).unwrap(), b"{");
    fs::remove_file(card).unwrap();
    pack(&home, "-is", &id).unwrap();
    assert_eq!(fs::read(pack_file).unwrap(), bytes);
    let original = all(&home.project("-is"));
    remove(&home, "-is", &id);
    vault.back(&home.places.projects(), &id).unwrap();
    assert_eq!(all(&home.project("-is")), original);
}

#[test]
fn the_only_live_copy_is_kept_if_the_pack_cannot_be_read_using_its_card() {
    let home = Home::new("card-too-small");
    let id = home.chat("-is", 46, 80);
    let vault = pack(&home, "-is", &id).unwrap();
    let mut card = vault.card(&id).unwrap();
    card.bytes = 0;
    let file = vault.pack_file(&id).with_file_name(format!("{id}.json"));
    fs::write(file, card.encode()).unwrap();
    home.policy(|p| (p.archive, p.limit) = (true, 1));
    let _ = home.sweep(&[]);
    assert!(home.log("-is", &id).is_file() || vault.open(&id).is_ok());
}

#[test]
fn identical_files_in_a_different_project_cannot_share_an_archive_identity() {
    let h = Home::new("archive-moved-project");
    let id = h.chat("-original", 7001, 60);
    let vault = pack(&h, "-original", &id).unwrap();
    fs::rename(h.project("-original"), h.places.projects().join("-another")).unwrap();
    assert!(pack(&h, "-another", &id).is_err());
    assert_eq!(vault.card(&id).unwrap().project, "-original");
    assert!(h.log("-another", &id).is_file());
}

#[test]
fn a_recently_read_chat_is_protected_independently_for_each_account() {
    let h = Home::new("separate-read-notes");
    let b = h.dir.join("second-account");
    let id = h.chat("-a", 7002, 60);
    super::super::note(&h.places.own, &id);
    super::super::note(&b, &id);
    assert!(h.places.own.join(SEEN).join(&id).is_file());
    assert!(b.join(SEEN).join(&id).is_file());
}
