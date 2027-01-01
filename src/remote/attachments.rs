//! Images picked on the phone. The browser supplies bytes only. The assistant gets
//! private, server-chosen paths that remain usable when a chat is resumed.
use super::bridge::files;
use crate::{
    picture::{self, Picture},
    system,
};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

pub const MAX_IMAGES: usize = 4;
const BYTES: usize = 3 * 1024 * 1024;
pub const MAX_BODY: usize = BYTES / 3 * 4 + 128 * 1024;
const FULL: &str = "Görsel eklenemedi. Bilgisayardaki boş alanı ve dosya izinlerini denetle.";
const BAD: &str = "Görsel açılamadı. Fotoğrafı yeniden seç.";
const LARGE: &str =
    "En çok 4 görsel gönderilebilir. Hazırlanan görsellerin toplamı 3 MB’ı geçmemeli.";
// Do not evict an active worker's files to make room for another upload.
const CACHE: u64 = 512 * 1024 * 1024;

pub fn caption(count: usize) -> &'static str {
    if count == 1 {
        "Ekteki görsele bak."
    } else {
        "Ekteki görsellere bak."
    }
}

#[derive(Debug, Default)]
pub struct Upload {
    pictures: Vec<Picture>,
    pending: Vec<PathBuf>,
}

impl Upload {
    pub fn decode(images: &[&str]) -> Result<Self, String> {
        Self::decode_in(&system::own()?, images)
    }

    /// The storage root comes from this computer, never from the phone.
    pub fn decode_in(home: &Path, images: &[&str]) -> Result<Self, String> {
        Self::save(&home.join("phone-files"), images)
    }

    fn save(dir: &Path, images: &[&str]) -> Result<Self, String> {
        if images.is_empty() || images.len() > MAX_IMAGES {
            return Err(LARGE.into());
        }
        let mut left = BYTES / 3 * 4;
        let mut selected = Vec::new();
        for image in images {
            left = left.checked_sub(image.len()).ok_or(LARGE)?;
            let data = files::decode(image).ok_or(BAD)?;
            let ext = format_of(&data).ok_or(BAD)?;
            selected.push((ext, data));
        }
        let lock = dir.with_extension("lock");
        if dir.is_symlink() || lock.is_symlink() {
            return Err(FULL.into());
        }
        system::private(dir).map_err(|_| FULL)?;
        // Desktop sharing and the terminal server may use this same cache.
        let _guard = system::lock_within(&lock, Duration::from_secs(5)).map_err(|_| FULL)?;
        files::sweep(dir, SystemTime::now());
        let needed = selected.iter().map(|(_, data)| data.len() as u64).sum();
        if !room(dir, needed).map_err(|_| FULL)? {
            return Err("Telefon görselleri için ayrılan 512 MB doldu.".into());
        }
        let mut upload = Self::default();
        for (i, (ext, data)) in selected.into_iter().enumerate() {
            let name = format!("telefon-{}.{ext}", i + 1);
            let (id, path, mut file) = files::fresh(dir, &name)?.ok_or(FULL)?;
            upload.pending.push(dir.join(id));
            file.write_all(&data).map_err(|_| FULL)?;
            file.flush().map_err(|_| FULL)?;
            drop(file);
            upload.pictures.push(Picture::from_phone(&path)?);
        }
        Ok(upload)
    }

    pub fn pictures(&self) -> &[Picture] {
        &self.pictures
    }

    /// The worker or transcript can still need these files. The normal age
    /// sweep will remove them after fourteen days on a subsequent upload.
    pub fn commit(mut self) {
        self.pending.clear();
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        for folder in &self.pending {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

fn format_of(bytes: &[u8]) -> Option<&'static str> {
    let (width, height) = picture::extent(bytes)?;
    if width.max(height) > 4096 || u64::from(width) * u64::from(height) > 8_000_000 {
        return None;
    }
    match picture::ending(bytes)? {
        "jpg" if bytes.ends_with(&[0xff, 0xd9]) && bytes.windows(2).any(|w| w == [0xff, 0xda]) => {
            Some("jpg")
        }
        "png"
            if bytes.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
                && bytes.windows(4).any(|w| w == b"IDAT") =>
        {
            Some("png")
        }
        _ => None,
    }
}

// A cancelled upload can disappear during the scan. Its Drop must not take
// the writer lock, which may already be held when a write fails.
fn present<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        result => result.map(Some),
    }
}

fn room(dir: &Path, mut total: u64) -> io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        let Some(folder) = present(entry)? else {
            continue;
        };
        if !present(folder.file_type())?.is_some_and(|kind| kind.is_dir()) {
            continue;
        }
        let Some(items) = present(fs::read_dir(folder.path()))? else {
            continue;
        };
        for item in items {
            if let Some(file) = present(item.and_then(|item| item.metadata()))?
                && file.is_file()
            {
                total = total.saturating_add(file.len());
                if total > CACHE {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
    fn folder() -> PathBuf {
        std::env::temp_dir().join(super::super::random_code().unwrap())
    }
    #[test]
    fn unaccepted_messages_leave_no_files_and_an_accepted_one_can_be_read_again() {
        let home = folder();
        let dir = home.join("phone-files");
        let upload = Upload::decode_in(&home, &[PNG, PNG]).unwrap();
        let pics = upload.pictures();
        assert_ne!(pics[0].path.parent(), pics[1].path.parent());
        assert_eq!(
            fs::read(&pics[1].path).unwrap(),
            files::decode(PNG).unwrap()
        );
        drop(upload);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let kept = Upload::decode_in(&home, &[PNG]).unwrap();
        let path = kept.pictures()[0].path.clone();
        kept.commit();
        assert!(path.is_file());
        files::sweep(
            &dir,
            SystemTime::now() + std::time::Duration::from_secs(15 * 86400),
        );
        assert!(!path.exists());
        fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn quota_counts_pending_files_and_releases_their_space_after_cancellation() {
        let home = folder();
        let dir = home.join("phone-files");
        let upload = Upload::decode_in(&home, &[PNG]).unwrap();
        let bytes = files::decode(PNG).unwrap().len() as u64;
        assert!(home.join("phone-files.lock").is_file());
        assert!(room(&dir, CACHE - bytes).unwrap());
        assert!(!room(&dir, CACHE - bytes + 1).unwrap());
        drop(upload);
        assert!(room(&dir, CACHE).unwrap());
        fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn quota_ignores_disappearing_entries_but_reports_other_errors() {
        let missing = io::ErrorKind::NotFound;
        let denied = io::ErrorKind::PermissionDenied;
        assert!(present::<()>(Err(missing.into())).unwrap().is_none());
        assert_eq!(
            present::<()>(Err(denied.into())).unwrap_err().kind(),
            denied
        );
    }
    #[test]
    fn rejects_non_images_excessive_dimensions_and_oversized_messages_before_writing() {
        let dir = folder();
        let mut pixels = files::decode(PNG).unwrap();
        pixels[16..20].copy_from_slice(&9000_u32.to_be_bytes());
        for bad in [
            "",
            "file:///tmp/x",
            "dGV4dA==",
            &PNG[..40],
            &files::encode(&pixels),
        ] {
            assert!(Upload::save(&dir, &[PNG, bad]).is_err());
        }
        assert!(Upload::save(&dir, &[PNG; MAX_IMAGES + 1]).is_err());
        assert!(Upload::save(&dir, &[PNG, &"A".repeat(BYTES / 3 * 4)]).is_err());
        assert!(!dir.exists());
    }
}
