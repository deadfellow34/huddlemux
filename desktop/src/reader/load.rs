//! Reads one file of a project. A link in it can lead anywhere, and on Windows only
//! touching a share of the network can sign in to it: so links are followed by hand, and
//! never out of the project.
use crate::{diff, pictures};
use iced::widget::image::Handle;
use std::{
    borrow::Cow,
    ffi::OsString,
    fs::{File, Metadata},
    io::Read,
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

/// Longer files are for an editor.
const TEXT: u64 = 2 << 20;
const PICTURE: u64 = 64 << 20;
/// All of a page of Markdown is laid out at once.
const PROSE: u64 = 200 << 10;
/// A line this long goes on in the next row, whatever the switch says.
const LONG: usize = 4000;
/// Where a zero tells that it is no text.
const HEAD: usize = 8 << 10;
const LINKS: usize = 20;

pub const GONE: &str = "Dosya artık yok. Taşınmış ya da silinmiş olabilir.";
const OUTSIDE: &str = "Bu dosya, proje klasörünün dışına çıkan bir bağlantı. Burada açılmıyor.";

/// Why a file is not shown: words of ours, or of the computer that it is on.
pub type Why = Cow<'static, str>;
/// Tells whether a file was written since it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stamp {
    Here(u64, Option<SystemTime>),
    /// As the other computer writes it.
    There(String),
}
impl Stamp {
    fn of(meta: &Metadata) -> Self {
        Self::Here(meta.len(), meta.modified().ok())
    }
}
#[derive(Debug)]
pub struct Page {
    pub stamp: Stamp,
    pub body: Body,
}
#[derive(Debug)]
pub enum Body {
    Text(Text),
    /// The picture, and its size in the file.
    Picture(Handle, (u32, u32)),
    /// Why nothing is shown, and what helps.
    Not(&'static str, String),
}
#[derive(Debug)]
pub struct Text {
    pub lines: diff::File,
    /// Some letters could not be read.
    pub strange: bool,
    /// A line is too long to be drawn in one row.
    pub long: bool,
    /// The same as a page to read, for Markdown.
    pub prose: Option<String>,
}

/// The place of a file by its path in the project.
fn inside(root: &Path, name: &str) -> Result<PathBuf, &'static str> {
    let real = root
        .canonicalize()
        .map_err(|_| "Proje klasörü bulunamadı.")?;
    let mut at = real.clone();
    let mut left: Vec<OsString> = parts(Path::new(name))?;
    let mut links = 0;
    while let Some(part) = left.pop() {
        if part == ".." {
            if at == real {
                return Err(OUTSIDE);
            }
            at.pop();
            continue;
        }
        at.push(part);
        let meta = at.symlink_metadata().map_err(|_| GONE)?;
        if !meta.file_type().is_symlink() {
            continue;
        }
        links += 1;
        let target = at.read_link().map_err(|_| GONE)?;
        at.pop();
        if links > LINKS {
            return Err(OUTSIDE);
        }
        let own = target.strip_prefix(&real).or(target.strip_prefix(root));
        if let Ok(rest) = own {
            at = real.clone();
            left.extend(parts(rest)?)
        } else {
            left.extend(parts(&target)?)
        }
    }
    Ok(at)
}
/// The parts of a path that begins nowhere, the last one first.
fn parts(path: &Path) -> Result<Vec<OsString>, &'static str> {
    let part = |part: Component| match part {
        Component::Normal(_) | Component::ParentDir => Some(Ok(part.as_os_str().to_owned())),
        Component::CurDir => None,
        Component::Prefix(_) | Component::RootDir => Some(Err(OUTSIDE)),
    };
    path.components().rev().filter_map(part).collect()
}
/// "3,4 MB"
pub fn size(bytes: u64) -> String {
    let (kilo, mega) = (1 << 10, 1 << 20);
    match bytes {
        n if n < kilo => format!("{n} bayt"),
        n if n < mega => format!("{} KB", n.div_ceil(kilo)),
        n => format!("{:.1} MB", n as f64 / mega as f64).replace('.', ","),
    }
}
/// The text of a file. None when it is something else. The mark at its beginning tells
/// how Windows programs wrote it.
fn decoded(bytes: Vec<u8>) -> Option<(String, bool)> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units = rest.as_chunks().0.iter().map(|two| unit(*two));
        let text: Result<String, _> = char::decode_utf16(units).collect();
        Some((text.ok()?, false))
    };
    match &bytes[..] {
        [0xff, 0xfe, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => return wide(rest, u16::from_be_bytes),
        all if all[..all.len().min(HEAD)].contains(&0) => return None,
        _ => {}
    }
    let (text, strange) = match String::from_utf8(bytes) {
        Ok(text) => (text, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    };
    Some((text, strange))
}
/// The whole text of a file, for whoever needs more of it than a patch has. The mark at its
/// beginning stays, because Git counts it to the first line.
pub fn text(root: &Path, name: &str) -> Result<String, &'static str> {
    let path = inside(root, name)?;
    let meta = path.symlink_metadata().map_err(|_| GONE)?;
    if meta.len() > TEXT {
        return Err("Satırlar açılamadı: dosya burada göstermek için çok büyük.");
    }
    let text = meta.is_file().then(|| written(&path)).transpose()?;
    let (text, _) = text
        .flatten()
        .ok_or("Bu dosyanın içi burada gösterilemiyor.")?;
    Ok(text)
}
/// What a file of a bounded size says. None when it is no text.
fn written(path: &Path) -> Result<Option<(String, bool)>, &'static str> {
    let shut = "Dosya okunamadı. Başka bir program kullanıyor ya da iznin yok olabilir.";
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(|_| shut)?;
    file.take(TEXT).read_to_end(&mut bytes).map_err(|_| shut)?;
    Ok(decoded(bytes))
}
fn markdown(name: &str) -> bool {
    let ending = Path::new(name).extension().and_then(|e| e.to_str());
    ending.is_some_and(|e| ["md", "markdown", "mdx"].contains(&&*e.to_ascii_lowercase()))
}
/// Runs on a worker. None when the file is as `known` tells.
pub fn page(root: &Path, name: &str, known: Option<&Stamp>) -> Option<Result<Page, Why>> {
    let found = inside(root, name).and_then(|path| {
        let meta = path.symlink_metadata().map_err(|_| GONE)?;
        Ok((path, meta))
    });
    let (path, meta) = match found {
        Ok(found) => found,
        Err(why) => return Some(Err(why.into())),
    };
    let stamp = Stamp::of(&meta);
    if known == Some(&stamp) {
        return None;
    }
    let body = body(&path, &meta, name).map_err(Why::from);
    Some(body.map(|body| Page { stamp, body }))
}
/// Bytes of a file with this name that can be shown.
pub fn most(name: &str) -> u64 {
    match pictures::named(name.as_ref()) {
        true => PICTURE,
        false => TEXT,
    }
}
/// A file that came from another computer. None for the bytes: it is larger than `most`.
pub fn brought(name: &str, stamp: String, size: u64, bytes: Option<Vec<u8>>) -> Page {
    let picture = pictures::named(name.as_ref());
    let body = match bytes {
        None => large(picture, size),
        Some(bytes) if picture => drawn(pictures::sized_in(&bytes)),
        Some(bytes) => lettered(name, size, decoded(bytes)),
    };
    Page {
        stamp: Stamp::There(stamp),
        body,
    }
}
fn large(picture: bool, bytes: u64) -> Body {
    let of = match picture {
        true => "Görsel burada göstermek için çok büyük.",
        false => "Dosya burada göstermek için çok büyük.",
    };
    let more = format!("{} büyüklüğünde. Düzenleyicide açabilirsin.", size(bytes));
    Body::Not(of, more)
}
fn drawn(seen: Option<(Handle, (u32, u32))>) -> Body {
    match seen {
        Some((handle, size)) => Body::Picture(handle, size),
        None => Body::Not(
            "Bu görsel burada gösterilemiyor.",
            "Bozulmuş ya da çok büyük olabilir.".into(),
        ),
    }
}
fn body(path: &Path, meta: &Metadata, name: &str) -> Result<Body, &'static str> {
    if meta.is_dir() {
        return Err("Bu bir klasör, dosya değil.");
    }
    if !meta.is_file() {
        return Err("Bu tür bir dosya burada açılmıyor.");
    }
    let picture = pictures::named(path);
    if meta.len() > if picture { PICTURE } else { TEXT } {
        return Ok(large(picture, meta.len()));
    }
    Ok(match picture {
        true => drawn(pictures::sized(path)),
        false => lettered(name, meta.len(), written(path)?),
    })
}
/// A text with its lines. `None` when the file is something else.
fn lettered(name: &str, bytes: u64, text: Option<(String, bool)>) -> Body {
    let Some((text, strange)) = text else {
        let more = format!("{} büyüklüğünde, metin dosyası değil.", size(bytes));
        return Body::Not("Bu dosyanın içi burada gösterilemiyor.", more);
    };
    let text = match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    };
    if text.is_empty() {
        return Body::Not("Dosya boş.", String::new());
    }
    let lines = diff::File::plain(name, &text);
    lines.prepare(u32::MAX);
    Body::Text(Text {
        lines,
        strange,
        long: text.lines().any(|line| line.len() > LONG),
        prose: (markdown(name) && bytes <= PROSE).then(|| crate::markup::page(&text).into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU32, Ordering::Relaxed},
    };

    /// A project of its own for one test, beside something that is none of it.
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "ortak-reader-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Relaxed)
            );
            let dir = std::env::temp_dir().join(name);
            fs::create_dir_all(dir.join("proje/src")).unwrap();
            fs::write(dir.join("gizli.txt"), "gizli").unwrap();
            Self(dir)
        }
        fn root(&self) -> PathBuf {
            self.0.join("proje")
        }
        fn write(&self, name: &str, bytes: &[u8]) {
            fs::write(self.root().join(name), bytes).unwrap()
        }
        fn page(&self, name: &str) -> Result<Page, Why> {
            page(&self.root(), name, None).unwrap()
        }
        fn text(&self, name: &str) -> Text {
            match self.page(name).unwrap().body {
                Body::Text(text) => text,
                other => panic!("{other:?}"),
            }
        }
        fn not(&self, name: &str) -> &'static str {
            match self.page(name).unwrap().body {
                Body::Not(why, _) => why,
                other => panic!("{other:?}"),
            }
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn words(text: &Text) -> &str {
        &text.lines.hunks[0].runs[0].text
    }

    #[test]
    fn a_text_is_read_whole_and_only_once() {
        let t = Temp::new();
        t.write("src/a.rs", "fn a() {}\r\n\tğ\n".as_bytes());
        let text = t.text("src/a.rs");
        assert_eq!((words(&text), text.lines.lines()), ("fn a() {}\n\tğ", 2));
        assert!(!text.strange && !text.long && text.prose.is_none());
        let stamp = t.page("src/a.rs").unwrap().stamp;
        assert!(page(&t.root(), "src/a.rs", Some(&stamp)).is_none());
        t.write("src/a.rs", b"baska bir metin");
        assert!(page(&t.root(), "src/a.rs", Some(&stamp)).is_some());
        t.write("oku.MD", "# Başlık\n".as_bytes());
        assert_eq!(t.text("oku.MD").prose.as_deref(), Some("# Başlık\n"));
        let named = "---\nname: kur\ndescription: Kurar\n---\n# Başlık\n";
        t.write("SKILL.md", named.as_bytes());
        let read = t.text("SKILL.md").prose.unwrap();
        assert_eq!(
            read.trim_start(),
            "# Başlık\n",
            "names and values are left out"
        );
        t.write("not.md", "---\n**Özet:** iyi\n---\nSon".as_bytes());
        assert!(t.text("not.md").prose.unwrap().contains("Özet"));
        t.write("uzun.json", "x".repeat(9000).as_bytes());
        assert!(t.text("uzun.json").long);
    }
    #[test]
    fn texts_of_windows_programs_are_read_and_others_are_told() {
        let t = Temp::new();
        let wide: Vec<u8> = "\u{feff}ığ"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        t.write("not.txt", &wide);
        assert_eq!(words(&t.text("not.txt")), "ığ");
        t.write("bom.txt", "\u{feff}ş".as_bytes());
        assert_eq!(words(&t.text("bom.txt")), "ş");
        t.write("eski.txt", b"\xfdl\xfdk");
        assert!(t.text("eski.txt").strange);
        t.write("a.bin", b"ab\0cd");
        assert_eq!(t.not("a.bin"), "Bu dosyanın içi burada gösterilemiyor.");
        t.write("bos.txt", b"");
        assert_eq!(t.not("bos.txt"), "Dosya boş.");
        t.write("kotu.png", b"\x89PNG\r\n\x1a\n");
        assert_eq!(t.not("kotu.png"), "Bu görsel burada gösterilemiyor.");
        let file = File::create(t.root().join("dev.log")).unwrap();
        file.set_len(TEXT + 1).unwrap();
        assert_eq!(t.not("dev.log"), "Dosya burada göstermek için çok büyük.");
        assert!(t.page("src").is_err() && t.page("yok.txt").unwrap_err() == GONE);
    }
    #[test]
    fn nothing_outside_of_the_project_is_read() {
        let t = Temp::new();
        let whole = t.0.join("gizli.txt").display().to_string();
        for name in ["../gizli.txt", "src/../../gizli.txt", &whole] {
            assert_eq!(t.page(name).unwrap_err(), OUTSIDE, "{name}")
        }
    }
    #[cfg(unix)]
    #[test]
    fn a_link_leads_only_to_what_is_in_the_project() {
        use std::os::unix::fs::symlink;
        let t = Temp::new();
        let link = |to: &Path, name: &str| symlink(to, t.root().join(name)).unwrap();
        t.write("src/a.rs", b"a");
        link(Path::new("src/a.rs"), "yakın");
        link(Path::new("../src"), "src/ust");
        link(&t.root().join("src/a.rs"), "bütün");
        assert_eq!(words(&t.text("yakın")), "a");
        assert_eq!(words(&t.text("src/ust/a.rs")), "a");
        assert_eq!(words(&t.text("bütün")), "a");
        link(&t.0.join("gizli.txt"), "uzak");
        link(Path::new("../gizli.txt"), "yukarı");
        link(Path::new(".."), "dış");
        link(Path::new("//sunucu/paylaşım/a"), "ağ");
        link(Path::new("dönen"), "dönen");
        for name in ["uzak", "yukarı", "dış/gizli.txt", "ağ", "dönen"] {
            assert_eq!(t.page(name).unwrap_err(), OUTSIDE, "{name}")
        }
    }
    #[test]
    fn a_size_is_short() {
        let sizes = [900, 34 << 10, (3 << 20) + 420_000].map(size);
        assert_eq!(sizes, ["900 bayt", "34 KB", "3,4 MB"]);
    }
}
