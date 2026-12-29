//! The formats, against themselves and against the programs of the system.
use super::super::{gzip::Gzip, inflate::Gunzip, tar};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::process::{Command, Stdio};

fn packed(data: &[u8]) -> Vec<u8> {
    let mut out = Gzip::new(Vec::new()).unwrap();
    out.write_all(data).unwrap();
    out.finish().unwrap()
}
fn opened(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    Gunzip::new(data).read_to_end(&mut out).map(|_| out)
}
/// Numbers that look like chance, the same ones every time.
fn noise(n: usize) -> Vec<u8> {
    let mut seed = 0x1234_5678_9abc_def1_u64;
    let next = |_| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as u8
    };
    (0..n).map(next).collect()
}
fn samples() -> Vec<Vec<u8>> {
    let log = |n: usize| {
        let row = |i: usize| {
            format!(
                "{{\"type\":\"user\",\"n\":{i},\"text\":\"Merhaba dünya {}\"}}\n",
                i % 7
            )
        };
        (0..n).map(row).collect::<String>().into_bytes()
    };
    let mut mixed = log(3_000);
    mixed.extend(noise(300_000));
    mixed.extend(log(9_000));
    vec![
        vec![],
        vec![7],
        b"abc".to_vec(),
        vec![b'a'; 100_000],
        log(1),
        log(20_000),
        noise(700_000),
        // Exactly one piece, and one byte more or less.
        noise(256 * 1024),
        log(9_000)[..256 * 1024].to_vec(),
        log(9_000)[..256 * 1024 + 1].to_vec(),
        log(9_000)[..256 * 1024 - 1].to_vec(),
        mixed,
        // Counts like these make the deepest trees.
        (0..24u8).flat_map(|n| vec![n; 1 << (n / 2)]).collect(),
        {
            let (mut a, mut b) = (1usize, 1usize);
            (0..22u8)
                .flat_map(|n| {
                    (a, b) = (b, a + b);
                    vec![n * 3; a]
                })
                .collect()
        },
    ]
}

#[test]
fn what_is_packed_comes_out_as_it_was() {
    for data in samples() {
        assert!(
            opened(&packed(&data)).unwrap() == data,
            "{} bytes",
            data.len()
        );
    }
}
#[test]
fn a_log_becomes_much_smaller() {
    let data = &samples()[5];
    assert!(packed(data).len() * 8 < data.len());
}
#[test]
fn a_damaged_pack_never_passes_as_a_good_one() {
    let data = &samples()[4].repeat(300);
    let good = packed(data);
    for cut in [
        0,
        1,
        5,
        9,
        10,
        11,
        good.len() / 2,
        good.len() - 9,
        good.len() - 1,
    ] {
        assert!(opened(&good[..cut]).is_err(), "{cut}");
    }
    for at in 0..good.len() {
        // The time, the system and hints of the packer stand here, and count for nothing.
        if (4..10).contains(&at) {
            continue;
        }
        let mut bad = good.clone();
        bad[at] ^= 1 << (at % 8);
        assert!(opened(&bad).is_err(), "{at}");
    }
}
#[test]
fn chance_as_a_pack_neither_panics_nor_passes() {
    let noise = noise(40_000);
    for part in noise.chunks(200) {
        let mut bad = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
        bad.extend(part);
        assert!(opened(&bad).is_err());
    }
}

/// Runs a program of the system over these bytes. None where it is missing.
#[cfg(unix)]
fn through(program: &str, args: &[&str], data: &[u8]) -> Option<Vec<u8>> {
    let mut run = Command::new(program);
    run.args(args).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = run.stderr(Stdio::null()).spawn().ok()?;
    let mut input = child.stdin.take().unwrap();
    let data = data.to_owned();
    let write = std::thread::spawn(move || input.write_all(&data));
    let out = child.wait_with_output().unwrap();
    let _ = write.join();
    assert!(out.status.success(), "{program}");
    Some(out.stdout)
}
#[test]
#[cfg(unix)]
fn the_programs_of_the_system_open_our_packs_and_we_open_theirs() {
    for data in samples() {
        if let Some(out) = through("gzip", &["-dc"], &packed(&data)) {
            assert!(out == data, "{} bytes", data.len());
        }
        for level in ["-1", "-6", "-9"] {
            if let Some(theirs) = through("gzip", &["-nc", level], &data) {
                assert!(
                    opened(&theirs).unwrap() == data,
                    "{} bytes {level}",
                    data.len()
                );
            }
        }
    }
}

fn tarred(files: &[(&str, &[u8])]) -> io::Result<Vec<u8>> {
    let mut tar = tar::Writer::new(Vec::new());
    for (name, data) in files {
        tar.add(name, data.len() as u64, 1_700_000_000, &mut &data[..])?
    }
    tar.finish()
}
fn untarred(data: &[u8]) -> io::Result<Vec<(String, Vec<u8>)>> {
    let mut tar = tar::Reader::new(data);
    let mut files = Vec::new();
    while let Some(item) = tar.file()? {
        let mut own = Vec::new();
        tar.read_to_end(&mut own)?;
        assert_eq!(own.len() as u64, item.len);
        files.push((item.name, own))
    }
    Ok(files)
}
#[test]
fn files_come_out_of_a_pack_by_their_names() {
    let long = format!(
        "{}/{}/{}.jsonl",
        "a".repeat(60),
        "b".repeat(60),
        "ç".repeat(40)
    );
    let block = noise(512);
    let files = [("a/boş", &b""[..]), (&long, &block), ("a.jsonl", b"son")];
    let data = tarred(&files).unwrap();
    let read = untarred(&data).unwrap();
    let same = read
        .iter()
        .zip(&files)
        .all(|(a, b)| a.0 == b.0 && a.1 == b.1);
    assert!(same && read.len() == 3);
    // One that is not read is passed over.
    let mut tar = tar::Reader::new(&data[..]);
    let names = std::iter::from_fn(|| tar.file().unwrap()).map(|item| item.name);
    assert_eq!(
        names.collect::<Vec<_>>(),
        files.map(|(name, _)| name.to_owned())
    );
}
#[test]
fn no_name_in_a_pack_leads_out_of_its_folder() {
    for name in [
        "/etc/passwd",
        "../a",
        "a/../b",
        "a//b",
        "",
        "a/",
        "c:\\a",
        "a/..",
        ".",
        "a\nb",
    ] {
        assert!(!tar::plain(name), "{name}");
        assert!(tarred(&[(name, b"x")]).is_err(), "{name}");
        // Written by somebody else.
        let mut data = tarred(&[("m", b"x")]).unwrap();
        data[..100].fill(0);
        data[..name.len()].copy_from_slice(name.as_bytes());
        data[148..156].fill(b' ');
        let sum: u32 = data[..512].iter().map(|b| u32::from(*b)).sum();
        data[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        assert!(untarred(&data).is_err(), "{name}");
    }
}
#[test]
fn a_pack_that_ends_too_early_is_told() {
    let data = tarred(&[("a", &[1; 700]), ("b", &[2; 5])]).unwrap();
    for cut in [0, 100, 512, 900, 1536, 2048, 2100, 2560] {
        assert!(untarred(&data[..cut]).is_err(), "{cut}");
    }
}
#[test]
#[cfg(unix)]
fn the_tar_of_the_system_lists_our_packs() {
    let data = tarred(&[("a/b.txt", b"bir"), ("a.jsonl", b"iki")]).unwrap();
    if let Some(out) = through("tar", &["-tf", "-"], &data) {
        assert_eq!(String::from_utf8(out).unwrap(), "a/b.txt\na.jsonl\n");
    }
}
