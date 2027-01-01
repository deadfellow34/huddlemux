//! Pictures that go with a message to an assistant on this computer. The programs
//! make them smaller by themselves when their model needs that.
use crate::{json::quote, model::clean};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

mod extent;
pub(crate) use extent::extent;

/// The most pictures one message can hold.
pub const MOST: usize = 10;
/// The largest file, and the most that those of one message hold together. Most
/// assistants get them as text, which is a third longer.
const LARGEST: u64 = 20_000_000;
const TOGETHER: u64 = 50_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub path: PathBuf,
    mime: &'static str,
    size: u64,
    selected: Option<FileVersion>,
    // Only set by the phone upload handler, never restored from paths or the journal.
    phone: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileVersion(String);
impl From<&fs::Metadata> for FileVersion {
    fn from(meta: &fs::Metadata) -> Self {
        // Use a stable, lossless stamp across restarts, including pre-epoch files.
        fn stamp(time: std::io::Result<std::time::SystemTime>) -> String {
            match time.map(|t| t.duration_since(std::time::UNIX_EPOCH)) {
                Ok(Ok(d)) => d.as_nanos().to_string(),
                Ok(Err(e)) => format!("-{}", e.duration().as_nanos()),
                Err(_) => String::new(),
            }
        }
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(meta);
        #[cfg(not(unix))]
        let inode = 0;
        Self(format!(
            "1:{}:{}:{}:{inode}",
            meta.len(),
            stamp(meta.modified()),
            stamp(meta.created())
        ))
    }
}
/// What the first bytes say a file is. Its name does not count.
pub(crate) fn mime(head: &[u8]) -> Option<&'static str> {
    match head {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}
