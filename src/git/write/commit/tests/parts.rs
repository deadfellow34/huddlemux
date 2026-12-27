use super::super::super::super::status::file_diff;
use super::*;

/// Lines that were added have the same ones around them, so only the numbers tell the place.
fn text(at: &[(usize, &str)]) -> String {
    let line = |n: usize| match at.iter().find(|(place, _)| *place == n) {
        Some((_, own)) => format!("{own}\naynı\n"),
        None => "aynı\n".into(),
    };
    (0..60).map(line).collect()
}
/// The choice of these blocks as the user sees them now.
fn part(r: &Repo, path: &str, blocks: &[usize]) -> Part {
    let now = status(&r.dir).unwrap();
    let change = now.changes.iter().find(|c| c.path == path).unwrap();
    Part {
        path: path.into(),
        blocks: blocks.iter().copied().collect(),
        stamp: stamp(&file_diff(&r.dir, change).unwrap()),
    }
}
fn blocks() -> Repo {
    let r = Repo::new();
    r.write("a.txt", &text(&[]));
    r.commit("aynı satırlar");
    let new = text(&[(5, "bir\nbir\nbir"), (25, "iki"), (45, "üç")]);
    r.write("a.txt", &new);
    r
}

#[test]
fn only_the_chosen_blocks_are_committed_and_each_at_its_place() {
    for (chosen, held) in [
        (&[0][..], text(&[(5, "bir\nbir\nbir")])),
        (&[1], text(&[(25, "iki")])),
        (&[2], text(&[(45, "üç")])),
        (&[0, 2], text(&[(5, "bir\nbir\nbir"), (45, "üç")])),
    ] {
        let r = blocks();
        let disk = r.read("a.txt");
        r.write("alt/b.txt", "bütünüyle\n");
        // What was staged of the file before does not matter.
        r.git(&["add", "a.txt"]);
        let part = part(&r, "a.txt", chosen);
        let plan = prepare(&r, "Parça", &["a.txt", "alt/b.txt"], None).unwrap();
        finish(plan.with(&[part]).unwrap()).0.unwrap();
        assert_eq!(at_head(&r, "a.txt"), held.trim_end(), "{chosen:?}");
        assert_eq!(at_head(&r, "alt/b.txt"), "bütünüyle");
        assert_eq!(
            (r.read("a.txt"), short_status(&r)),
            (disk, " M a.txt".into())
        );
    }
}

#[test]
fn a_file_that_changed_after_the_choice_is_refused() {
    let r = blocks();
    let old = part(&r, "a.txt", &[1]);
    let plan = || prepare(&r, "Parça", &["a.txt"], None).unwrap();
    let ready = plan().with(std::slice::from_ref(&old)).unwrap();
    r.write("a.txt", &text(&[(25, "iki"), (45, "başka")]));
    let head = r.head();
    // Before the commit is prepared, and between that and the start.
    let why = plan().with(&[old]).unwrap_err();
    assert!(why.starts_with("a.txt blokları seçtikten sonra değişti."));
    assert!(finish(ready).0.is_err() && r.head() == head);
    for none in [&[][..], &[7]] {
        assert!(plan().with(&[part(&r, "a.txt", none)]).is_err());
    }
}

#[test]
fn a_file_without_blocks_of_its_own_goes_in_whole() {
    let r = Repo::new();
    r.write("yeni.txt", "bir\n");
    r.git(&["mv", "a.txt", "ad.txt"]);
    r.write("ad.txt", "bir\niki\nüç\ndört\n");
    for name in ["yeni.txt", "ad.txt"] {
        let part = part(&r, name, &[0]);
        let plan = prepare(&r, "Parça", &[name], None).unwrap();
        assert!(
            plan.with(&[part]).unwrap_err().contains("bölünemiyor"),
            "{name}"
        );
    }
}

#[test]
fn letters_and_line_ends_stay_as_they_are() {
    let r = Repo::new();
    let line = |n: u8| [b'a' + n % 26, b'a' + n / 26, 0xfe, b'\r', b'\n'];
    let old: Vec<u8> = (0..30).flat_map(line).collect();
    std::fs::write(r.path("eski.txt"), &old).unwrap();
    r.commit("Windows-1254");
    let mut new = old.clone();
    new[0] = 0xfd;
    new.extend_from_slice(b"son \xf0");
    std::fs::write(r.path("eski.txt"), &new).unwrap();
    let part = part(&r, "eski.txt", &[1]);
    let plan = prepare(&r, "Parça", &["eski.txt"], None).unwrap();
    finish(plan.with(&[part]).unwrap()).0.unwrap();
    let mut held = old;
    held.extend_from_slice(b"son \xf0");
    std::fs::write(r.path("beklenen"), held).unwrap();
    let want = r.git(&["hash-object", "--no-filters", "beklenen"]);
    assert_eq!(r.git(&["rev-parse", "HEAD:eski.txt"]), want);
}

#[test]
fn blocks_can_join_the_last_commit() {
    let r = blocks();
    let part = part(&r, "a.txt", &[1]);
    let plan = Commit::amend(&r.dir, &r.head(), "aynı satırlar", &["a.txt".into()]).unwrap();
    finish(plan.with(&[part]).unwrap()).0.unwrap();
    assert_eq!(at_head(&r, "a.txt"), text(&[(25, "iki")]).trim_end());
    assert_eq!(r.git(&["rev-list", "--count", "HEAD"]), "2");
}

#[test]
fn review_reads_only_the_chosen_index_and_rejects_changed_content() {
    let r = blocks();
    let plan = || prepare(&r, "Parça", &["a.txt"], None).unwrap();
    let selected = plan().with(&[part(&r, "a.txt", &[1])]).unwrap();
    let (patch, cut) = selected.review().unwrap();
    assert!(!cut && patch.contains("+iki") && !patch.contains("+bir") && !patch.contains("+üç"));
    let head = r.head();
    assert!(
        plan()
            .run_reviewed(Some(&patch), &mut |_| (), &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(r.head(), head);
}
