//! How a picture looks. It is read beside the window and made smaller there.
use iced::widget::image::Handle;
use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType, metadata::Orientation};
use std::{
    path::Path,
    sync::{Mutex, PoisonError},
};

/// Longest side in a chat; a dense screen shows it at twice its size.
pub(super) const SMALL: u32 = 480;
/// The same in the whole window.
pub(super) const LARGE: u32 = 2400;
/// Larger ones are not drawn. The assistants still take them.
const MEMORY: u64 = 400_000_000;

/// The same in the message box, where only its middle is shown.
const TILE: u32 = 128;

/// A picture as the chat shows it.
#[derive(Clone, Debug)]
pub struct Small {
    pub handle: Handle,
    /// The square in the middle of it.
    pub tile: Handle,
    /// Width and height of the file itself.
    pub size: (u32, u32),
}
impl Small {
    fn of(picture: &DynamicImage, size: (u32, u32)) -> Self {
        Self {
            handle: handle(picture.clone()),
            tile: handle(picture.resize_to_fill(TILE, TILE, FilterType::Triangle)),
            size,
        }
    }
}
fn handle(picture: DynamicImage) -> Handle {
    let pixels = picture.into_rgba8();
    let (width, height) = pixels.dimensions();
    Handle::from_rgba(width, height, pixels.into_raw())
}
/// None for a file that cannot be drawn.
pub(super) fn small(path: &Path) -> Option<Small> {
    let (picture, size) = read(path, SMALL)?;
    Some(Small::of(&picture, size))
}
pub(super) fn large(path: &Path) -> Option<Handle> {
    sized(path).map(|(picture, _)| picture)
}
/// The same with the size of the file.
pub(crate) fn sized(path: &Path) -> Option<(Handle, (u32, u32))> {
    read(path, LARGE).map(|(picture, size)| (handle(picture), size))
}
/// The picture no longer than `most`, and the size of the file.
fn read(path: &Path, most: u32) -> Option<(DynamicImage, (u32, u32))> {
    // A photo takes hundreds of megabytes while it is read: one at a time.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MEMORY {
        return None;
    }
    // A phone stores its photos lying and says how to turn them.
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    let (width, height) = (picture.width(), picture.height());
    if width.max(height) > most {
        picture = picture.thumbnail(most, most)
    }
    picture.apply_orientation(turn);
    use Orientation::*;
    let lying = matches!(turn, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH);
    let size = if lying {
        (height, width)
    } else {
        (width, height)
    };
    Some((picture, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let name = format!("ortak-look-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
    fn drawn(handle: &Handle) -> (u32, u32) {
        match handle {
            Handle::Rgba { width, height, .. } => (*width, *height),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_large_picture_is_made_smaller() {
        for (format, name) in [
            (ImageFormat::Png, "a.png"),
            (ImageFormat::Jpeg, "a.jpg"),
            (ImageFormat::Gif, "a.gif"),
            (ImageFormat::WebP, "a.webp"),
        ] {
            let picture = RgbaImage::from_pixel(900, 600, Rgba([200, 40, 40, 255]));
            let picture = DynamicImage::from(picture);
            let mut bytes = std::io::Cursor::new(Vec::new());
            let picture: DynamicImage = match format {
                ImageFormat::Jpeg => picture.into_rgb8().into(),
                _ => picture,
            };
            picture.write_to(&mut bytes, format).unwrap();
            // The name does not count.
            let path = file(&format!("{name}.txt"), bytes.get_ref());
            let seen = small(&path).unwrap();
            assert_eq!(
                (seen.size, drawn(&seen.handle)),
                ((900, 600), (480, 320)),
                "{name}"
            );
            assert_eq!(drawn(&seen.tile), (128, 128), "{name}");
            assert_eq!(drawn(&large(&path).unwrap()), (900, 600), "{name}");
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn what_cannot_be_read_has_no_look() {
        let path = file("broken.png", b"\x89PNG\r\n\x1a\n and nothing else");
        assert!(small(&path).is_none());
        std::fs::remove_file(&path).unwrap();
        assert!(small(&path).is_none() && large(&path).is_none(), "gone");
    }
}