impl Picture {
    fn unsupported(name: &str) -> String {
        format!("{name} eklenemedi. PNG, JPEG, GIF ve WebP görselleri eklenebilir.")
    }
    /// One that was chosen in an earlier run. Nobody has looked at the file
    /// since then; sending does.
    pub fn kept(path: PathBuf) -> Self {
        Self {
            path,
            mime: "",
            size: 0,
            selected: None,
            phone: false,
        }
    }
    /// Looks at the file. The words of an error are for the user.
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::kept(path.to_owned()).reopen()
    }
    pub(crate) fn from_phone(path: &Path) -> Result<Self, String> {
        let mut picture = Self::open(path)?;
        picture.phone = true;
        Ok(picture)
    }
    pub(crate) fn is_from_phone(&self) -> bool {
        self.phone
    }
    fn reopen(&self) -> Result<Self, String> {
        let path = &self.path;
        let name = name(path);
        let lost = |_| format!("{name} okunamadı. Taşınmış ya da silinmiş olabilir.");
        let path = std::path::absolute(path).map_err(lost)?;
        // Opening a pipe or a device could wait for ever.
        if !fs::metadata(&path).map_err(lost)?.is_file() {
            return Err(Self::unsupported(&name));
        }
        let mut file = File::open(&path).map_err(lost)?;
        self.verify_selection(&file.metadata().map_err(lost)?)?;
        let mut picture = Self::inspect(&path, &mut file)?;
        self.verify_selection(&file.metadata().map_err(lost)?)?;
        picture.phone = self.phone;
        Ok(picture)
    }
    /// Validate the header on the same open file that will be uploaded.
    /// The caller must rewind it before reading the image.
    pub fn inspect(path: &Path, file: &mut File) -> Result<Self, String> {
        let name = name(path);
        let lost = |_| format!("{name} okunamadı. Taşınmış ya da silinmiş olabilir.");
        let about = file.metadata().map_err(lost)?;
        let mut head = Vec::new();
        file.take(12).read_to_end(&mut head).map_err(lost)?;
        let mime = mime(&head).ok_or_else(|| Self::unsupported(&name))?;
        let size = about.len();
        if size > LARGEST {
            return Err(format!(
                "{name} çok büyük. Bir görsel en çok {} MB olabilir.",
                LARGEST / 1_000_000
            ));
        }
        Ok(Self {
            path: path.to_path_buf(),
            mime,
            size,
            selected: Some((&about).into()),
            phone: false,
        })
    }
    /// Remember a non-image selected for upload, without counting it as image data.
    pub fn document(path: PathBuf, meta: &fs::Metadata) -> Self {
        Self {
            selected: Some(meta.into()),
            ..Self::kept(path)
        }
    }

    /// The version at selection time. Do not refresh it when saving a draft.
    pub fn selection(&self) -> Option<&str> {
        self.selected.as_ref().map(|v| v.0.as_str())
    }

    pub fn restore_selection(path: PathBuf, version: Option<String>) -> Self {
        Self {
            selected: version.map(FileVersion),
            ..Self::kept(path)
        }
    }

    pub fn verify_selection(&self, meta: &fs::Metadata) -> Result<(), String> {
        if let Some(version) = &self.selected
            && *version != FileVersion::from(meta)
        {
            let when = meta
                .modified()
                .ok()
                .map(crate::time::seconds)
                .map(|at| {
                    format!(
                        " · {} {}",
                        crate::time::calendar(at),
                        crate::time::clock(at)
                    )
                })
                .unwrap_or_default();
            return Err(format!(
                "{} değişti{when}. Eki çıkar veya yeniden seç.",
                self.name()
            ));
        }
        Ok(())
    }

    /// Somebody has looked at it, and it is a picture.
    pub fn known(&self) -> bool {
        !self.mime.is_empty()
    }
    /// The name of the file, safe to show.
    pub fn name(&self) -> String {
        name(&self.path)
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::with_capacity(self.size as usize);
        let lost = |_| format!("{} okunamadı.", self.name());
        let file = File::open(&self.path).map_err(lost)?;
        self.verify_selection(&file.metadata().map_err(lost)?)?;
        (&file)
            .take(LARGEST + 1)
            .read_to_end(&mut bytes)
            .map_err(lost)?;
        self.verify_selection(&file.metadata().map_err(lost)?)?;
        // It may have been written anew since it was looked at.
        if bytes.len() as u64 > LARGEST || mime(&bytes) != Some(self.mime) {
            return Err(format!("{} okunurken değişti.", self.name()));
        }
        Ok(bytes)
    }
}
fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    clean(&name.to_string_lossy())
}
/// Whether these can go with one message.
pub fn fit(pictures: &[Picture]) -> Result<(), String> {
    if pictures.len() > MOST {
        return Err(format!("Bir mesaja en çok {MOST} görsel eklenebilir."));
    }
    if pictures.iter().map(|p| p.size).sum::<u64>() > TOGETHER {
        return Err(format!(
            "Bir mesajın görselleri birlikte en çok {} MB olabilir.",
            TOGETHER / 1_000_000
        ));
    }
    Ok(())
}
/// The same files as they are now. Some time can lie between choosing and sending.
pub(crate) fn again(pictures: &[Picture]) -> Result<Vec<Picture>, String> {
    let now = pictures.iter().map(Picture::reopen);
    let now = now.collect::<Result<Vec<_>, _>>()?;
    fit(&now)?;
    Ok(now)
}

/// A picture of an earlier message, as the log names it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Named<'a> {
    Path(&'a str),
    /// One that the log holds itself, or one in the web.
    Address(&'a str),
    Data(&'a str),
}
/// The same as far as this computer has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    /// It was there when the log was read. What it holds nobody has looked at.
    File(PathBuf),
    /// PNG, JPEG, GIF or WebP by its first bytes.
    Data(Arc<[u8]>),
}

/// A fully qualified path on this computer. A canonical Windows drive path
/// starts with two backslashes too, but does not name a network share.
pub(crate) fn local_path(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    {
        !path.as_os_str().as_encoded_bytes().starts_with(b"//")
            && !path.as_os_str().as_encoded_bytes().starts_with(b"/\\")
    }
}

impl Named<'_> {
    /// Nothing is ever fetched for it: neither an address in the web nor a folder of
    /// another computer.
    pub(crate) fn sent(self) -> Option<Sent> {
        match self {
            Self::Path(path) => {
                let path = Path::new(path);
                let here = local_path(path) && path.is_file();
                here.then(|| Sent::File(path.to_owned()))
            }
            Self::Address(address) => {
                let (kind, data) = address.strip_prefix("data:")?.split_once(',')?;
                let known = kind.starts_with("image/") && kind.ends_with(";base64");
                Self::Data(data).sent().filter(|_| known)
            }
            Self::Data(data) => {
                let bytes = decode(data)?;
                mime(&bytes).map(|_| Sent::Data(bytes.into()))
            }
        }
    }
}
/// The ending of a file with these bytes. None when they are no picture.
pub fn ending(bytes: &[u8]) -> Option<&'static str> {
    Some(match mime(bytes)? {
        "image/jpeg" => "jpg",
        mime => mime.strip_prefix("image/")?,
    })
}

