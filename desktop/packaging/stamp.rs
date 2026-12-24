//! What the three programs tell about themselves: a version with its commit
//! for the code (`HUDDLEMUX_VERSION`), and the icon and the properties of the file
//! on Windows. Each `build.rs` includes this file.
//!
//! The resources are written as a .res file by hand, so that no compiler for
//! them and no crate is needed: link.exe and lld-link take it as it is.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const MAKER: &str = "Aytuğ Yayman";
const YEAR: &str = "2026";
const TURKISH: u16 = 0x041f;
const UNICODE: u16 = 0x04b0;
/// Kinds of resources.
const ICON: u16 = 3;
const ICONS: u16 = 14;
const VERSION: u16 = 16;

pub struct Program {
    /// The name of the file without .exe.
    pub file: &'static str,
    /// What Windows calls the program, in the task manager too.
    pub title: &'static str,
    pub about: &'static str,
}
/// Which commits the source holds. Without Git there is nothing to tell.
struct Commit {
    count: u16,
    short: String,
}

/// `root` is the folder of the repository, as seen from the package. Tells the version.
pub fn stamp(root: &str, program: &Program) -> String {
    let root = Path::new(root);
    let icon = root.join("desktop/packaging/huddlemux.ico");
    for file in [&root.join("desktop/packaging/stamp.rs"), &icon] {
        println!("cargo::rerun-if-changed={}", file.display());
    }
    let commit = commit(root);
    let number = env::var("CARGO_PKG_VERSION").unwrap();
    let version = match &commit {
        Some(commit) => format!("{number}+{}", commit.short),
        None => number,
    };
    println!("cargo::rustc-env=HUDDLEMUX_VERSION={version}");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return version;
    }
    let part = |name: &str| env::var(name).unwrap().parse().unwrap();
    let numbers = [
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH"),
        commit.map_or(0, |commit| commit.count),
    ];
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("huddlemux.res");
    let ico = fs::read(&icon).expect("huddlemux.ico");
    fs::write(&out, resources(&ico, program, numbers, &version)).expect("huddlemux.res");
    println!(
        "cargo::rustc-link-arg-bin={}={}",
        program.file,
        out.display()
    );
    version
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let told = Command::new("git").arg("-C").arg(root).args(args).output();
    let told = told.ok().filter(|told| told.status.success())?;
    Some(String::from_utf8(told.stdout).ok()?.trim().to_owned())
}
fn commit(root: &Path) -> Option<Commit> {
    // An unpacked source archive can lie inside another repository.
    if !git(root, &["rev-parse", "--show-cdup"])?.is_empty() {
        return None;
    }
    // A build is only repeated when HEAD moves. Cargo would always repeat it
    // for a file that does not exist.
    let branch = git(root, &["symbolic-ref", "-q", "HEAD"]);
    let names = ["HEAD", "logs/HEAD", "packed-refs"];
    for name in names.into_iter().chain(branch.as_deref()) {
        let path = git(root, &["rev-parse", "--git-path", name]).map(|path| root.join(path));
        if let Some(path) = path.filter(|path| path.exists()) {
            println!("cargo::rerun-if-changed={}", path.display());
        }
    }
    let count: u64 = git(root, &["rev-list", "--count", "HEAD"])?.parse().ok()?;
    Some(Commit {
        count: u16::try_from(count).unwrap_or(u16::MAX),
        short: git(root, &["rev-parse", "--short=7", "HEAD"])?,
    })
}

