//! Optional cross-session history. The transient snapshot remains authoritative
//! for undo. Only private, content-addressed blobs and manifests outlive it.
//! All methods perform disk I/O and should run off the UI thread.
use super::{MIB, Snapshot, Store, compare, run};
use crate::{
    cache::hash,
    json::{self, quote},
    secrets, system, time,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

pub mod range;
mod undo;
pub use undo::{modified, undo, undo_block};
const MAX_BLOB: u64 = 8 * MIB;
const MAX_POINT: u64 = 16 * MIB;
const BAD: &str = "Geçmiş kaydı geçersiz veya eksik.";
const FULL: &str = "Geçmiş sınırı doldu. Korunan noktaları veya disk sınırını denetle.";
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Default)]
pub struct Point {
    pub id: String,
    pub at: i64,
    pub pinned: bool,
    pub changed: usize,
    pub omitted: usize,
}
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub enabled: bool,
    pub days: u16,
    pub limit_mb: u64,
    pub used_bytes: u64,
    pub points: Vec<Point>,
    pub warning: String,
}

fn error(e: io::Error) -> String {
    format!("Zaman Makinesi: {e}")
}
fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && name.split('/').all(|s| {
            let part = s.to_ascii_lowercase();
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !matches!(
                    part.as_str(),
                    ".git"
                        | ".ssh"
                        | ".aws"
                        | ".huddlemux"
                        | ".ortak"
                        | ".gnupg"
                        | ".npmrc"
                        | ".netrc"
                        | "target"
                        | "node_modules"
                        | "dist"
                        | "build"
                        | ".venv"
                        | "__pycache__"
                        | "credentials"
                        | "credentials.json"
                        | "secrets.json"
                        | "id_rsa"
                        | "id_ed25519"
                        | "id_ecdsa"
                )
                && !part.starts_with(".env")
                && !part.starts_with("huddlemux-history-")
                && ![
                    ".pem",
                    ".key",
                    ".p12",
                    ".pfx",
                    ".kdbx",
                    ".jks",
                    ".keystore",
                    ".sqlite",
                    ".db",
                ]
                .iter()
                .any(|ext| part.ends_with(ext))
        })
}
fn valid_oid(name: &str) -> bool {
    matches!(name.len(), 40 | 64) && name.bytes().all(|b| b.is_ascii_hexdigit())
}
fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata().map_err(error)?;
    if !meta.is_file() || meta.len() > limit {
        return Err(BAD.into());
    }
    let mut b = Vec::new();
    fs::File::open(path)
        .map_err(error)?
        .take(limit + 1)
        .read_to_end(&mut b)
        .map_err(error)?;
    if b.len() as u64 != meta.len() {
        return Err(BAD.into());
    }
    Ok(b)
}
fn settings(days: u16, limit: u64) -> Result<()> {
    if !matches!(days, 1 | 3 | 7 | 14 | 30 | 90) || !matches!(limit, 250 | 500 | 1024 | 2048 | 5120)
    {
        Err("Geçersiz geçmiş sınırı.".into())
    } else {
        Ok(())
    }
}

