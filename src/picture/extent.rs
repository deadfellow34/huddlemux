//! How many dots a picture has, as its first bytes say. A file of a few KB can hold one that
//! fills the memory of a phone.
use super::mime;

/// The width and the height. None when the file does not say them.
pub(crate) fn extent(bytes: &[u8]) -> Option<(u32, u32)> {
    let (wide, high) = match mime(bytes)? {
        "image/png" => png(bytes),
        "image/jpeg" => jpeg(bytes),
        "image/gif" => gif(bytes),
        _ => webp(bytes),
    }?;
    (wide > 0 && high > 0).then_some((wide, high))
}
fn at<const N: usize>(bytes: &[u8], from: usize) -> Option<[u8; N]> {
    bytes.get(from..)?.first_chunk().copied()
}
fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    let number = |from| Some(u32::from_be_bytes(at(bytes, from)?));
    (at(bytes, 12)? == *b"IHDR").then_some((number(16)?, number(20)?))
}
/// Goes from part to part up to the one that begins the picture. A smaller one for lists of
/// files stands inside of another part and is stepped over.
fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let number = |from| Some(u16::from_be_bytes(at(bytes, from)?));
    let mut from = 2;
    loop {
        let [sign, kind] = at(bytes, from)?;
        match kind {
            _ if sign != 0xff => return None,
            // Any number of these can stand before a part.
            0xff => from += 1,
            0x01 | 0xd0..=0xd7 => from += 2,
            0xc0..=0xcf if !matches!(kind, 0xc4 | 0xc8 | 0xcc) => {
                return Some((number(from + 7)?.into(), number(from + 5)?.into()));
            }
            // The picture itself or the end comes without its size.
            0xd8..=0xda => return None,
            _ => from += 2 + usize::from(number(from + 2)?.max(2)),
        }
    }
}
/// The first picture can be larger than the file says at its beginning.
fn gif(bytes: &[u8]) -> Option<(u32, u32)> {
    let number = |from| Some(u32::from(u16::from_le_bytes(at(bytes, from)?)));
    let [colors] = at(bytes, 10)?;
    let table = if colors & 0x80 == 0 {
        0
    } else {
        6 << (colors & 7)
    };
    let mut from = 13 + table;
    loop {
        match at(bytes, from)? {
            [b','] => {
                let end = |place, size| Some(number(from + place)? + number(from + size)?);
                let (wide, high) = (number(6)?, number(8)?);
                return Some((wide.max(end(1, 5)?), high.max(end(3, 7)?)));
            }
            [b'!'] => {
                from += 2;
                // Pieces with their length, up to an empty one.
                loop {
                    let [size] = at(bytes, from)?;
                    from += 1 + usize::from(size);
                    if size == 0 {
                        break;
                    }
                }
            }
            _ => return None,
        }
    }
}
fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    let short = |from| Some(u32::from(u16::from_le_bytes(at(bytes, from)?)) & 0x3fff);
    let long = |from| {
        let [a, b, c] = at(bytes, from)?;
        Some(u32::from_le_bytes([a, b, c, 0]) + 1)
    };
    match &at(bytes, 12)? {
        b"VP8X" => Some((long(24)?, long(27)?)),
        b"VP8 " => (at(bytes, 23)? == [0x9d, 1, 0x2a]).then_some((short(26)?, short(28)?)),
        b"VP8L" => {
            let sizes = u32::from_le_bytes(at(bytes, 21)?);
            let size = |bits: u32| (bits & 0x3fff) + 1;
            (at(bytes, 20)? == [0x2f]).then_some((size(sizes), size(sizes >> 14)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADS: [(&[u8], (u32, u32)); 7] = [
        (b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\x01\0\x02\0\0\0\x03\x08\x06\0\0\0", (65_538, 3)),
        (
            b"\xff\xd8\xff\xe0\0\x04\xff\xc0\xff\xff\xc4\0\x03-\xff\xc2\0\x11\x08\x01\x02\x03\x04\x03",
            (772, 258),
        ),
        (b"GIF89a\x02\0\x03\0\0\0\0,\0\0\0\0\x01\0\x01\0\0", (2, 3)),
        // With a table of colors and a remark, and a first picture that is larger.
        (
            b"GIF87a\x02\0\x03\0\x80\0\0rgbrgb!\xfe\x02ab\x01,\0!\xf9\0,\x01\0\0\0\0\x01\x04\0\0",
            (257, 4),
        ),
        (b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a\x05\x40\x06\0-", (5, 6)),
        (b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f\x04\x40\x01\0-", (5, 6)),
        (b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0\x04\0\0\x05\0\x01-", (5, 65_542)),
    ];

    #[test]
    fn every_kind_says_how_large_it_is() {
        for (bytes, size) in HEADS {
            assert_eq!(extent(bytes), Some(size), "{bytes:x?}")
        }
    }

    #[test]
    fn a_file_that_ends_early_or_says_nothing_has_no_size() {
        for (bytes, size) in HEADS {
            for end in 0..bytes.len() {
                let found = extent(&bytes[..end]);
                assert!(found.is_none_or(|found| found == size), "{end} {bytes:x?}")
            }
            assert_eq!(extent(&bytes[..12]), None)
        }
        for bytes in [
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\0\0\0\0\x03" as &[u8],
            b"\x89PNG\r\n\x1a\n\0\0\0\rtEXt\0\0\0\x01\0\0\0\x03",
            b"\xff\xd8\xff\xda\0\x04--\xff\xc0\0\x11\x08\0\x02\0\x02",
            b"\xff\xd8\xff\xe0\0\0\xff\xe0",
            b"GIF89a\x02\0\x03\0\0\0\0;",
            b"RIFF\0\0\0\0WEBPABCD\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
            b"<svg width='1'/>",
        ] {
            assert_eq!(extent(bytes), None, "{bytes:x?}")
        }
    }
}
