//! What the build scripts write into the programs for Windows.
#[allow(dead_code)]
#[path = "../desktop/packaging/stamp.rs"]
mod stamp;
use std::process::Command;

const ICO: &[u8] = include_bytes!("../desktop/packaging/huddlemux.ico");

fn word(data: &[u8], at: usize) -> usize {
    u16::from_le_bytes([data[at], data[at + 1]]).into()
}
fn long(data: &[u8], at: usize) -> usize {
    word(data, at) | word(data, at + 2) << 16
}
/// Kind, number and data of every resource, read as a linker does it.
fn read(res: &[u8]) -> Vec<(usize, usize, &[u8])> {
    let (mut at, mut found) = (0, Vec::new());
    while at < res.len() {
        let start = at + long(res, at + 4);
        let end = start + long(res, at);
        found.push((word(res, at + 10), word(res, at + 14), &res[start..end]));
        at = end.next_multiple_of(4);
    }
    found
}

#[test]
fn the_icon_and_the_properties_are_whole() {
    let program = stamp::Program {
        file: "deneme",
        title: "Deneme uygulaması",
        about: "Dener.",
    };
    let res = stamp::resources(ICO, &program, [1, 2, 3, 456], "1.2.3+abcdef0");
    let found = read(&res);
    assert_eq!(found[0], (0, 0, &[][..]));

    let group = found.iter().find(|r| r.0 == 14).unwrap().2;
    let sizes: Vec<_> = group[6..]
        .chunks(14)
        .map(|entry| {
            let picture = found.iter().find(|r| (r.0, r.1) == (3, word(entry, 12)));
            assert_eq!(picture.unwrap().2.len(), long(entry, 8));
            entry[0]
        })
        .collect();
    assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 128, 0]);

    let info = found.iter().find(|r| r.0 == 16).unwrap().2;
    assert_eq!(word(info, 0), info.len());
    // The fixed part: 1.2.3.456 stands there as two numbers.
    assert_eq!(long(info, 40), 0xfeef_04bd);
    assert_eq!((long(info, 48), long(info, 52)), (0x1_0002, 0x3_01c8));
    let text: Vec<u16> = info.chunks(2).map(|c| word(c, 0) as u16).collect();
    let text = String::from_utf16_lossy(&text);
    for part in [
        "Deneme uygulaması\0",
        "Aytuğ Yayman\0",
        "1.2.3.456\0",
        "1.2.3+abcdef0\0",
        "deneme.exe\0",
        "041F04B0\0",
    ] {
        assert!(text.contains(part), "{part}");
    }
}

#[test]
fn the_version_is_the_number_and_perhaps_a_commit() {
    let out = Command::new(env!("CARGO_BIN_EXE_huddlemux"))
        .arg("--version")
        .output()
        .unwrap();
    let told = String::from_utf8(out.stdout).unwrap();
    // The installers compare what stands before the plus.
    let (number, commit) = told.trim().split_once('+').unwrap_or((told.trim(), "0"));
    assert_eq!(number, concat!("huddlemux ", env!("CARGO_PKG_VERSION")));
    assert!(commit.bytes().all(|b| b.is_ascii_hexdigit()), "{told}");
}