struct Archive {
    root: PathBuf,
    project: String,
    prefix: String,
    days: u16,
    limit: u64,
    _lock: system::Lock,
}
struct Manifest {
    point: Point,
    path: PathBuf,
    ids: HashSet<String>,
    size: u64,
}
impl Archive {
    fn open(base: &Path, dir: &Path) -> Result<Self> {
        let root = base.join("history-v1");
        let project = dir.canonicalize().map_err(error)?;
        let project = project.to_str().ok_or(BAD)?.to_owned();
        let prefix = format!("{:016x}-", hash(&project));
        for path in [&root, &root.join("objects")] {
            if path.is_symlink() {
                return Err(BAD.into());
            }
            system::private(path).map_err(error)?;
        }
        if root.join("lock").is_symlink() {
            return Err(BAD.into());
        }
        let lock = system::lock(&root.join("lock"), true)?;
        let (days, limit) = if root.join("limits").exists() {
            let b = read(&root.join("limits"), 100)?;
            let s = std::str::from_utf8(&b).map_err(|_| BAD)?;
            let (a, b) = s.split_once(' ').ok_or(BAD)?;
            (a.parse().map_err(|_| BAD)?, b.parse().map_err(|_| BAD)?)
        } else {
            (14, 1024)
        };
        settings(days, limit)?;
        Ok(Self {
            root,
            project,
            prefix,
            days,
            limit,
            _lock: lock,
        })
    }
    fn pref(&self, name: &str) -> PathBuf {
        self.root.join(format!("{}{name}", self.prefix))
    }
    fn enabled(&self) -> Result<bool> {
        let path = self.pref("enabled");
        Ok(path.exists() && read(&path, 32768)? == self.project.as_bytes())
    }
    fn manifest(&self, path: &Path) -> Result<Manifest> {
        let b = read(path, MAX_POINT)?;
        let mut lines = b.split(|c| *c == b'\n');
        let first = json::parse(lines.next().ok_or(BAD)?).ok_or(BAD)?;
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or(BAD)?
            .to_owned();
        if !id.starts_with(&format!("{:016x}-", hash(first["project"].text())))
            || (id.starts_with(&self.prefix) && first["project"].text() != self.project)
        {
            return Err(BAD.into());
        }
        let point = Point {
            id,
            at: first["at"].number().ok_or(BAD)?,
            changed: first["changed"].number().ok_or(BAD)?,
            omitted: first["omitted"].number().ok_or(BAD)?,
            pinned: path.extension().is_some_and(|e| e == "pin"),
        };
        let mut ids = HashSet::new();
        for row in lines.filter(|l| !l.is_empty()) {
            let line = std::str::from_utf8(row).map_err(|_| BAD)?;
            let (oid, _) = line.split_once('\t').ok_or(BAD)?;
            if !valid_oid(oid) {
                return Err(BAD.into());
            }
            ids.insert(oid.to_owned());
        }
        Ok(Manifest {
            point,
            path: path.into(),
            ids,
            size: b.len() as u64,
        })
    }
    fn manifests(&self) -> Result<Vec<Manifest>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(error)? {
            let path = entry.map_err(error)?.path();
            if matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("point" | "pin")
            ) {
                out.push(self.manifest(&path)?);
            }
        }
        out.sort_by(|a, b| (b.point.at, &b.point.id).cmp(&(a.point.at, &a.point.id)));
        Ok(out)
    }
    fn find(&self, id: &str) -> Result<Manifest> {
        self.manifests()?
            .into_iter()
            .find(|m| m.point.id.starts_with(&self.prefix) && m.point.id == id)
            .ok_or_else(|| BAD.to_owned())
    }
    fn object(&self, id: &str) -> PathBuf {
        self.root.join("objects").join(id)
    }
    /// Retain pinned points first, then complete points newest first. A new
    /// point too large to fit must never evict all of the old ones.
    fn prune(&self, new: Option<&str>) -> Result<Status> {
        let mut manifests = self.manifests()?;
        manifests.sort_by_key(|m| (!m.point.pinned, Some(m.point.id.as_str()) != new));
        let mut sizes = HashMap::new();
        for entry in fs::read_dir(self.root.join("objects")).map_err(error)? {
            let entry = entry.map_err(error)?;
            let id = entry.file_name().to_string_lossy().into_owned();
            if valid_oid(&id) && entry.file_type().map_err(error)?.is_file() {
                sizes.insert(id, entry.metadata().map_err(error)?.len());
            }
        }
        let mut used = HashSet::new();
        let mut total = 0;
        let mut points = Vec::new();
        let mut full = false;
        let since = time::now() - i64::from(self.days) * 86400;
        for m in manifests {
            let mut extra = m.size;
            for id in m.ids.difference(&used) {
                extra += sizes.get(id).ok_or(BAD)?;
            }
            if !m.point.pinned && (m.point.at < since || total + extra > self.limit * MIB) {
                full |= Some(m.point.id.as_str()) == new;
                fs::remove_file(m.path).map_err(error)?;
                continue;
            }
            used.extend(m.ids);
            total += extra;
            if m.point.id.starts_with(&self.prefix) {
                points.push(m.point)
            }
        }
        for id in sizes.keys().filter(|s| !used.contains(*s)) {
            fs::remove_file(self.object(id)).map_err(error)?;
        }
        points.sort_by(|a, b| (b.at, &b.id).cmp(&(a.at, &a.id)));
        let warning = self.pref("warning");
        if full || total > self.limit * MIB {
            system::atomic(&warning, FULL.as_bytes()).map_err(error)?;
        } else if new.is_some() && warning.exists() {
            fs::remove_file(&warning).map_err(error)?;
        }
        Ok(Status {
            enabled: self.enabled()?,
            days: self.days,
            limit_mb: self.limit,
            used_bytes: total,
            points,
            warning: if warning.exists() {
                String::from_utf8_lossy(&read(&warning, 8192)?).into_owned()
            } else {
                String::new()
            },
        })
    }
    fn extract(&self, id: &str, inside: bool) -> Result<PathBuf> {
        let item = self.find(id)?;
        let project = Path::new(&self.project);
        let parent = if inside {
            project
        } else {
            project.parent().ok_or(BAD)?
        };
        let dest = parent.join(format!(
            "huddlemux-history-{}-{:016x}",
            item.point.at,
            hash(SystemTime::now())
        ));
        let b = read(&item.path, MAX_POINT)?;
        let builder = &mut fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dest).map_err(error)?;
        let restore = || -> Result<()> {
            for row in std::str::from_utf8(&b).map_err(|_| BAD)?.lines().skip(1) {
                let mut parts = row.splitn(4, '\t');
                let oid = parts.next().filter(|s| valid_oid(s)).ok_or(BAD)?;
                let flag = parts.next().ok_or(BAD)?;
                if flag == "before" {
                    continue;
                }
                let exec = flag == "x";
                let size = parts
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .ok_or(BAD)?;
                let name = parts.next().filter(|s| safe(s)).ok_or(BAD)?;
                let path = dest.join(name);
                system::private(path.parent().ok_or(BAD)?).map_err(error)?;
                let data = read(&self.object(oid), MAX_BLOB)?;
                let mut out = fs::File::create_new(path).map_err(error)?;
                if size > data.len()
                    && size - data.len() == data.iter().filter(|&&c| c == b'\n').count()
                {
                    for line in data.split_inclusive(|c| *c == b'\n') {
                        if let Some(body) = line.strip_suffix(b"\n") {
                            out.write_all(body)
                                .and_then(|()| out.write_all(b"\r\n"))
                                .map_err(error)?;
                        } else {
                            out.write_all(line).map_err(error)?;
                        }
                    }
                } else {
                    out.write_all(&data).map_err(error)?;
                }
                #[cfg(unix)]
                if exec {
                    use std::os::unix::fs::PermissionsExt;
                    out.set_permissions(fs::Permissions::from_mode(0o700))
                        .map_err(error)?;
                }
                #[cfg(not(unix))]
                let _ = exec;
            }
            Ok(())
        };
        if let Err(e) = restore() {
            let _ = fs::remove_dir_all(&dest);
            return Err(e);
        }
        Ok(dest)
    }
}
fn open(dir: &Path) -> Result<Archive> {
    Archive::open(&system::own()?, dir)
}
/// Reclaim expired entries even if recording was turned off. A host with
/// no archive does no work and never creates a history directory here.
pub fn maintain() {
    let _ = std::thread::Builder::new()
        .name("history-cleanup".into())
        .spawn(|| {
            let Ok(base) = system::own() else { return };
            let root = base.join("history-v1");
            if !root.is_dir() || root.is_symlink() {
                return;
            }
            let marker = root.join("sweep");
            let due = || {
                marker
                    .symlink_metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_none_or(|d| d.as_secs() >= 3600)
            };
            if due()
                && let Ok(a) = Archive::open(&base, &base)
                && due()
                && a.prune(None).is_ok()
            {
                let _ = system::atomic(&marker, b"");
            }
        });
}

