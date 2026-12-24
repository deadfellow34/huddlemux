//! Turns that nobody would think of, compared with a plain look at the files.
use super::*;
use std::collections::BTreeSet;

/// The same numbers in every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.roll(from.len())]
    }
}

const NAMES: [&str; 12] = [
    "a.txt",
    "-b.txt",
    "ğ dosya.txt",
    "c",
    "c/iç.txt",
    "c/derin/daha.txt",
    "src/ana.rs",
    "src/yan 'dal'.rs",
    "src/alt/ş.rs",
    "günlük.log",
    "src/iz.log",
    "z/z/z",
];

/// Files with their run bit and content.
type Seen = BTreeMap<String, (bool, Vec<u8>)>;

/// Everything on disk that is ignored, or everything that is not. Folders do not count.
fn seen(lab: &Lab, ignored: bool) -> Seen {
    let git = lab.path(".git");
    let all = listing(&lab.repo).into_keys();
    all.filter(|p| !p.starts_with(&git) && !p.is_dir())
        .map(|p| {
            #[cfg(unix)]
            let run = std::os::unix::fs::PermissionsExt::mode(&p.metadata().unwrap().permissions());
            #[cfg(not(unix))]
            let run = 0;
            let name = p.strip_prefix(&lab.repo).unwrap().to_str().unwrap();
            (
                name.replace('\\', "/"),
                (run & 0o100 != 0, fs::read(&p).unwrap()),
            )
        })
        // A folder can get such a name too.
        .filter(|(name, _)| name.split('/').any(|part| part.ends_with(".log")) == ignored)
        .collect()
}

fn step(lab: &Lab, dice: &mut Dice) {
    let name = dice.pick(&NAMES);
    let path = lab.path(name);
    match dice.roll(13) {
        0..=5 => {
            // A file in the way of a folder, or the other way round.
            for parent in path.ancestors().skip(1).take_while(|p| *p != lab.repo) {
                let _ = fs::remove_file(parent);
            }
            let _ = fs::remove_dir_all(&path);
            // Few sizes and few words, so that equal ones meet.
            let word = dice.pick(&["bir\n", "iki\n", "üç\r\n", ""]);
            lab.write(name, word.repeat(dice.roll(4)));
        }
        6 | 7 => {
            let _ = fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path));
        }
        8 => {
            let to = lab.path(dice.pick(&NAMES));
            if to.parent().is_some_and(Path::is_dir) && !to.is_dir() {
                let _ = fs::rename(&path, to);
            }
        }
        #[cfg(unix)]
        9 if path.is_file() => {
            use std::os::unix::fs::PermissionsExt;
            let mode = [0o755, 0o644, 0o700][dice.roll(3)];
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        }
        10 => lab.git(&["add", "-A"]),
        11 => lab.git(&["commit", "-q", "--allow-empty", "-am", "ajan"]),
        12 => {
            // Only possible for a tracked file.
            let mark = dice.pick(&["--assume-unchanged", "--skip-worktree"]);
            lab.run(&lab.repo, &["update-index", mark, name]);
        }
        _ => {}
    }
}

/// The list must name exactly the files that differ, each with the right kind.
fn check(changes: &[FileChange], was: &Seen, now: &Seen, turn: usize) {
    // A rename is a deleted and a created file.
    let found = changes.iter().flat_map(|f| f.from.iter().chain([&f.path]));
    let all = was.keys().chain(now.keys());
    let expected = all.filter(|p| was.get(*p) != now.get(*p));
    assert_eq!(
        found.collect::<BTreeSet<_>>(),
        expected.collect::<BTreeSet<_>>(),
        "turn {turn}"
    );
    for f in changes {
        let kind = match (was.contains_key(&f.path), now.contains_key(&f.path)) {
            (false, true) if f.from.is_some() => Kind::Renamed,
            (false, true) => Kind::Created,
            (true, false) => Kind::Deleted,
            _ => Kind::Modified,
        };
        assert_eq!(f.kind, kind, "turn {turn}: {f:?}");
    }
}

/// Takes everything back and returns what could not go back.
fn take_back(
    lab: &Lab,
    store: &Store,
    (before, after): (&Snapshot, &Snapshot),
    changes: Vec<FileChange>,
) -> BTreeSet<String> {
    // An ignored file can be in the way of an old one, or it got a name that is not ignored. It
    // has to stay.
    let reasons = [
        "Yerinde başka bir dosya var",
        "Bu turdan eski, tek kopyası olabilir",
    ];
    let paths: Vec<_> = changes.into_iter().map(|f| f.path).collect();
    match Restore::prepare(store, &lab.repo, before, after, &paths) {
        Ok(plan) => {
            assert!(plan.left().iter().all(|l| reasons.contains(&l.reason)));
            let left = plan.left().iter().map(|l| l.path.clone()).collect();
            plan.apply().unwrap();
            left
        }
        Err(text) => {
            let rows = reasons.iter().map(|r| text.matches(r).count());
            assert_eq!(rows.sum::<usize>(), paths.len(), "{text}");
            paths.into_iter().collect()
        }
    }
}

#[test]
fn every_turn_is_seen_and_can_be_taken_back() {
    let mut dice = Dice(0x5eed_0f0f_a2b3_c4d5);
    let lab = Lab::new();
    lab.write(".gitignore", "*.log\n");
    lab.commit();
    let store = lab.store();
    let mut last = lab.take(&store);
    for turn in 0..16 {
        let (was, unseen) = (seen(&lab, false), seen(&lab, true));
        for _ in 0..=dice.roll(12) {
            step(&lab, &mut dice);
        }
        let ignored = seen(&lab, true);
        let after = lab.take(&store);
        let changes = store.changes(&last, &after).unwrap();
        check(&changes, &was, &seen(&lab, false), turn);
        // Every second turn is taken back, and the next one goes on from there.
        if turn % 2 == 0 && !changes.is_empty() {
            let left = take_back(&lab, &store, (&last, &after), changes);
            let reason = !(ignored.is_empty() && unseen.is_empty());
            assert!(left.is_empty() || reason, "turn {turn} {left:?}");
            let back = seen(&lab, false);
            let all = was.keys().chain(back.keys());
            let wrong = all.filter(|p| was.get(*p) != back.get(*p) && !left.contains(*p));
            assert_eq!(wrong.collect::<Vec<_>>(), [""; 0], "turn {turn}, {left:?}");
            assert_eq!(seen(&lab, true), ignored, "turn {turn}");
        }
        last = lab.take(&store);
    }
}
