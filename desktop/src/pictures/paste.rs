//! What the clipboard holds besides text. A picture out of it becomes a file:
//! that is how the assistants take it.
use huddlemux_core::{system, time};
use image::{DynamicImage, ExtendedColorType, ImageEncoder, RgbaImage, codecs};
use memchr::memmem;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Begins the name of every file that was pasted.
const NAME: &str = "yapistirilan-";
pub(super) const FOLDER: &str = "pictures";
/// After this time a pasted picture is removed.
const AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// A photo as PNG can be larger than a message takes.
const HEAVY: usize = 8_000_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Files(Vec<PathBuf>),
    Picture(PathBuf),
    /// Text or nothing.
    Text,
}
/// Files come before text: a file manager adds their names. Text comes before a
/// picture: a table adds how it looks.
pub(crate) fn find() -> Result<Found, String> {
    // A test leaves the clipboard of this computer alone.
    if cfg!(test) {
        return Ok(Found::Text);
    }
    let Ok(mut board) = arboard::Clipboard::new() else {
        return Ok(Found::Text);
    };
    if let Ok(files) = board.get().file_list()
        && !files.is_empty()
    {
        return Ok(Found::Files(files));
    }
    let text = board.get_text().unwrap_or_default();
    if !address(&text) {
        return Ok(Found::Text);
    }
    let picture = match board.get_image() {
        Ok(picture) => picture,
        // Another program reads it just now, as one that keeps what was copied.
        Err(arboard::Error::ClipboardOccupied) => return Err("Panodaki görsel okunamadı.".into()),
        Err(_) => return Ok(Found::Text),
    };
    let (width, height) = (picture.width as u32, picture.height as u32);
    let pixels = RgbaImage::from_raw(width, height, picture.bytes.into_owned());
    let kept = pixels.map(|pixels| {
        let dir = system::own().map_err(io::Error::other)?.join(FOLDER);
        keep(&dir, pixels)
    });
    match kept {
        Some(Ok(path)) => Ok(Found::Picture(path)),
        Some(Err(e)) => Err(format!("Panodaki görsel kaydedilemedi. {e}")),
        None => Err("Panodaki görsel okunamadı.".into()),
    }
}
/// Writes a picture that was made in this window to where pasted ones lie.
pub(crate) fn store(pixels: RgbaImage) -> Result<PathBuf, String> {
    // A test leaves the folder of this user alone.
    let own = match cfg!(test) {
        true => std::env::temp_dir().join(format!("ortak-store-{}", std::process::id())),
        false => system::own()?,
    };
    keep(&own.join(FOLDER), pixels).map_err(|e| e.to_string())
}
/// Nothing, or only the address a browser adds to a picture.
fn address(text: &str) -> bool {
    let text = text.trim();
    let web = text.starts_with("https://") || text.starts_with("http://");
    text.is_empty() || web && !text.contains(char::is_whitespace)
}
/// Writes a picture into the own folder of Ortak, which only the user can read.
fn keep(dir: &Path, mut pixels: RgbaImage) -> io::Result<PathBuf> {
    // Some programs of Windows leave the opacity of all points at zero.
    if pixels.pixels().all(|p| p.0[3] == 0) {
        pixels.pixels_mut().for_each(|p| p.0[3] = 255)
    }
    let whole = pixels.pixels().all(|p| p.0[3] == 255);
    let picture = DynamicImage::from(pixels);
    let picture: DynamicImage = if whole {
        picture.into_rgb8().into()
    } else {
        picture
    };
    let (kind, bytes) = encode(&picture).map_err(io::Error::other)?;
    system::private(dir)?;
    let now = time::now();
    for n in 1..100 {
        let path = dir.join(format!("{NAME}{now}-{n}.{kind}"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(mut file) => {
                file.write_all(&bytes)?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
/// PNG keeps every point, as a picture of a screen needs it.
fn encode(picture: &DynamicImage) -> image::ImageResult<(&'static str, Vec<u8>)> {
    use codecs::png::{CompressionType, FilterType, PngEncoder};
    let (width, height) = (picture.width(), picture.height());
    let mut bytes = Vec::new();
    let kind = match picture {
        DynamicImage::ImageRgb8(_) => ExtendedColorType::Rgb8,
        _ => ExtendedColorType::Rgba8,
    };
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::Adaptive)
        .write_image(picture.as_bytes(), width, height, kind)?;
    if bytes.len() <= HEAVY {
        return Ok(("png", bytes));
    }
    let mut small = Vec::new();
    let jpeg = codecs::jpeg::JpegEncoder::new_with_quality(&mut small, 90);
    picture.to_rgb8().write_with_encoder(jpeg)?;
    Ok(("jpg", small))
}
/// A file that `keep` wrote.
pub(super) fn own(path: &Path) -> bool {
    named(path, NAME)
}
/// A file in the folder of these pictures whose name begins like this.
pub(super) fn named(path: &Path, start: &str) -> bool {
    let name = path.file_name().and_then(|n| n.to_str());
    let folder = path.parent().and_then(Path::file_name);
    name.is_some_and(|n| n.starts_with(start)) && folder.is_some_and(|f| f == FOLDER)
}
/// Removes pictures that were pasted or taken out of a log long ago, unless they stand
/// in a message that was not sent yet.
pub(crate) fn sweep() {
    // When that cannot be told, all of them stay.
    let texts = |own: &Path| {
        let mut texts = crate::keep::texts(own)?;
        texts.extend(crate::shelf::text(own)?);
        io::Result::Ok(texts)
    };
    let found = system::own().map(|own| (texts(&own), own));
    if let Ok((Ok(kept), own)) = found {
        clear(&own.join(FOLDER), &kept, SystemTime::now())
    }
}
fn clear(dir: &Path, kept: &[Vec<u8>], now: SystemTime) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry.metadata().is_ok_and(|about| {
            let age = about
                .modified()
                .ok()
                .and_then(|at| now.duration_since(at).ok());
            about.is_file() && age.is_some_and(|age| age > AGE)
        });
        let name = entry.file_name();
        let needed = |text: &Vec<u8>| memmem::find(text, name.as_encoded_bytes()).is_some();
        let ours = own(&entry.path()) || super::old::own(&entry.path());
        if old && ours && !kept.iter().any(needed) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("ortak-paste-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }
        fn pictures(&self) -> PathBuf {
            self.0.join(FOLDER)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_pasted_picture_becomes_a_private_file() {
        let f = Folder::new("keep");
        let dir = f.pictures();
        let clear = RgbaImage::from_pixel(4, 3, Rgba([10, 20, 30, 0]));
        let first = keep(&dir, clear).unwrap();
        // Without any opacity nothing would be seen: that is a fault of its maker.
        let read = image::open(&first).unwrap();
        assert_eq!(read.color(), image::ColorType::Rgb8);
        assert_eq!(read.to_rgba8().get_pixel(1, 1).0, [10, 20, 30, 255]);
        let mut half = RgbaImage::from_pixel(4, 3, Rgba([10, 20, 30, 255]));
        half.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        let second = keep(&dir, half).unwrap();
        assert_ne!(first, second);
        let read = image::open(&second).unwrap().to_rgba8();
        assert_eq!(read.get_pixel(0, 0).0[3], 0);
        assert!(own(&first) && own(&second) && !own(Path::new("/a/ekran.png")));
        assert!(huddlemux_core::picture::Picture::open(&first).is_ok());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&dir), mode(&first)), (0o700, 0o600));
        }
    }

    #[test]
    fn only_old_pictures_of_ortak_are_removed() {
        let f = Folder::new("sweep");
        let dir = f.pictures();
        let kept = keep(&dir, RgbaImage::new(2, 2)).unwrap();
        let other = dir.join("ekran.png");
        fs::write(&other, b"x").unwrap();
        let past = dir.join("gecmis-0.png");
        fs::write(&past, b"x").unwrap();
        let soon = SystemTime::now() + AGE - Duration::from_secs(60);
        clear(&dir, &[], soon);
        assert!(kept.exists() && other.exists() && past.exists());
        let late = soon + Duration::from_secs(120);
        // Its message still waits to be sent.
        let draft = format!("{{\"pictures\":[{:?}]}}", kept.display());
        clear(&dir, &[b"{}".into(), draft.into()], late);
        assert!(kept.exists() && !past.exists());
        clear(&dir, &[b"{}".into()], late);
        assert!(!kept.exists() && other.exists());
        clear(&f.0.join("yok"), &[], late);
    }

    #[test]
    fn a_picture_with_too_much_in_it_is_written_as_a_photo() {
        // Every point is another one, so PNG cannot make it smaller.
        let mut seed = 1u32;
        let noise = RgbaImage::from_fn(2000, 1500, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [a, b, c, _] = seed.to_be_bytes();
            Rgba([a, b, c, 255])
        });
        let (kind, bytes) = encode(&DynamicImage::from(noise).into_rgb8().into()).unwrap();
        assert_eq!(kind, "jpg");
        assert!(bytes.len() < HEAVY && bytes.starts_with(&[0xff, 0xd8, 0xff]));
    }

    #[test]
    fn the_address_beside_a_picture_is_no_text() {
        for text in ["", "  \n", "https://ornek.com/a.png", " http://ornek.com "] {
            assert!(address(text), "{text}");
        }
        for text in ["Ad\tTutar", "https://ornek.com bak", "ornek.com"] {
            assert!(!address(text), "{text}");
        }
    }
}
