use super::*;
use crate::json::parse;

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let dir = format!("ortak-bridge-files-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        let _ = fs::remove_dir_all(&dir);
        Self(dir)
    }
    fn files(&self) -> Files {
        Files::at(self.0.join(FOLDER))
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// Asks as a client does.
fn ask(files: &mut Files, request: &str) -> Result<String, String> {
    files.request(&parse(request.as_bytes()).unwrap())
}
fn begin(files: &mut Files, name: &str, size: usize) -> Result<String, String> {
    let request = format!(r#"{{"name":{},"size":{size}}}"#, quote(name));
    let reply = ask(files, &request)?;
    Ok(parse(reply.as_bytes()).unwrap()["file"].text().to_owned())
}
fn add(files: &mut Files, id: &str, at: usize, bytes: &[u8]) -> Result<String, String> {
    let data = encode(bytes);
    ask(
        files,
        &format!(r#"{{"file":"{id}","at":{at},"data":"{data}"}}"#),
    )
}
fn bring(files: &mut Files, name: &str, bytes: &[u8]) -> String {
    let id = begin(files, name, bytes.len()).unwrap();
    if !bytes.is_empty() {
        add(files, &id, 0, bytes).unwrap();
    }
    id
}
fn take(files: &mut Files, ids: &[&str]) -> Result<Vec<PathBuf>, String> {
    let ids: Vec<_> = ids.iter().map(|id| quote(id)).collect();
    let ids = format!("[{}]", ids.join(","));
    files.take(&parse(ids.as_bytes()).unwrap(), "Bak")
}

#[test]
fn a_file_comes_in_pieces_into_a_folder_of_its_own() {
    let f = Folder::new("pieces");
    let mut files = f.files();
    let id = begin(&mut files, "../../.ssh/rapor.pdf", 7).unwrap();
    assert_eq!(add(&mut files, &id, 0, b"abcd").unwrap(), r#"{"have":4}"#);
    assert_eq!(take(&mut files, &[&id]), Err(GONE.into()), "only a part");
    assert_eq!(add(&mut files, &id, 4, b"efg").unwrap(), r#"{"have":7}"#);
    let paths = take(&mut files, &[&id]).unwrap();
    assert_eq!(paths[0], f.0.join(FOLDER).join(&id).join("rapor.pdf"));
    assert_eq!(fs::read(&paths[0]).unwrap(), b"abcdefg");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let own = paths[0].parent().unwrap();
        let modes = (mode(&paths[0]), mode(own), mode(own.parent().unwrap()));
        assert_eq!(modes, (0o600, 0o700, 0o700));
    }
    let empty = bring(&mut files, "boş.txt", b"");
    assert_eq!(
        fs::read(&take(&mut files, &[&empty]).unwrap()[0]).unwrap(),
        b""
    );
    // Another connection does not know it.
    assert_eq!(take(&mut f.files(), &[&id]), Err(GONE.into()));
}

#[test]
fn what_does_not_fit_is_refused() {
    let f = Folder::new("bounds");
    let mut files = f.files();
    let id = begin(&mut files, "a.txt", 4).unwrap();
    for (at, bytes) in [(1, b"ab".as_slice()), (0, b""), (0, b"abcde")] {
        assert_eq!(add(&mut files, &id, at, bytes), Err(BAD.into()));
    }
    let broken = format!(r#"{{"file":"{id}","at":0,"data":"a.=="}}"#);
    assert_eq!(ask(&mut files, &broken), Err(BAD.into()));
    add(&mut files, &id, 0, b"abcd").unwrap();
    assert!(add(&mut files, &id, 4, b"e").is_err(), "it is whole");
    assert_eq!(add(&mut files, "../x", 0, b"e"), Err(GONE.into()));
    let large = begin(&mut files, "a.zip", LARGEST as usize + 1).unwrap_err();
    assert!(large.contains("32 MB"), "{large}");
    // What was promised counts, and what was given up does not.
    let mut ids = Vec::new();
    let full = loop {
        match begin(&mut files, "a.zip", LARGEST as usize) {
            Ok(id) => ids.push(id),
            Err(why) => break why,
        }
    };
    assert!(full.contains("Yeniden bağlan") && ids.len() == 15, "{full}");
    let drop = format!(r#"{{"file":"{}","drop":true}}"#, ids[0]);
    ask(&mut files, &drop).unwrap();
    assert!(!f.0.join(FOLDER).join(&ids[0]).exists());
    assert!(begin(&mut files, "a.zip", LARGEST as usize).is_ok());
}

#[test]
fn a_name_cannot_lead_anywhere() {
    for (given, kept) in [
        ("rapor.pdf", "rapor.pdf"),
        ("Bütçe Ocak (2).xlsx", "Bütçe Ocak (2).xlsx"),
        ("../../.ssh/authorized_keys", "authorized_keys"),
        (r"C:\Users\ali\not.md", "not.md"),
        (".bashrc", "bashrc"),
        ("..", "dosya"),
        ("", "dosya"),
        ("a\" @\"b.txt", "a_ __b.txt"),
        ("a\n@b:c.txt", "a__b_c.txt"),
        ("con", "_con"),
        ("NUL.tar.gz", "_NUL.tar.gz"),
        ("lpt1.txt", "_lpt1.txt"),
        ("COM¹", "_COM¹"),
        ("company.txt", "company.txt"),
        ("rapor. .", "rapor"),
    ] {
        assert_eq!(name(given), kept, "{given:?}");
    }
    let long = name(&format!("{}.pdf", "ş".repeat(300)));
    assert!(long.len() < 120 && long.ends_with("ş.pdf"), "{long}");
}

#[test]
fn pictures_go_as_pictures_and_others_by_their_path() {
    let f = Folder::new("kinds");
    let mut files = f.files();
    let shot = bring(&mut files, "ekran", b"\x89PNG\r\n\x1a\n-");
    let words_ = bring(&mut files, "iş planı.md", b"Plan");
    let paths = take(&mut files, &[&shot, &words_]).unwrap();
    let (pictures, others) = kinds(&paths, true);
    assert_eq!(pictures[0].path, paths[0]);
    assert_eq!(others, paths[1..]);
    let said = format!(
        "Bak\n\nEkteki dosya: {}",
        mention(paths[1].to_str().unwrap())
    );
    assert_eq!(words("Bak", &others), said);
    // Whoever takes no pictures gets the path of all of them.
    let (pictures, others) = kinds(&paths, false);
    assert!(pictures.is_empty() && others == paths);
    assert!(words("Bak", &others).contains("Ekteki dosyalar: @"));
    assert_eq!(words("Bak", &[]), "Bak");
    let long = "a".repeat(LETTERS - 10);
    let ids = format!("[{}]", quote(&words_));
    let long = files.take(&parse(ids.as_bytes()).unwrap(), &long);
    assert!(long.unwrap_err().contains("Mesajı kısalt"));
}

#[test]
fn only_complete_image_uploads_can_steer_codex() {
    use super::super::{
        Root, STEER_IMAGES,
        worker::{Slot, ready},
    };
    use crate::{model::Provider, stream::Steering};
    let f = Folder::new("steer");
    let root = Root {
        id: random_code().unwrap(),
        dir: f.0.clone(),
    };
    let mut files = f.files();
    let image = bring(&mut files, "shot.png", b"GIF89a");
    let stale = bring(&mut files, "stale.png", b"GIF89a");
    let unused = f.0.join(FOLDER).join(&stale).join("stale.png");
    let fake = bring(&mut files, "fake.png", b"text");
    let rejected = f.0.join(FOLDER).join(&fake).join("fake.png");
    let half = begin(&mut files, "half.gif", 10).unwrap();
    add(&mut files, &half, 0, b"GIF89a").unwrap();
    let path = f.0.join(FOLDER).join(&image).join("shot.png");
    let (image, fake, half) = (quote(&image), quote(&fake), quote(&half));
    let mut steer = |slot: &mut Slot, op: &str, ids: &str| {
        let request = format!(r#"{{"op":"{op}","files":{ids},"serial":0,"text":"Bak"}}"#);
        files.steer(slot, &root, &parse(request.as_bytes()).unwrap())
    };
    let ids = format!("[{image}]");
    let (mut slot, mut out) = ready(Provider::Codex);
    for wrong in [
        "[]",
        "null",
        "[42]",
        &image,
        &format!("[{half}]"),
        &format!("[{image},{fake}]"),
        &format!("[{}]", quote(path.to_str().unwrap())),
    ] {
        assert!(steer(&mut slot, STEER_IMAGES, wrong).is_err(), "{wrong}");
    }
    assert!(steer(&mut slot, "steer", &ids).is_err());
    assert!(steer(&mut ready(Provider::Claude).0, STEER_IMAGES, &ids).is_err());
    // Refusals leave the first serial available.
    steer(&mut slot, STEER_IMAGES, &ids).unwrap();
    assert!(out.take_direction().is_none());
    assert_eq!(
        out.take_direction_with_pictures(),
        Some(("Bak".into(), vec![Picture::open(&path).unwrap()]))
    );
    assert!(out.take_direction_with_pictures().is_none());
    out.steering(Steering::Accepted);
    assert!(steer(&mut slot, STEER_IMAGES, &ids).is_err());
    // The image is complete, but this serial has already been consumed.
    assert!(steer(&mut slot, STEER_IMAGES, &format!("[{image},\"{stale}\"]")).is_err());
    drop(files);
    assert!(!rejected.exists());
    assert!(!unused.exists());
    assert!(path.exists());
    let poll = slot.poll(0, None).unwrap();
    assert_eq!(
        parse(poll.as_bytes()).unwrap()["steer_serial"].number(),
        Some(1)
    );
}

#[test]
fn nothing_stays_that_nobody_needs() {
    let f = Folder::new("sweep");
    let dir = f.0.join(FOLDER);
    let mut files = f.files();
    let sent = bring(&mut files, "a.txt", b"a");
    let left = bring(&mut files, "b.txt", b"b");
    let half = begin(&mut files, "c.txt", 9).unwrap();
    take(&mut files, &[&sent]).unwrap();
    drop(files);
    assert!(dir.join(&sent).exists());
    assert!(!dir.join(left).exists() && !dir.join(half).exists());
    fs::create_dir(dir.join("notlar")).unwrap();
    let soon = SystemTime::now() + AGE - Duration::from_secs(60);
    sweep(&dir, soon);
    assert!(dir.join(&sent).exists());
    sweep(&dir, soon + Duration::from_secs(120));
    assert!(!dir.join(&sent).exists() && dir.join("notlar").exists());
    sweep(&f.0.join("yok"), soon);
}

#[test]
fn the_oldest_files_make_room() {
    let f = Folder::new("shrink");
    let dir = f.0.join("kopya");
    let make = |n: u64| {
        let (_, path, file) = fresh(&dir, "a.txt").unwrap().unwrap();
        file.set_len(10).unwrap();
        drop(file);
        let folder = path.parent().unwrap().to_owned();
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + n);
        let mut options = File::options();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            options
                .access_mode(FILE_WRITE_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        }
        #[cfg(not(windows))]
        options.read(true);
        options.open(&folder).unwrap().set_modified(at).unwrap();
        folder
    };
    let all = [make(1), make(3), make(2)];
    fs::create_dir(dir.join("notlar")).unwrap();
    shrink(&dir, 30);
    assert!(all.iter().all(|folder| folder.exists()));
    shrink(&dir, 25);
    let left = all.each_ref().map(|folder| folder.exists());
    assert_eq!(left, [false, true, true]);
    assert!(dir.join("notlar").exists());
}

#[test]
fn a_piece_fits_into_a_request() {
    assert!(encode(&vec![7; PIECE]).len() + 1024 < super::super::MAX_REQUEST);
    for bytes in [
        b"".as_slice(),
        b"f",
        b"fo",
        b"foo",
        b"foob",
        &[0xfb, 0xff, 0xfe, 0],
    ] {
        assert_eq!(decode(&encode(bytes)).as_deref(), Some(bytes));
    }
    for broken in ["a", "abc", "ab c", "a===", "=", "abcd=", "ab=c"] {
        assert_eq!(decode(broken), None, "{broken}");
    }
}