pub fn status(dir: &Path) -> Result<Status> {
    open(dir)?.prune(None)
}
/// Lightweight check for a prospective capture. Never creates an archive.
pub fn enabled(dir: &Path) -> Result<bool> {
    let root = system::own()?.join("history-v1");
    if !root.exists() {
        return Ok(false);
    }
    let project = dir.canonicalize().map_err(error)?;
    let project = project.to_str().ok_or(BAD)?;
    let path = root.join(format!("{:016x}-enabled", hash(project)));
    Ok(path.exists() && read(&path, 32768)? == project.as_bytes())
}
/// A project grant can toggle recording, but cannot lower the host's retention limits.
pub fn recording(dir: &Path, enabled: bool) -> Result<()> {
    let a = open(dir)?;
    system::atomic(
        &a.pref("enabled"),
        if enabled { a.project.as_bytes() } else { b"" },
    )
    .map_err(error)
}
pub fn configure(dir: &Path, enabled: bool, days: u16, limit_mb: u64) -> Result<()> {
    settings(days, limit_mb)?;
    let mut a = open(dir)?;
    if limit_mb < a.limit {
        let mut seen = HashSet::new();
        let mut total = 0;
        for m in a.manifests()?.into_iter().filter(|m| m.point.pinned) {
            total += m.size;
            for id in m.ids.difference(&seen) {
                total += a.object(id).symlink_metadata().map_err(error)?.len();
            }
            seen.extend(m.ids);
        }
        if total > limit_mb * MIB {
            return Err(FULL.into());
        }
    }
    system::atomic(
        &a.pref("enabled"),
        if enabled { a.project.as_bytes() } else { b"" },
    )
    .map_err(error)?;
    system::atomic(
        &a.root.join("limits"),
        format!("{days} {limit_mb}").as_bytes(),
    )
    .map_err(error)?;
    a.days = days;
    a.limit = limit_mb;
    a.prune(None).map(drop)
}
pub fn clear(dir: &Path) -> Result<()> {
    let a = open(dir)?;
    for m in a.manifests()? {
        if !m.point.pinned && m.point.id.starts_with(&a.prefix) {
            fs::remove_file(m.path).map_err(error)?;
        }
    }
    let warning = a.pref("warning");
    if warning.exists() {
        fs::remove_file(warning).map_err(error)?;
    }
    a.prune(None).map(drop)
}
pub fn pin(dir: &Path, id: &str, pinned: bool) -> Result<()> {
    let a = open(dir)?;
    let m = a.find(id)?;
    if m.point.pinned != pinned {
        fs::rename(
            &m.path,
            m.path.with_extension(if pinned { "pin" } else { "point" }),
        )
        .map_err(error)?;
    }
    a.prune(None).map(drop)
}
pub fn extract(dir: &Path, id: &str) -> Result<PathBuf> {
    open(dir)?.extract(id, false)
}
pub fn extract_inside(dir: &Path, id: &str) -> Result<PathBuf> {
    open(dir)?.extract(id, true)
}

