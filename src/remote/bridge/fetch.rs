//! A file for the client, after a click on its name in an answer. This is the only request
//! that brings a path, so it gives no more than the chat is about: files of the project, and
//! files outside of it that the chat has named with their whole path. They are only read.
use super::{BAD, files, random_code};
use crate::{
    archive::named,
    json::{Value, quote},
};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
};

/// The word in the answer to hello.
pub const FEATURE: &str = "fetch";
pub const LARGEST: u64 = 100 * 1024 * 1024;
/// Files that are on their way at the same time.
const OPEN: usize = 8;
const LONGEST: usize = 4096;
const OUT: &str = "Bu dosya projenin dışında ve sohbette tam yoluyla geçmiyor.";
const PRIVATE: &str =
    "Bu dosya anahtarların ve parolaların durduğu bir yerde. Güvenlik için getirilmiyor.";
/// Folders from which nothing comes, also when the project is around them. A name in an
/// answer can be the words of somebody else that the assistant has read.
const SAFES: [&str; 12] = [
    "/.ssh/",
    "/.gnupg/",
    "/.aws/",
    "/.azure/",
    "/.kube/",
    "/.docker/",
    "/.password-store/",
    "/.config/gcloud/",
    "/roaming/gcloud/",
    "/.config/gh/",
    "/keyrings/",
    "/library/keychains/",
];
/// Files that hold the keys of a program, by the end of their path. The folders of the
/// assistants also hold plans and notes, so only these stay there.
const KEYS: [&str; 13] = [
    "/.netrc",
    "/_netrc",
    "/.git-credentials",
    "/.npmrc",
    "/.pypirc",
    "/.pgpass",
    "/.codex/auth.json",
    "/opencode/auth.json",
    "/.credentials.json",
    "/oauth_creds.json",
    "/antigravity-oauth-token",
    "/.config/git/credentials",
    "/github cli/hosts.yml",
];
const LEADS_OUT: &str = "Bu ad projenin dışına götüren bir bağlantı.";
const CHANGED: &str = "Dosya gönderilirken değişti. Yeniden dene.";