/// The whole .res file.
pub fn resources(ico: &[u8], program: &Program, numbers: [u16; 4], version: &str) -> Vec<u8> {
    // An empty resource at the start tells the format from the 16 bit one.
    let mut out = resource(0, 0, 0, &[]);
    let (group, pictures) = icons(ico);
    for (id, picture) in (1..).zip(pictures) {
        out.extend(resource(ICON, id, 0, picture));
    }
    out.extend(resource(ICONS, 1, 0, &group));
    let version = properties(program, numbers, version);
    out.extend(resource(VERSION, 1, TURKISH, &version));
    out
}
fn resource(kind: u16, id: u16, language: u16, data: &[u8]) -> Vec<u8> {
    const HEAD: u32 = 32;
    // Movable, pure and discardable, as resource compilers write it.
    let flags: u16 = if kind == 0 { 0 } else { 0x1030 };
    let mut out = Vec::new();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(HEAD.to_le_bytes());
    // 0xffff: a number follows and not a name. Then the version of the data.
    out.extend(words(&[0xffff, kind, 0xffff, id, 0, 0, flags, language]));
    out.extend([0; 8]);
    out.extend(data);
    align(&mut out);
    out
}
/// The list of the pictures in an .ico, which names them by number where the
/// file has their places, and the pictures.
fn icons(ico: &[u8]) -> (Vec<u8>, Vec<&[u8]>) {
    const HEAD: usize = 6;
    const ENTRY: usize = 16;
    let long = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..HEAD].to_vec();
    let mut pictures = Vec::new();
    for id in 1..=count {
        let entry = HEAD + ENTRY * usize::from(id - 1);
        let (size, place) = (long(entry + 8), long(entry + 12));
        group.extend(&ico[entry..entry + 12]);
        group.extend(id.to_le_bytes());
        pictures.push(&ico[place..place + size]);
    }
    (group, pictures)
}

/// VS_VERSIONINFO. The tab "Ayrıntılar" shows the description, both versions,
/// the product, the copyright, the language and the name of the file; the
/// company and the comments are read by other programs.
fn properties(program: &Program, numbers: [u16; 4], version: &str) -> Vec<u8> {
    let [major, minor, patch, build] = numbers;
    let high = u32::from(major) << 16 | u32::from(minor);
    let low = u32::from(patch) << 16 | u32::from(build);
    let fixed = [
        0xfeef_04bd, // the signature
        0x0001_0000, // the version of this structure
        high,
        low,
        high,
        low,
        0x3f,        // which flags are known
        0,           // and none of them is set
        0x0004_0004, // Windows NT
        1,           // a program
        0,
        0,
        0,
    ];
    let fixed: Vec<u8> = fixed.into_iter().flat_map(u32::to_le_bytes).collect();
    let texts = [
        ("CompanyName", MAKER.to_owned()),
        ("FileDescription", program.title.to_owned()),
        ("FileVersion", format!("{major}.{minor}.{patch}.{build}")),
        ("InternalName", program.file.to_owned()),
        ("LegalCopyright", format!("© {YEAR} {MAKER} (geliştirici)")),
        ("OriginalFilename", format!("{}.exe", program.file)),
        ("ProductName", "Huddlemux".to_owned()),
        ("ProductVersion", version.to_owned()),
        (
            "Comments",
            format!("Geliştirici: {MAKER}. {}", program.about),
        ),
    ];
    let texts = texts.map(|(name, text)| {
        let text = wide(&text);
        node(name, true, text.len() / 2, &text, &[])
    });
    let table = node(&format!("{TURKISH:04X}{UNICODE:04X}"), true, 0, &[], &texts);
    let language = words(&[TURKISH, UNICODE]);
    let language = node("Translation", false, language.len(), &language, &[]);
    let children = [
        node("StringFileInfo", true, 0, &[], &[table]),
        node("VarFileInfo", true, 0, &[], &[language]),
    ];
    node("VS_VERSION_INFO", false, fixed.len(), &fixed, &children)
}
/// A length, the length of the value, whether it is text, a name, the value
/// and the children, each of them on a multiple of four bytes. `length` counts
/// characters for a text and bytes otherwise.
fn node(name: &str, text: bool, length: usize, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = words(&[0, length as u16, text.into()]);
    out.extend(wide(name));
    align(&mut out);
    out.extend(value);
    for child in children {
        align(&mut out);
        out.extend(child);
    }
    let whole = u16::try_from(out.len()).expect("properties");
    out[..2].copy_from_slice(&whole.to_le_bytes());
    out
}
fn wide(text: &str) -> Vec<u8> {
    let text = text.encode_utf16().chain([0]);
    text.flat_map(u16::to_le_bytes).collect()
}
fn words(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}
fn align(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}
