//! The terminal app for other computers, inside the window: ssh/install.rs copies it there
//! after a press of the user. HUDDLEMUX_FAR_DIR (or ORTAK_FAR_DIR) names the folder with
//! the programs. Without it the window is built as ever and offers to install nothing.
//!
//! A release build with that folder needs all three of them. While trying something, one is
//! enough, and the others are only missed.
use std::{env, fmt::Write as _, fs, io::Write as _, path::Path};

const FOLDER: &str = "HUDDLEMUX_FAR_DIR";
const LEGACY_FOLDER: &str = "ORTAK_FAR_DIR";
/// Whether a program begins like one for this system.
type Fits = fn(&[u8]) -> bool;
/// The name in the folder, the name in install.rs, and what tells it apart.
const ALL: [(&str, &str, Fits); 3] = [
    ("huddlemux-macos-arm64", "Mac", |b| {
        b.starts_with(&[0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1])
    }),
    ("huddlemux-linux-x64", "Linux", |b| {
        b.starts_with(b"\x7fELF\x02\x01") && b.get(18..20) == Some(&[0x3e, 0])
    }),
    ("huddlemux-windows-x64.exe", "Windows", |b| {
        let at = b.get(60..64).map(|n| n.try_into().unwrap());
        let at = at.map_or(0, |n| u32::from_le_bytes(n) as usize);
        b.starts_with(b"MZ") && b.get(at..at + 6) == Some(b"PE\0\0\x64\x86")
    }),
];

/// Writes `far.rs` for install.rs. `version` is that of the window, with its commit: a
/// program of another version would be refused on the other computer, after the transfer.
pub fn pack(version: &str) {
    println!("cargo::rerun-if-env-changed={FOLDER}");
    println!("cargo::rerun-if-env-changed={LEGACY_FOLDER}");
    println!("cargo::rerun-if-changed=packaging/far.rs");
    let out = env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    let mut list = String::new();
    let release = env::var("PROFILE").is_ok_and(|p| p == "release");
    let chosen = env::var_os(FOLDER)
        .filter(|folder| !folder.is_empty())
        .or_else(|| env::var_os(LEGACY_FOLDER).filter(|folder| !folder.is_empty()));
    if let Some(folder) = chosen {
        let folder = Path::new(&folder);
        for (name, system, fits) in ALL {
            let path = folder.join(name);
            println!("cargo::rerun-if-changed={}", path.display());
            let Ok(program) = fs::read(&path) else {
                assert!(
                    !release,
                    "{FOLDER}: {name} is missing. A release needs all three programs."
                );
                println!(
                    "cargo::warning={FOLDER}: {name} is missing, so the window cannot install it."
                );
                continue;
            };
            assert!(fits(&program), "{FOLDER}: {name} is for another system.");
            assert!(
                says(&program, &format!("huddlemux {version}")),
                "{FOLDER}: {name} is not Huddlemux {version}. Build it from the same commit."
            );
            let packed = out.join(format!("{name}.packed"));
            fs::write(&packed, shrink(&program)).unwrap();
            writeln!(
                list,
                "Program {{ system: System::{system}, size: {}, packed: include_bytes!({packed:?}) }},",
                program.len()
            )
            .unwrap()
        }
        assert!(
            !list.is_empty(),
            "{FOLDER}: no program in {}",
            folder.display()
        );
    } else if release {
        println!(
            "cargo::warning={FOLDER} is not set, so this window cannot install Huddlemux on other computers."
        );
    }
    let list = format!("const STOCK: &[Program] = &[{list}];\n");
    fs::write(out.join("far.rs"), list).unwrap();
}
/// The words of `huddlemux --version` stand in the program as they are.
fn says(program: &[u8], words: &str) -> bool {
    let words = words.as_bytes();
    let mut rest = program;
    while let Some(at) = rest.iter().position(|b| *b == words[0]) {
        if rest[at..].starts_with(words) {
            return true;
        }
        rest = &rest[at + 1..]
    }
    false
}
fn shrink(program: &[u8]) -> Vec<u8> {
    let best = flate2::Compression::best();
    let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), best);
    packed.write_all(program).unwrap();
    packed.finish().unwrap()
}
