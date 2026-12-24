//! The index file belongs to somebody else, so anything can be in it.
use super::*;
use crate::git::snapshot::index::parse;

#[test]
fn a_damaged_index_is_refused() {
    let lab = Lab::with_files();
    lab.git(&["update-index", "--skip-worktree", "oku.txt"]);
    for version in ["3", "4"] {
        lab.git(&["update-index", "--index-version", version]);
        let data = fs::read(lab.path(".git/index")).unwrap();
        let good = parse(&data, false).unwrap();
        let names: Vec<_> = good.rows.iter().map(|r| r.path.as_slice()).collect();
        let expected = [
            "kaynak/-ş işlev.rs",
            "kaynak/ana dosya.rs",
            "oku.txt",
            "silinecek.txt",
        ];
        assert_eq!(names, expected.map(str::as_bytes));
        assert!(good.rows[2].absent && !good.partial);
        for n in 0..data.len() {
            // Cut off between two extensions it still has every file.
            let short = parse(&data[..n], false);
            assert!(short.is_none_or(|i| i.rows.len() == 4), "{n}");
            for value in [0, 0x7f, 0xff, data[n] ^ 0x80] {
                let mut odd = data.clone();
                odd[n] = value;
                // Whatever this says, it comes back.
                let _ = (parse(&odd, false), parse(&odd, true));
            }
        }
    }
}

#[test]
fn a_small_index_cannot_ask_for_endless_memory() {
    let count = 20_000_u32;
    let mut data = b"DIRC\0\0\0\x04".to_vec();
    data.extend(count.to_be_bytes());
    let long = vec![b'a'; 60_000];
    for n in 0..count {
        data.extend([0; 62]);
        // Keeps the whole name before and adds one letter.
        data.push(0);
        data.extend_from_slice(if n == 0 { &long } else { b"b" });
        data.push(0);
    }
    data.extend([0; 20]);
    assert!(parse(&data, false).is_none());
}