impl Store {
    /// Called after a changed turn, on the same machine as the snapshot.
    pub fn archive_turn(
        &self,
        dir: &Path,
        before: &Snapshot,
        after: &Snapshot,
        changed: usize,
    ) -> Result<()> {
        if changed == 0 || !enabled(dir)? {
            return Ok(());
        }
        let a = open(dir)?;
        if !a.enabled()? {
            return Ok(());
        }
        if let Err(message) = a.record(self, before, after, changed) {
            // Recover unreferenced objects after an interrupted or over-sized batch.
            let _ = a.prune(None);
            let _ = system::atomic(
                &a.pref("warning"),
                message.chars().take(1024).collect::<String>().as_bytes(),
            );
            return Err(message);
        }
        Ok(())
    }
}

impl Archive {
    fn record(
        &self,
        store: &Store,
        before: &Snapshot,
        after: &Snapshot,
        changed: usize,
    ) -> Result<()> {
        let (old, new) = store.0.pair(before, after)?;
        let source = new
            .site
            .root
            .join(std::str::from_utf8(&new.site.prefix).map_err(|_| BAD)?);
        if source.canonicalize().map_err(error)? != Path::new(&self.project)
            || self
                .root
                .canonicalize()
                .map_err(error)?
                .starts_with(&self.project)
        {
            return Err(BAD.into());
        }
        let entries = compare::entries(new)?;
        let start = compare::entries(old)?;
        let mut previous = Vec::new();
        let mut missing = BTreeMap::new();
        let mut rows = Vec::new();
        let count = entries.len();
        let mut size = 0u64;
        for (path, file) in entries {
            if !matches!(file.mode, 0o100644 | 0o100755)
                || u64::from(file.size) > MAX_BLOB
                || new.opaque.contains_key(&path)
            {
                continue;
            }
            let Ok(name) = String::from_utf8(path) else {
                continue;
            };
            if !safe(&name) {
                continue;
            }
            let oid = file.id.to_string();
            if !self.object(&oid).exists() {
                missing.insert(oid.clone(), u64::from(file.size));
            }
            size += u64::from(file.size);
            if size > self.limit * MIB {
                return Err(FULL.into());
            }
            let mode = if file.mode & 0o111 != 0 { "x" } else { "-" };
            if let Some(prior) = start.get(name.as_bytes())
                && !old.opaque.contains_key(name.as_bytes())
                && file.mode == prior.mode
                && prior.id != file.id
                && u64::from(prior.size.max(file.size)) <= MIB
            {
                let was = prior.id.to_string();
                if !self.object(&was).exists() {
                    missing.insert(was.clone(), u64::from(prior.size));
                }
                previous.push((was, name.clone(), "before", prior.size));
            }
            rows.push((oid, name, mode, file.size));
        }
        let mut batch = Vec::new();
        let mut size = 0;
        let until = Instant::now() + compare::TIME;
        // Read the immutable Git objects, never the current working files.
        let fetch = |ids: &[String]| -> Result<()> {
            if ids.is_empty() {
                return Ok(());
            }
            let mut cmd = store.0.reading(old, new);
            cmd.args(["cat-file", "--batch"]);
            let args = ids.join("\n") + "\n";
            let output =
                run::run(cmd, args.into_bytes(), MAX_BLOB * 2, until).map_err(|e| e.text())?;
            let mut rest = &output[..];
            for oid in ids {
                let end = rest.iter().position(|b| *b == b'\n').ok_or(BAD)?;
                let head = std::str::from_utf8(&rest[..end]).map_err(|_| BAD)?;
                rest = &rest[end + 1..];
                if head.ends_with(" missing") {
                    continue;
                }
                let len = head
                    .strip_prefix(&format!("{oid} blob "))
                    .and_then(|n| n.parse::<usize>().ok())
                    .ok_or(BAD)?;
                if len as u64 > MAX_BLOB || rest.get(len) != Some(&b'\n') {
                    return Err(BAD.into());
                }
                let data = &rest[..len];
                rest = &rest[len + 1..];
                if std::str::from_utf8(data).is_ok_and(|s| !secrets::scan(s).is_empty()) {
                    continue;
                }
                system::atomic(&self.object(oid), data).map_err(error)?;
            }
            Ok(())
        };
        for (id, len) in missing {
            if size + len > MAX_BLOB || batch.len() >= 1024 {
                fetch(&batch)?;
                batch.clear();
                size = 0;
            }
            size += len;
            batch.push(id);
        }
        fetch(&batch)?;
        rows.retain(|(id, ..)| {
            self.object(id)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
        });
        let omitted = count - rows.len();
        let available: HashSet<_> = rows.iter().map(|r| r.1.as_str()).collect();
        previous.retain(|r| {
            available.contains(r.1.as_str())
                && self
                    .object(&r.0)
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file())
        });
        rows.extend(previous);
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|_| BAD)?
            .as_nanos();
        let id = format!("{}{:016x}", self.prefix, nanos);
        if self.root.join(format!("{id}.point")).exists()
            || self.root.join(format!("{id}.pin")).exists()
        {
            return Err(BAD.into());
        }
        let at = time::now();
        let mut data = format!(
            r#"{{"project":{},"at":{at},"changed":{changed},"omitted":{omitted}}}"#,
            quote(&self.project)
        );
        for (oid, name, mode, len) in rows {
            data.push_str(&format!("\n{oid}\t{mode}\t{len}\t{name}"));
            if data.len() as u64 > MAX_POINT {
                return Err(FULL.into());
            }
        }
        system::atomic(&self.root.join(format!("{id}.point")), data.as_bytes()).map_err(error)?;
        if !self.prune(Some(&id))?.points.iter().any(|p| p.id == id) {
            return Err(FULL.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_rejects_paths_secrets_and_build_artifacts() {
        for name in [
            "../config",
            ".GiT/config",
            "/etc/passwd",
            "a//name",
            "a\\..\\repo",
            "C:/file",
            "api/.env.local",
            "key.pem",
            "target/app",
            "node_modules/secret",
        ] {
            assert!(!safe(name), "{name}");
        }
        assert!(safe("klasör/çalışma alanı.rs"));
    }

    #[test]
    fn inverse_after_restart_checks_preview_and_preserves_later_edits() {
        let root = std::env::temp_dir().join(format!("inverse-{:016x}", hash(SystemTime::now())));
        let dir = root.join("repo");
        fs::create_dir_all(&dir).unwrap();
        assert!(
            crate::git::command(&dir)
                .args(["init", "--quiet", "--template="])
                .status()
                .unwrap()
                .success()
        );
        let a = Archive::open(&root, &dir).unwrap();
        let file = dir.join("file");
        fs::write(&file, "old\n2\n3\n4\n5\n6\n").unwrap();
        let store = Store::open(&root.join("turns")).unwrap();
        let before = store.take(&dir).unwrap().unwrap();
        fs::write(&file, "new\n2\n3\n4\n5\n6\n").unwrap();
        let after = store.take(&dir).unwrap().unwrap();
        a.record(&store, &before, &after, 1).unwrap();
        drop((before, after, store, a));
        let a = Archive::open(&root, &dir).unwrap();
        let id = a.prune(None).unwrap().points.pop().unwrap().id;
        let (key, _) = a.invert(&id, "file", "").unwrap();
        fs::write(&file, "new\n2\n3\n4\n5\nother\n").unwrap();
        assert!(a.invert(&id, "file", &key).is_err());
        let (key, _) = a.invert(&id, "file", "").unwrap();
        a.invert(&id, "file", &key).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "old\n2\n3\n4\n5\nother\n"
        );
        fs::write(&file, "conflict\n2\n3\n4\n5\nother\n").unwrap();
        assert!(a.invert(&id, "file", "").is_err());
        assert!(fs::read_to_string(&file).unwrap().starts_with("conflict"));
        drop(a);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn snapshots_are_opt_in_bounded_and_independent_of_the_living_store() {
        let root = std::env::temp_dir().join(format!("history-{:016x}", hash(SystemTime::now())));
        let dir = root.join("repo");
        fs::create_dir_all(dir.join(".git")).unwrap();
        let mut init = super::super::super::command(&dir);
        assert!(
            init.args(["init", "--quiet", "--template="])
                .status()
                .unwrap()
                .success()
        );
        let mut a = Archive::open(&root, &dir).unwrap();
        assert!(!a.enabled().unwrap());
        system::atomic(&a.pref("enabled"), a.project.as_bytes()).unwrap();
        assert!(a.enabled().unwrap());
        let store = Store::open(&root.join("turns")).unwrap();
        let before = store.take(&dir).unwrap().unwrap();
        fs::write(dir.join("file"), "first\n").unwrap();
        fs::write(dir.join("duplicate"), "first\n").unwrap();
        fs::write(dir.join(".env"), "not saved\n").unwrap();
        let after = store.take(&dir).unwrap().unwrap();
        a.record(&store, &before, &after, 3).unwrap();
        drop(store);
        assert_eq!(fs::read_dir(a.root.join("objects")).unwrap().count(), 1);
        fs::write(dir.join("file"), "later\n").unwrap();
        let item = a.prune(None).unwrap().points.pop().unwrap();
        assert_eq!(item.omitted, 1);
        let dest = a.extract(&item.id, false).unwrap();
        assert_eq!(fs::read_to_string(dest.join("file")).unwrap(), "first\n");
        assert!(!dest.join(".env").exists());
        assert_eq!(fs::read_to_string(dir.join("file")).unwrap(), "later\n");
        let m = a.find(&item.id).unwrap();
        fs::rename(&m.path, m.path.with_extension("pin")).unwrap();
        a.limit = 0;
        assert_eq!(a.prune(None).unwrap().points.len(), 1);
        fs::rename(m.path.with_extension("pin"), m.path).unwrap();
        assert!(a.prune(None).unwrap().points.is_empty());
        assert_eq!(fs::read_dir(a.root.join("objects")).unwrap().count(), 0);
        drop(a);
        fs::remove_dir_all(root).unwrap();
    }
}