struct Loan {
    file: File,
    size: u64,
    at: u64,
}
/// What one connection is getting.
#[derive(Default)]
pub struct Loans(HashMap<String, Loan>);
impl Loans {
    /// With a name a file begins. With the id that came back comes its next piece, or its end.
    /// `log` tells where the chat is kept that the name was read in.
    pub fn request(
        &mut self,
        v: &Value<'_>,
        root: &Path,
        log: &dyn Fn() -> Option<PathBuf>,
    ) -> Result<String, String> {
        let id = v["file"].text();
        if id.is_empty() {
            return self.begin(&place(v["name"].text(), root, log)?);
        }
        if v["drop"].yes() {
            self.0.remove(id);
            return Ok("{}".into());
        }
        let most = v["most"].number::<usize>().ok_or(BAD)?;
        let piece = self.piece(id, v["at"].number().ok_or(BAD)?, most);
        // Nobody can go on with it after a failure.
        if piece.is_err() || self.0.get(id).is_some_and(|loan| loan.at == loan.size) {
            self.0.remove(id);
        }
        Ok(format!(r#"{{"data":"{}"}}"#, files::encode(&piece?)))
    }
    fn begin(&mut self, path: &Path) -> Result<String, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // A pipe would wait for somebody who writes, so it is not even opened.
        let kind = path.metadata().map_err(|_| missing(&name))?;
        if kind.is_dir() {
            return Err(format!("{name} bir klasör. Yalnızca dosyalar getirilir."));
        }
        if !kind.is_file() {
            return Err(format!("{name} okunabilir bir dosya değil."));
        }
        let unread = |_| format!("{name} uzak bilgisayarda okunamadı. İzinlerini denetle.");
        let file = opened(path).map_err(unread)?;
        let about = file.metadata().map_err(unread)?;
        let size = about.len();
        if !about.is_file() {
            return Err(missing(&name));
        }
        if size > LARGEST {
            let (has, most) = (size / 1024 / 1024, LARGEST / 1024 / 1024);
            return Err(format!(
                "{name} çok büyük: {has} MB. En çok {most} MB’lık dosya getirilir."
            ));
        }
        let id = self.lend(file, size)?;
        Ok(format!(
            r#"{{"file":{},"name":{},"path":{},"size":{size}}}"#,
            quote(&id),
            quote(&name),
            quote(&crate::editors::plain(&path.to_string_lossy()))
        ))
    }
    /// Keeps a file open whose pieces are asked for by the id that this gives.
    pub(super) fn lend(&mut self, file: File, size: u64) -> Result<String, String> {
        if self.0.len() >= OPEN {
            return Err("Aynı anda çok fazla dosya getiriliyor. Biri bitince yeniden dene.".into());
        }
        let id = random_code()?;
        if size > 0 {
            self.0.insert(id.clone(), Loan { file, size, at: 0 });
        }
        Ok(id)
    }
    fn piece(&mut self, id: &str, at: u64, most: usize) -> Result<Vec<u8>, String> {
        let loan = self.0.get_mut(id).ok_or(BAD)?;
        if at != loan.at || !(1..=files::PIECE).contains(&most) {
            return Err(BAD.into());
        }
        let mut bytes = vec![0; most.min((loan.size - at) as usize)];
        loan.file
            .seek(SeekFrom::Start(at))
            .and_then(|_| loan.file.read_exact(&mut bytes))
            .map_err(|_| CHANGED)?;
        loan.at += bytes.len() as u64;
        Ok(bytes)
    }
}
/// A pipe can have come to its place since the look at it, and would wait all the same.
pub(super) fn opened(path: &Path) -> std::io::Result<File> {
    let mut how = File::options();
    #[cfg(unix)]
    {
        const NONBLOCK: i32 = if cfg!(any(target_os = "linux", target_os = "android")) {
            0o4000
        } else {
            4
        };
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut how, NONBLOCK);
    }
    how.read(true).open(path)
}
pub(super) fn missing(name: &str) -> String {
    format!("{name} uzak bilgisayarda bulunamadı. Taşınmış ya da silinmiş olabilir.")
}
/// Keys and passwords are kept there.
fn safe(path: &Path) -> bool {
    let path = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let folder = format!("{path}/");
    KEYS.iter().any(|key| path.ends_with(key)) || SAFES.iter().any(|safe| folder.contains(safe))
}
/// Refuses a file of the project whose name says that it holds keys. It need not be there.
pub(super) fn plain(root: &Path, given: &str) -> Result<(), String> {
    match safe(&root.join(given)) {
        true => Err(PRIVATE.into()),
        false => Ok(()),
    }
}
/// Whether a link on the way to a file leads out of the project. It is not told what is there.
fn leaves(root: &Path, below: &Path) -> bool {
    let mut way = root.to_owned();
    below.components().any(|part| {
        way.push(part);
        let real = way.canonicalize();
        way.is_symlink() && !real.is_ok_and(|real| real.starts_with(root))
    })
}
/// The file of the project with exactly this path in it.
pub(super) fn exact(given: &str, root: &Path) -> Result<PathBuf, String> {
    let odd = given.is_empty() || given.len() > LONGEST || given.chars().any(char::is_control);
    let plain = |part| matches!(part, Component::Normal(_));
    let strange = cfg!(windows) && given.contains([':', '\\']);
    if odd || strange || !Path::new(given).components().all(plain) {
        return Err(BAD.into());
    }
    match root.join(given).canonicalize() {
        Ok(real) if !real.starts_with(root) => Err(LEADS_OUT.into()),
        // By the name that was asked for as well: a link can hide what it leads to.
        Ok(real) if safe(&real) || safe(&root.join(given)) => Err(PRIVATE.into()),
        Ok(real) => Ok(real),
        Err(_) if leaves(root, Path::new(given)) => Err(LEADS_OUT.into()),
        Err(_) => Err(missing(given)),
    }
}
/// The file that a name in an answer means.
fn place(given: &str, root: &Path, log: &dyn Fn() -> Option<PathBuf>) -> Result<PathBuf, String> {
    let odd = given.is_empty() || given.len() > LONGEST || given.chars().any(char::is_control);
    if odd {
        return Err(BAD.into());
    }
    let real = |path: &Path| path.canonicalize().ok();
    let given_out = |real: PathBuf| match safe(&real) {
        true => Err(PRIVATE.to_owned()),
        false => Ok(real),
    };
    // What a path in the project is called there. One that climbs is not taken for one.
    let near = PathBuf::from(crate::editors::plain(&root.to_string_lossy()));
    let inside = |path: &Path| {
        let climbs = path.components().any(|part| part == Component::ParentDir);
        let mut roots = [root, &near].into_iter().filter(|_| !climbs);
        roots.find_map(|root| path.strip_prefix(root).ok().map(Path::to_owned))
    };
    if let Some(path) = named::whole(given) {
        let real = real(&path);
        if let Some(below) = inside(&path) {
            return match real {
                Some(real) if real.starts_with(root) => given_out(real),
                None if !leaves(root, &below) => Err(missing(given)),
                // Also when the chat has named it: its name does not say what it leads to.
                _ => Err(LEADS_OUT.into()),
            };
        }
        // Of any other file it is not told whether it is there.
        if !log().is_some_and(|log| named::knows(&log, given)) {
            return Err(OUT.into());
        }
        return match real {
            _ if safe(&path) => Err(PRIVATE.into()),
            Some(real) => given_out(real),
            None => Err(missing(given)),
        };
    }
    let plain = |part| matches!(part, Component::Normal(_) | Component::CurDir);
    let strange = given.starts_with(['/', '\\', '~']) || cfg!(windows) && given.contains(':');
    if strange || !Path::new(given).components().all(plain) {
        return Err(OUT.into());
    }
    match real(&root.join(given)) {
        Some(real) if real.starts_with(root) => return given_out(real),
        None if !leaves(root, Path::new(given)) => {}
        _ => return Err(LEADS_OUT.into()),
    }
    // Answers often leave out the first folders.
    let end = format!("/{}", given.trim_start_matches("./"));
    let all = crate::files::list(root)?.paths;
    let same: Vec<_> = all.iter().filter(|path| path.ends_with(&end)).collect();
    if let [only] = same[..]
        && let Some(real) = real(&root.join(only)).filter(|real| real.starts_with(root))
    {
        return given_out(real);
    }
    if let Some(path) = log().and_then(|log| named::find(&log, given)) {
        // The file that the name leads to is looked at and opened, not the name.
        return match real(&path) {
            _ if safe(&path) => Err(PRIVATE.into()),
            Some(real) if inside(&path).is_some() && !real.starts_with(root) => {
                Err(LEADS_OUT.into())
            }
            Some(real) => given_out(real),
            None => Err(missing(given)),
        };
    }
    match same[..] {
        [first, second, ..] => Err(format!(
            "{given} adında birden çok dosya var: {first}, {second}."
        )),
        _ => Err(format!(
            "{given} projede yok, sohbette de tam yolu geçmiyor."
        )),
    }
}

#[cfg(all(test, unix))]
mod tests;
