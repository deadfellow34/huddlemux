//! Only API chats live here. Subscription histories stay in their provider directories.
use crate::{
    json::{self, quote},
    model::{Call, Log, Provider, Tokens, safe_id, title},
    parse, time,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub struct Journal {
    // Windows must close both data handles before replacing the journal. A
    // separate OS lock retains writer exclusion throughout that short interval.
    file: Option<File>,
    #[cfg(windows)]
    _writer: crate::system::Lock,
    path: PathBuf,
    len: u64,
    partial: Option<u64>,
    cwd: Option<PathBuf>,
    pub provider: Provider,
    pub effort: Option<String>,
    pub history: Vec<(String, String)>,
}

struct RecordState {
    provider: Provider,
    cwd: PathBuf,
    partial: Option<u64>,
}

pub const HELD: &str = "Bu API konuşması başka bir Huddlemux penceresinde açık.";
// Read from the locked handle when resuming. Only tolerate an unfinished
// final JSON object following at least one complete, validated turn.
fn pairs(
    file: &File,
    mut visit: impl FnMut(&json::Value<'_>, Provider),
) -> io::Result<RecordState> {
    let mut invalid = false;
    let mut state: Option<RecordState> = None;
    let skipped = parse::lines_from(file, |pos, line| {
        let Some(v) = json::parse(line) else {
            if let Some(prev) = &mut state
                && !line.ends_with(b"\n")
                && line.trim_ascii_start().starts_with(b"{")
                && !line.trim_ascii_end().ends_with(b"}")
            {
                prev.partial = Some(pos - 1);
            } else {
                invalid = true
            }
            return;
        };
        let Ok(provider) = Provider::parse(v["provider"].text()) else {
            invalid = true;
            return;
        };
        if matches!(provider, Provider::Acp(_)) {
            invalid = true;
            return;
        }
        let cwd = Path::new(v["cwd"].text());
        if !cwd.is_absolute()
            || v["model"].text().is_empty()
            || v["user"].text().is_empty()
            || v["assistant"].text().is_empty()
        {
            invalid = true;
            return;
        }
        let current = state.get_or_insert_with(|| RecordState {
            provider,
            cwd: cwd.into(),
            partial: None,
        });
        if current.provider != provider || current.cwd != cwd {
            invalid = true;
            return;
        }
        visit(&v, provider)
    })?;
    if invalid || skipped > 0 {
        return Err(io::Error::other("API konuşma kaydı eksik veya bozuk."));
    }
    state.ok_or_else(|| io::Error::other("API kaydı bulunamadı."))
}

fn options() -> OpenOptions {
    let mut opts = OpenOptions::new();
    opts.read(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts
}
pub fn index(path: &Path, preview: bool) -> io::Result<Log> {
    let mut log = None;
    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| safe_id(s))
        .ok_or_else(|| io::Error::other("Geçersiz kimlik"))?;
    let state = pairs(&File::open(path)?, |row, p| {
        let log = log.get_or_insert_with(|| {
            let mut l = Log::empty(p);
            l.connection = crate::connection::Connection::resolve(p, Some(true))
                .expect("validated API provider");
            l.source = crate::connection::Source::File(path.into());
            l.id = id.into();
            l.cwd = row["cwd"].text().into();
            l.title = title(row["user"].text());
            l
        });
        log.model = title(row["model"].text());
        log.last = row["at"].number().unwrap_or(0);
        // Totals in our own journal have already been normalized to include cache reads.
        if (!preview || log.calls.is_empty())
            && let Some(tokens) = Tokens::read(&row["tokens"], Provider::Codex)
        {
            log.calls.push(Call {
                model: log.model.clone(),
                key: None,
                at: log.last,
                tokens,
            });
        }
    })?;
    let mut log = log.ok_or_else(|| io::Error::other("API kaydı bulunamadı."))?;
    log.skipped = usize::from(state.partial.is_some());
    Ok(log)
}

impl Journal {
    pub fn open(base: &Path, id: Option<&str>, provider: Provider) -> Result<Self, String> {
        crate::connection::Connection::resolve(provider, Some(true))?;
        let dir = base.join("sessions");
        let ioerr = |e: io::Error| format!("Huddlemux oturumu açılamadı. {e}");
        let mut dirs = fs::DirBuilder::new();
        dirs.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dirs.mode(0o700);
        }
        dirs.create(&dir).map_err(ioerr)?;
        let mut opts = options();
        let path = if let Some(id) = id {
            if !safe_id(id) {
                return Err("Geçersiz oturum kimliği.".into());
            }
            let p = dir.join(format!("{id}.jsonl"));
            if !p.symlink_metadata().map_err(ioerr)?.is_file() {
                return Err("Normal API kayıt dosyası gerekli.".into());
            }
            p
        } else {
            opts.create_new(true);
            let unique = crate::cache::hash((std::time::SystemTime::now(), std::process::id()));
            dir.join(format!("o{unique:016x}.jsonl"))
        };
        #[cfg(windows)]
        let writer = {
            let locks = base.join("locks");
            crate::system::private(&locks).map_err(ioerr)?;
            let key = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("Geçersiz kayıt adı.")?;
            crate::system::lock(&locks.join(format!("api-{key}.lock")), false)?
        };
        let file = opts.open(&path).map_err(ioerr)?;
        #[cfg(not(windows))]
        file.try_lock().map_err(|_| HELD)?;
        let read = || {
            let len = file.metadata().map_err(ioerr)?.len();
            let (mut partial, mut cwd) = (None, None);
            let mut history = Vec::new();
            if id.is_some() {
                let saved = pairs(&file, |row, _| {
                    if history.len() >= 32 {
                        history.remove(0);
                    }
                    history.push((
                        row["user"].text().to_owned(),
                        row["assistant"].text().to_owned(),
                    ))
                })
                .map_err(ioerr)?;
                partial = saved.partial;
                cwd = Some(saved.cwd);
                if saved.provider != provider {
                    return Err("API bağlantısı konuşma kaydıyla eşleşmiyor.".to_owned());
                }
            }
            Ok((len, partial, cwd, history))
        };
        let read = read();
        #[cfg(not(windows))]
        if read.is_err() {
            // As in `Drop`.
            let _ = file.unlock();
        }
        let (len, partial, cwd, history) = read?;
        Ok(Self {
            len,
            partial,
            cwd,
            file: Some(file),
            #[cfg(windows)]
            _writer: writer,
            path,
            provider,
            history,
            effort: None,
        })
    }

    pub fn id(&self) -> &str {
        self.path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
    }

    pub fn verify(&self, cwd: &Path) -> Result<(), String> {
        if self.cwd.as_deref().is_some_and(|bound| bound != cwd) {
            return Err("API konuşmasının proje dizini değişmiş. Konuşmayı tekrar aç.".into());
        }
        let changed = "API kaydı değişmiş. Konuşmayı tekrar aç.";
        let data = self
            .file
            .as_ref()
            .ok_or(changed)?
            .metadata()
            .map_err(|_| changed)?;
        let path = self.path.symlink_metadata().map_err(|_| changed)?;
        if data.len() != self.len || !path.is_file() {
            return Err(changed.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if data.dev() != path.dev() || data.ino() != path.ino() {
                return Err(changed.into());
            }
        }
        Ok(())
    }

    fn append_line(&mut self, record: &[u8]) -> io::Result<()> {
        if let Some(good) = self.partial {
            // Keep the interrupted inode reachable. Publish only a synced replacement.
            // Unix holds both inode locks. Windows holds the session's writer lock.
            let nonce = crate::cache::hash((std::time::SystemTime::now(), std::process::id()));
            let temp = self.path.with_extension(format!("{nonce:016x}.repair"));
            let backup = self
                .path
                .with_extension(format!("{nonce:016x}.interrupted"));
            let mut next = options().create_new(true).open(&temp)?;
            let result = (|| -> io::Result<File> {
                #[cfg(not(windows))]
                next.try_lock()?;
                let source = self
                    .file
                    .as_mut()
                    .ok_or_else(|| io::Error::other("Kaydı tekrar aç."))?;
                source.rewind()?;
                if io::copy(&mut Read::by_ref(source).take(good), &mut next)? != good {
                    return Err(io::Error::other("Kayıt boyutu değişti."));
                }
                next.write_all(record)?;
                next.sync_all()?;
                #[cfg(windows)]
                drop(next);
                fs::hard_link(&self.path, &backup)?;
                #[cfg(windows)]
                drop(self.file.take());
                fs::rename(&temp, &self.path)?;
                #[cfg(windows)]
                let next = options().open(&self.path)?;
                Ok(next)
            })();
            self.file = Some(result.inspect_err(|_| {
                let _ = fs::remove_file(&temp);
            })?);
            self.partial = None;
        } else {
            let file = self
                .file
                .as_mut()
                .ok_or_else(|| io::Error::other("Kaydı tekrar aç."))?;
            if self.len > 0 {
                let mut last = [0];
                file.seek(SeekFrom::End(-1))?;
                file.read_exact(&mut last)?;
                if last[0] != b'\n' {
                    file.write_all(b"\n")?
                }
            }
            file.write_all(record)?;
            file.sync_data()?;
        }
        self.len = self
            .file
            .as_ref()
            .ok_or_else(|| io::Error::other("Kaydı tekrar aç."))?
            .metadata()?
            .len();
        Ok(())
    }
    pub fn save(
        &mut self,
        cwd: &Path,
        model: &str,
        user: &str,
        answer: &str,
        tokens: Option<Tokens>,
    ) -> Result<(), String> {
        let t=tokens.map_or_else(||"null".into(),|t|format!(
            r#"{{"input_tokens":{},"output_tokens":{},"cached_input_tokens":{},"cache_write_input_tokens":{},"total_tokens":{}}}"#,
            t.input,t.output,t.read,t.write,t.total
        ));
        let effort = quote(self.effort.as_deref().unwrap_or("auto"));
        let line = format!(
            r#"{{"at":{},"provider":"{}","cwd":{},"model":{},"effort":{effort},"user":{},"assistant":{},"tokens":{t}}}"#,
            time::now(),
            self.provider.bin(),
            quote(&cwd.to_string_lossy()),
            quote(model),
            quote(user),
            quote(answer)
        );
        if line.len() >= 16 * 1024 * 1024 {
            return Err("Yanıt kayda sığmadı.".into());
        }
        self.verify(cwd)?;
        self.append_line(format!("{line}\n").as_bytes())
            .map_err(|e| format!("Yanıt kaydedilemedi. {e}"))?;
        self.cwd.get_or_insert_with(|| cwd.into());
        if self.history.len() >= 32 {
            self.history.remove(0);
        }
        self.history.push((user.to_owned(), answer.to_owned()));
        Ok(())
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        if self.len == 0 && self.verify(Path::new("")).is_ok() {
            let _ = fs::remove_file(&self.path);
        }
        // A concurrently spawning process can briefly inherit the descriptor
        // before exec. Release our advisory lock while we still own the handle.
        #[cfg(not(windows))]
        if let Some(file) = &self.file {
            let _ = file.unlock();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn partial_turn_is_backed_up_only_on_success_and_new_inode_remains_locked() {
        let root = std::env::temp_dir().join(format!(
            "ortak-recovery-{}",
            crate::cache::hash(std::time::SystemTime::now())
        ));
        let cwd = root.as_path();
        let mut log = Journal::open(&root, None, Provider::Codex).unwrap();
        let id = log.id().to_owned();
        let path = log.path.clone();
        log.save(cwd, "one", "ilk", "yanıt", None).unwrap();
        drop(log);
        let whole = fs::read(&path).unwrap();
        let mut partial = whole.clone();
        partial.extend_from_slice(b"{\"user\":\"unfinished\xe2");
        fs::write(&path, &partial).unwrap();
        let open = || Journal::open(&root, Some(&id), Provider::Codex);
        let mut log = open().unwrap();
        assert_eq!(log.history.len(), 1);
        assert!(
            log.save(Path::new("/other"), "two", "x", "y", None)
                .is_err()
        );
        drop(log);
        assert_eq!(fs::read(&path).unwrap(), partial);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let mut log = open().unwrap();
        log.save(cwd, "two", "ikinci", "devam", None).unwrap();
        assert!(open().is_err());
        assert_eq!(index(&path, false).unwrap().title, "ilk");
        let backup = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .find(|p| p.extension().is_some_and(|ext| ext == "interrupted"))
            .unwrap();
        assert_eq!(fs::read(&backup).unwrap(), partial);
        drop(log);
        assert!(fs::read(&path).unwrap().starts_with(&whole));
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let mut saved = fs::read(&path).unwrap();
        assert_eq!(saved.pop(), Some(b'\n'));
        fs::write(&path, &saved).unwrap();
        let mut log = open().unwrap();
        assert_eq!(log.history.len(), 2);
        log.save(cwd, "three", "son", "tamam", None).unwrap();
        drop(log);
        assert_eq!(open().unwrap().history.len(), 3);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn transcript_is_private_locked_and_bound_to_one_provider() {
        let root = std::env::temp_dir().join(format!(
            "ortak-log-{}-{}",
            std::process::id(),
            crate::cache::hash(std::time::SystemTime::now())
        ));
        let mut first = Journal::open(&root, None, Provider::Claude).unwrap();
        let path = first.path.clone();
        let id = first.id().to_owned();
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(root.join("sessions"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert!(Journal::open(&root, Some(&id), Provider::Claude).is_err());
        let usage = Tokens {
            input: 18,
            read: 3,
            write: 1,
            output: 4,
            total: 22,
            hour: 0,
        };
        first
            .save(&root, "model", "Soru\n1", "Cevap \"1\"", Some(usage))
            .unwrap();
        drop(first);
        assert!(Journal::open(&root, Some(&id), Provider::Codex).is_err());
        let mut second = Journal::open(&root, Some(&id), Provider::Claude).unwrap();
        assert_eq!(second.history, [("Soru\n1".into(), "Cevap \"1\"".into())]);
        second
            .save(&root, "model", "Soru 2", "Cevap 2", None)
            .unwrap();
        drop(second);
        let log = index(&path, false).unwrap();
        assert_eq!(log.calls[0].tokens, usage);
        assert_eq!(log.calls.len(), 1);
        assert_eq!(log.connection.provider(), Provider::Claude);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replacen("claude", "codex", 1)).unwrap();
        assert!(index(&path, false).is_err());
        assert!(Journal::open(&root, Some(&id), Provider::Codex).is_err());
        let empty = Journal::open(&root, None, Provider::Claude).unwrap();
        let unused = empty.path.clone();
        drop(empty);
        assert!(!unused.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_transcript_that_was_refused_is_free_at_once_while_programs_start() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let root = std::env::temp_dir().join(format!("ortak-journal-race-{}", std::process::id()));
        let mut first = Journal::open(&root, None, Provider::Claude).unwrap();
        let id = first.id().to_owned();
        first.save(&root, "m", "Soru", "Cevap", None).unwrap();
        drop(first);
        let stop = AtomicBool::new(false);
        let mut lost = 0;
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        let _ = std::process::Command::new("true").status();
                    }
                });
            }
            for _ in 0..200 {
                assert!(Journal::open(&root, Some(&id), Provider::Codex).is_err());
                lost += usize::from(Journal::open(&root, Some(&id), Provider::Claude).is_err());
            }
            stop.store(true, Ordering::Relaxed);
        });
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(lost, 0);
    }
}