const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// None when it is cut, holds other signs or is larger than any picture that is sent.
fn decode(text: &str) -> Option<Vec<u8>> {
    let mut of = [None; 256];
    for (value, &sign) in (0u32..).zip(SIGNS) {
        of[usize::from(sign)] = Some(value)
    }
    let signs = text.trim_end_matches('=').as_bytes();
    let right = text.len().is_multiple_of(4) && text.len() - signs.len() < 3;
    if !right || text.len() as u64 / 4 * 3 > LARGEST {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    for part in signs.chunks(4) {
        let mut bits = 0;
        for i in 0..4 {
            let sign = part.get(i).map_or(Some(0), |&sign| of[usize::from(sign)]);
            bits = bits << 6 | sign?
        }
        bytes.extend_from_slice(&bits.to_be_bytes()[1..part.len()])
    }
    Some(bytes)
}
/// Writes bytes as base64.
pub fn encode(bytes: &[u8], out: &mut String) {
    out.reserve(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let at = |i: usize| u32::from(part.get(i).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let sign = SIGNS[(bits >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= part.len() { sign as char } else { '=' });
        }
    }
}
/// The blocks of a message for each kind of connection. The pictures come first:
/// that is how the makers of the models want them.
pub(crate) fn claude(text: &str, pictures: &[Picture]) -> Result<String, String> {
    if pictures.is_empty() {
        return Ok(quote(text));
    }
    let mut out = String::from("[");
    for p in pictures {
        out.push_str(r#"{"type":"image","source":{"type":"base64","media_type":""#);
        out.push_str(p.mime);
        out.push_str(r#"","data":""#);
        encode(&p.bytes()?, &mut out);
        out.push_str(r#""}},"#);
    }
    Ok(out + r#"{"type":"text","text":"# + &quote(text) + "}]")
}
/// Inline images are only for the current phone message. Budget the bytes
/// before expanding them to base64 or allocating the request body.
pub(crate) fn api_content(
    text: &str,
    pictures: &[Picture],
    provider: crate::model::Provider,
) -> Result<String, String> {
    use crate::model::Provider;
    if pictures.is_empty() {
        return Ok(quote(text));
    }
    fit(pictures)?;
    if !pictures.iter().all(Picture::is_from_phone) {
        return Err("Doğrudan API sohbetleri yalnızca metin taşır, görsel eklenemez.".into());
    }
    if pictures.iter().map(|p| p.size).sum::<u64>() > LARGEST
        || provider == Provider::Claude && pictures.iter().any(|p| p.size > 5_000_000)
    {
        return Err("Görseller API isteğine sığmıyor. Daha az veya daha küçük görsel ekle.".into());
    }
    match provider {
        Provider::Claude => claude(text, pictures),
        Provider::Acp(_) => Err("ACP için API kullanılamaz.".into()),
        Provider::Codex => {
            let mut out = format!(r#"[{{"type":"input_text","text":{}}}"#, quote(text));
            for p in pictures {
                out.push_str(r#",{"type":"input_image","image_url":"data:"#);
                out.push_str(p.mime);
                out.push_str(";base64,");
                encode(&p.bytes()?, &mut out);
                out.push_str(r#""}"#);
            }
            out.push(']');
            Ok(out)
        }
    }
}
/// `words` go along behind the message, in a frame by which they are known again.
pub(crate) fn acp(text: &str, pictures: &[Picture], words: Option<&str>) -> Result<String, String> {
    let mut out = String::from("[");
    for p in pictures {
        out.push_str(r#"{"type":"image","mimeType":""#);
        out.push_str(p.mime);
        out.push_str(r#"","data":""#);
        encode(&p.bytes()?, &mut out);
        out.push_str(r#""},"#);
    }
    out.push_str(r#"{"type":"text","text":"#);
    out.push_str(&quote(text));
    if let Some(words) = words {
        out.push_str(r#"},{"type":"text","text":"#);
        out.push_str(&quote(&crate::persona::framed(words)))
    }
    Ok(out + "}]")
}
/// Codex reads the files itself.
pub(crate) fn codex(text: &str, pictures: &[Picture]) -> Result<String, String> {
    let mut out = String::from("[");
    for p in pictures {
        let path = p.path.to_str();
        let path = path.ok_or_else(|| format!("{} adıyla gönderilemiyor.", p.name()))?;
        out.push_str(&format!(
            r#"{{"type":"localImage","path":{}}},"#,
            quote(path)
        ));
    }
    Ok(out + r#"{"type":"text","text":"# + &quote(text) + r#","text_elements":[]}]"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-";
    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("ortak-picture-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn log_pictures_with_a_canonical_local_path_are_available() {
        let f = Folder::new("canonical");
        let file = f.write("kare 1.png", PNG).canonicalize().unwrap();
        assert_eq!(
            Named::Path(file.to_str().unwrap()).sent(),
            Some(Sent::File(file))
        );
    }

    #[test]
    fn local_log_pictures_exclude_shares_devices_and_relative_names() {
        for name in [
            "photo.png",
            "//server/share/photo.png",
            r"\\server\share\photo.png",
            r"\\?\UNC\server\share\photo.png",
            r"\\.\pipe\image",
            r"/\server\share",
        ] {
            assert!(!local_path(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn a_phone_selection_only_survives_rechecking_the_same_file() {
        let f = Folder::new("phone-selection");
        let path = f.write("photo.png", PNG);
        let photo = Picture::from_phone(&path).unwrap();
        let checked = again(std::slice::from_ref(&photo)).unwrap();
        assert!(checked[0].is_from_phone());
        let restored =
            Picture::restore_selection(path.clone(), photo.selection().map(str::to_owned));
        assert!(!again(&[restored]).unwrap()[0].is_from_phone());
        assert!(!Picture::open(&path).unwrap().is_from_phone());
        assert!(api_content("test", &checked, crate::model::Provider::Codex).is_ok());
        f.write("photo.png", b"GIF89a-changed");
        assert!(again(&[photo]).is_err());
        assert!(api_content("test", &checked, crate::model::Provider::Claude).is_err());
    }

    #[test]
    fn oversized_phone_photos_never_reach_api_encoding() {
        let f = Folder::new("phone-size");
        let path = f.write("photo.png", PNG);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_len(5_000_001).unwrap();
        let photo = Picture::from_phone(&path).unwrap();
        assert!(api_content("test", &[photo], crate::model::Provider::Claude).is_err());
        file.set_len(4_500_000).unwrap();
        let photo = Picture::from_phone(&path).unwrap();
        assert!(api_content("test", &vec![photo; 5], crate::model::Provider::Codex).is_err());
    }

    #[test]
    fn rechecking_an_image_never_refreshes_a_changed_selection() {
        let path = std::env::temp_dir().join(format!("hm-recheck-{}.gif", std::process::id()));
        fs::write(&path, b"GIF89a").unwrap();
        let original = Picture::open(&path).unwrap();
        assert!(again(std::slice::from_ref(&original)).is_ok());
        fs::write(&path, b"GIF89a-changed").unwrap();
        assert!(again(std::slice::from_ref(&original)).is_err());
        assert!(original.bytes().is_err());
        assert!(Picture::open(&path).unwrap().bytes().is_ok());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn the_first_bytes_tell_what_a_file_is() {
        let f = Folder::new("bytes");
        for (name, bytes, kind) in [
            ("a.txt", PNG, "image/png"),
            ("b.png", b"\xff\xd8\xff\xe0JFIF".as_slice(), "image/jpeg"),
            ("c", b"GIF89a....", "image/gif"),
            ("d", b"RIFF\x04\0\0\0WEBPVP8 ", "image/webp"),
        ] {
            let p = Picture::open(&f.write(name, bytes)).unwrap();
            assert_eq!((p.mime, p.name().as_str()), (kind, name));
        }
        for bytes in [
            b"".as_slice(),
            b"PNG",
            b"GIF88a",
            b"RIFF\x04\0\0\0WAVE",
            b"<svg/>",
        ] {
            let error = Picture::open(&f.write("ekran.png", bytes)).unwrap_err();
            assert!(error.starts_with("ekran.png eklenemedi."), "{error}");
        }
        // A folder is no picture, and what is gone cannot be read.
        assert!(Picture::open(&f.0).unwrap_err().contains("eklenemedi"));
        let error = Picture::open(&f.0.join("yok.png")).unwrap_err();
        assert!(error.starts_with("yok.png okunamadı."), "{error}");
    }

    #[test]
    fn a_message_holds_only_so_much() {
        let f = Folder::new("size");
        let path = f.write("a.png", PNG);
        let grow = |to: u64| {
            let file = File::options().write(true).open(&path).unwrap();
            file.set_len(to).unwrap()
        };
        grow(LARGEST);
        let one = Picture::open(&path).unwrap();
        assert!(fit(&[one.clone(), one.clone()]).is_ok());
        assert!(fit(&vec![one.clone(); 3]).unwrap_err().contains("50 MB"));
        grow(LARGEST + 1);
        assert!(Picture::open(&path).unwrap_err().contains("20 MB"));
        // A selected file must be reselected after it changes.
        assert!(
            again(std::slice::from_ref(&one))
                .unwrap_err()
                .contains("değişti")
        );
        grow(9);
        assert!(again(&[one]).unwrap_err().contains("değişti"));
        assert_eq!(again(&[Picture::open(&path).unwrap()]).unwrap()[0].size, 9);
        // One that nobody has looked at since the last run is looked at too.
        let kept = Picture::kept(path.clone());
        assert_eq!(again(&[kept]).unwrap(), [Picture::open(&path).unwrap()]);
        let gone = Picture::kept(path.with_file_name("yok.png"));
        assert!(
            again(&[gone])
                .unwrap_err()
                .starts_with("yok.png okunamadı.")
        );
        let small = Picture::open(&path).unwrap();
        assert!(fit(&vec![small.clone(); MOST]).is_ok());
        let error = fit(&vec![small.clone(); MOST + 1]).unwrap_err();
        assert!(error.contains("en çok 10 görsel"), "{error}");
        fs::write(&path, b"GIF89a....").unwrap();
        assert!(small.bytes().unwrap_err().contains("değişti"));
    }

    #[test]
    fn bytes_become_text() {
        let text = |bytes: &[u8]| {
            let mut out = String::new();
            encode(bytes, &mut out);
            out
        };
        for (bytes, expected) in [
            (b"".as_slice(), ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foobar", "Zm9vYmFy"),
            (&[0xfb, 0xff, 0xfe], "+//+"),
            (&[0, 0, 0, 0], "AAAAAA=="),
        ] {
            assert_eq!(text(bytes), expected);
        }
    }

    #[test]
    fn a_picture_of_an_old_message_is_only_taken_from_here() {
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"\xff\0\x10\x9d", PNG] {
            let mut text = String::new();
            encode(bytes, &mut text);
            assert_eq!(decode(&text).as_deref(), Some(bytes), "{text}");
        }
        for wrong in ["a", "ab", "abc", "ab=c", "a===", "ab c", "ab\n=", "äöü"] {
            assert_eq!(decode(wrong), None, "{wrong}");
        }
        let mut data = String::new();
        encode(PNG, &mut data);
        let held = Some(Sent::Data(PNG.into()));
        assert_eq!(Named::Data(&data).sent(), held);
        let address = format!("data:image/png;base64,{data}");
        assert_eq!(Named::Address(&address).sent(), held);
        let folder = Folder::new("sent");
        let file = folder.0.join("ekran.png");
        fs::write(&file, PNG).unwrap();
        let path = file.to_str().unwrap();
        assert_eq!(Named::Path(path).sent(), Some(Sent::File(file.clone())));
        for lost in [
            Named::Data("aaaa"),
            Named::Address("https://ornek.dev/a.png"),
            Named::Address("data:text/html;base64,aaaa"),
            Named::Path("ekran.png"),
            Named::Path(&format!("/{path}")),
            Named::Path(r"\\sunucu\paylasim\a.png"),
            Named::Path("//sunucu/paylasim/a.png"),
            Named::Path(folder.0.to_str().unwrap()),
            Named::Path(""),
        ] {
            assert_eq!(lost.sent(), None, "{lost:?}");
        }
        assert_eq!((ending(PNG), ending(b"%PDF")), (Some("png"), None));
    }

    #[test]
    fn a_message_without_pictures_stays_what_it_was() {
        assert_eq!(claude("a\"b", &[]).unwrap(), r#""a\"b""#);
        assert_eq!(
            acp("a", &[], None).unwrap(),
            r#"[{"type":"text","text":"a"}]"#
        );
        assert_eq!(
            codex("a", &[]).unwrap(),
            r#"[{"type":"text","text":"a","text_elements":[]}]"#
        );
    }
}
