//! Compressed, size-bounded local disk cache for instant startup and SSH chat re-opening:
//! 1. Cached SSH chat lists per remote host (0 ms sidebar on launch, revalidated on connect).
//! 2. Last-page story cache per SSH chat (LRU, capped at 50 chats and 25 MB total on disk)
//!    paired with stamp revalidation. Tool steps and queued messages stay off this cache.
//!
//! Files live under `~/.huddlemux/cache/` with private permissions, may include chat text,
//! and can be cleared in one click from Settings → About.
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use huddlemux_core::{
    cache::hash,
    files::{Files, pack},
    system,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

/// Maximum number of cached chat story files kept on disk.
const MAX_STORIES: usize = 50;
/// Maximum total disk footprint of cached chat stories (25 MiB).
const MAX_STORY_BYTES: u64 = 25 * 1024 * 1024;
/// Maximum uncompressed JSON size accepted for any single cache entry (4 MiB).
const MAX_ENTRY_BYTES: u64 = 4 * 1024 * 1024;

// A clear waits for active writes and invalidates queued ones.
static CLEAR: std::sync::RwLock<()> = std::sync::RwLock::new(());
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn background_save(write: impl FnOnce() + Send + 'static) {
    use std::sync::atomic::Ordering;
    let submitted = GENERATION.load(Ordering::Acquire);
    std::thread::spawn(move || {
        let Ok(_guard) = CLEAR.read() else { return };
        if submitted == GENERATION.load(Ordering::Acquire) {
            write()
        }
    });
}
static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub(crate) fn revision() -> u64 {
    REVISION.load(std::sync::atomic::Ordering::Relaxed)
}
fn changed() {
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
fn root() -> Option<PathBuf> {
    if cfg!(test) || !crate::platform::keeps() {
        return None;
    }
    Some(system::own().ok()?.join("cache"))
}

/// Bound the original JSON even when it compresses to a few bytes. Buffer
/// the many small writes from serde, never the whole uncompressed response.
struct Limited<W> {
    writer: W,
    remaining: u64,
}
impl<W: Write> Write for Limited<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let written = self.writer.write(bytes)?;
        self.remaining -= written as u64;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

fn deflate_write(path: &Path, payload: &Value) -> Result<bool, String> {
    let enc = DeflateEncoder::new(Vec::new(), Compression::fast());
    let mut limit = Limited {
        writer: BufWriter::new(enc),
        remaining: MAX_ENTRY_BYTES,
    };
    if let Err(e) = serde_json::to_writer(&mut limit, payload) {
        if e.io_error_kind() == Some(io::ErrorKind::FileTooLarge) {
            return Ok(false);
        }
        return Err(e.to_string());
    }
    let enc = limit.writer.into_inner().map_err(|e| e.to_string())?;
    let packed = enc.finish().map_err(|e| e.to_string())?;
    if packed.len() as u64 > MAX_ENTRY_BYTES {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        system::private(parent).map_err(|e| e.to_string())?;
    }
    system::atomic(path, &packed).map_err(|e| e.to_string())?;
    changed();
    Ok(true)
}

fn inflate_read(path: &Path) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ENTRY_BYTES {
        return None;
    }
    let dec = DeflateDecoder::new(file.take(MAX_ENTRY_BYTES));
    let mut out = Vec::new();
    dec.take(MAX_ENTRY_BYTES + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= MAX_ENTRY_BYTES).then_some(out)
}

fn chats_path(base: &Path, host_id: &str) -> PathBuf {
    base.join(format!("ssh-chats-{:016x}.z", hash(host_id)))
}

fn story_path(base: &Path, space: &str, bin: &str, session: &str, steps: &str) -> PathBuf {
    let key = hash((space, bin, session, steps));
    base.join("stories").join(format!("{key:016x}.z"))
}

/// Each host serializes only its own writes. The UI never acquires this lock.
#[derive(Default)]
pub(crate) struct ChatCache(Arc<Mutex<ChatWriter>>);

impl ChatCache {
    pub(crate) fn save(&self, host_id: String, sequence: u64, payload: Value) {
        let Some(base) = root() else { return };
        let writer = self.0.clone();
        background_save(move || {
            if let Ok(mut writer) = writer.lock() {
                let _ = writer.save_at(&chats_path(&base, &host_id), sequence, &payload);
            }
        });
    }
}

#[derive(Default)]
struct ChatWriter {
    latest: u64,
    saved: Option<(u64, SystemTime, u64)>,
}

impl ChatWriter {
    /// Skip an identical response only while the successful write is still on disk.
    /// Clearing the cache or a failed write must allow the next poll to repopulate it.
    fn save_at(&mut self, path: &Path, sequence: u64, payload: &Value) -> Result<bool, String> {
        if sequence < self.latest {
            return Ok(false);
        }
        self.latest = sequence;
        let fingerprint = hash(payload);
        let stamp = || {
            let meta = fs::metadata(path).ok()?;
            Some((fingerprint, meta.modified().ok()?, meta.len()))
        };
        if self.saved.is_some_and(|old| old.0 == fingerprint) && self.saved == stamp() {
            return Ok(false);
        }
        if !deflate_write(path, payload)? {
            return Ok(false);
        }
        self.saved = stamp();
        Ok(true)
    }
}

/// Lists of files of projects on other computers.
const MAX_LISTS: usize = 30;

fn files_path(base: &Path, space: &str) -> PathBuf {
    base.join("files")
        .join(format!("{:016x}.z", hash(("files", space))))
}
/// Keeps the names of the files of a project on another computer, with the stamp that it
/// knows them by.
pub(crate) fn save_files(space: String, (stamp, files): (String, Arc<Files>)) {
    let Some(base) = root() else { return };
    background_save(move || {
        let _ = save_files_at(&base, &space, &stamp, &files);
    });
}
fn save_files_at(base: &Path, space: &str, stamp: &str, files: &Files) -> Result<(), String> {
    let all = pack::pack(files.paths.iter().map(String::as_str));
    let list = json!({"space":space, "stamp":stamp, "some":files.truncated, "all":all});
    if deflate_write(&files_path(base, space), &list)? {
        prune_stories(&base.join("files"), MAX_LISTS, MAX_STORY_BYTES);
    }
    Ok(())
}
pub(crate) fn load_files(space: &str) -> Option<(String, Arc<Files>)> {
    load_files_at(&root()?, space)
}
fn load_files_at(base: &Path, space: &str) -> Option<(String, Arc<Files>)> {
    let raw = inflate_read(&files_path(base, space))?;
    let list: Value = serde_json::from_slice(&raw).ok()?;
    let word = |key: &str| list[key].as_str();
    let paths = pack::unpack(word("all").filter(|_| word("space") == Some(space))?)?;
    let truncated = list["some"] == true;
    let files = Arc::new(Files { paths, truncated });
    Some((word("stamp")?.to_owned(), files))
}

/// Loads the last cached SSH chat-list payload for `host_id`, if present.
pub(crate) fn load_ssh_chats(host_id: &str) -> Option<Value> {
    let base = root()?;
    load_ssh_chats_at(&base, host_id)
}

fn load_ssh_chats_at(base: &Path, host_id: &str) -> Option<Value> {
    let raw = inflate_read(&chats_path(base, host_id))?;
    serde_json::from_slice(&raw).ok()
}

/// Persists a single chat's latest page + remote `stamp` in the background, enforcing LRU limits.
pub(crate) fn save_story(
    space: String,
    bin: String,
    session: String,
    steps: String,
    stamp: String,
    payload: Value,
) {
    let Some(base) = root() else { return };
    background_save(move || {
        let _ = save_story_at(&base, &space, &bin, &session, &steps, &stamp, payload);
    });
}

/// Keep the visible transcript only. A partial transcript must always fetch
/// the full page, even when the remote file stamp has not changed.
fn transcript(mut payload: Value) -> (Value, bool) {
    let Some(page) = payload.as_object_mut() else {
        return (Value::Null, true);
    };
    let mut partial = false;
    page.retain(|key, value| match key.as_str() {
        "v" | "revision" | "offset" | "now" => value.is_number(),
        "older" => value.is_string(),
        "follow" | "page" => value.is_boolean(),
        "entries" | "messages" => {
            let Some(rows) = value.as_array_mut() else {
                partial = true;
                return false;
            };
            rows.retain_mut(|row| {
                // Keep an explicit stop across launches, without caching tool output.
                if row["stopped"] == true && row["user"] == false && !row["text"].is_string() {
                    let at = row["at"].as_i64();
                    *row = json!({"user":false, "stopped":true, "at":at});
                    return true;
                }
                let Some(fields) = row
                    .as_object_mut()
                    .filter(|m| m.get("text").is_some_and(Value::is_string))
                else {
                    partial = true;
                    return false;
                };
                fields.retain(|field, v| match field.as_str() {
                    "text" => true,
                    "user" => v.is_boolean(),
                    "at" => v.is_null() || v.is_i64(),
                    "pictures" => v.is_u64(),
                    "mark" => v.as_str().is_some_and(huddlemux_core::model::safe_id),
                    _ => false,
                });
                true
            });
            true
        }
        _ => false,
    });
    (payload, partial)
}

fn save_story_at(
    base: &Path,
    space: &str,
    bin: &str,
    session: &str,
    steps: &str,
    stamp: &str,
    payload: Value,
) -> Result<(), String> {
    if stamp.is_empty() || session.is_empty() {
        return Ok(());
    }
    let (page, partial) = transcript(payload);
    let mut envelope = json!({ "stamp": stamp, "partial": partial,
        "saved": huddlemux_core::time::now() });
    // json! serializes expressions into new Values, so move the transcript in separately.
    envelope["v"] = page;
    let path = story_path(base, space, bin, session, steps);
    if deflate_write(&path, &envelope)? {
        prune_stories(&base.join("stories"), MAX_STORIES, MAX_STORY_BYTES);
    }
    Ok(())
}

/// Loads a cached chat's `(stamp, raw_reply_json)` if present.
pub(crate) fn load_story(
    space: &str,
    bin: &str,
    session: &str,
    steps: &str,
) -> Option<(String, Value)> {
    let base = root()?;
    load_story_at(&base, space, bin, session, steps)
}

fn load_story_at(
    base: &Path,
    space: &str,
    bin: &str,
    session: &str,
    steps: &str,
) -> Option<(String, Value)> {
    let path = story_path(base, space, bin, session, steps);
    let raw = inflate_read(&path)?;
    let mut v: Value = serde_json::from_slice(&raw).ok()?;
    let stamp = v["stamp"].as_str()?.to_owned();
    if stamp.is_empty() {
        return None;
    }
    // Ignore older files that included unfiltered tool output and no clock.
    let saved = v["saved"].as_i64()?;
    let mut body = v.get_mut("v")?.take();
    if let Some(now) = body["now"].as_i64() {
        // Clock::of compares the host clock with the local clock at read time.
        let elapsed = huddlemux_core::time::now().saturating_sub(saved);
        body["now"] = json!(now.saturating_add(elapsed));
    }
    let _ = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()));
    Some((
        if v["partial"] == true {
            String::new()
        } else {
            stamp
        },
        body,
    ))
}

fn prune_stories(dir: &Path, max_files: usize, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<(PathBuf, u64, SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let at = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            Some((e.path(), meta.len(), at))
        })
        .collect();
    let mut total: u64 = items.iter().map(|(_, len, _)| *len).sum();
    if items.len() <= max_files && total <= max_bytes {
        return;
    }
    // Oldest modified first.
    items.sort_unstable_by_key(|(_, _, at)| *at);
    let mut count = items.len();
    for (path, len, _) in items {
        if count <= max_files && total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            count = count.saturating_sub(1);
            total = total.saturating_sub(len);
        }
    }
}

fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            total = total.saturating_add(dir_bytes(&entry.path()));
        } else if meta.is_file() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// Total bytes currently used by `~/.huddlemux/cache/`.
pub(crate) fn total_bytes() -> u64 {
    let Some(base) = root() else { return 0 };
    dir_bytes(&base)
}

/// Clears all files in `~/.huddlemux/cache/` and returns the remaining size (0).
pub(crate) fn clear_all() -> u64 {
    let Some(base) = root() else { return 0 };
    let _guard = CLEAR.write().unwrap_or_else(|e| e.into_inner());
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
    let _ = fs::remove_dir_all(&base);
    changed();
    dir_bytes(&base)
}

/// Formats a byte count cleanly ("0 KB", "420 KB", "4,2 MB").
pub(crate) fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 KB".into();
    }
    if bytes < 1024 * 1024 {
        let kb = bytes.div_ceil(1024);
        return format!("{kb} KB");
    }
    let tenths = (bytes * 10).div_ceil(1024 * 1024);
    format!("{},{} MB", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_a_project_over_there_are_known_the_next_time() {
        let dir = tempfile::tempdir().unwrap();
        let files = Files {
            paths: vec!["src/".into(), "src/ödeme.rs".into()],
            truncated: true,
        };
        save_files_at(dir.path(), "ofis#a", "1-2", &files).unwrap();
        let (stamp, found) = load_files_at(dir.path(), "ofis#a").unwrap();
        assert_eq!((&*stamp, &*found), ("1-2", &files));
        assert!(load_files_at(dir.path(), "ofis#b").is_none());
        // Somebody wrote something else there.
        let path = files_path(dir.path(), "ofis#a");
        deflate_write(&path, &json!({"space":"ofis#a","stamp":"1","all":"0 ../a"})).unwrap();
        assert!(load_files_at(dir.path(), "ofis#a").is_none());
    }

    #[test]
    fn the_cache_keeps_only_the_stop_marker_and_its_time() {
        let (page, partial) = transcript(json!({"entries":[
            {"user":true, "text":"devam"},
            {"user":false,"stopped":true,"at":42,"step":{"input":"private"}}
        ]}));
        assert!(!partial);
        assert_eq!(
            page["entries"][1],
            json!({"user":false,"stopped":true,"at":42})
        );
    }

    #[test]
    fn the_transcript_moves_text_and_drops_private_and_nested_values() {
        let page = json!({
            "entries":[{"text":"Açık 🌍", "user":true, "pictures":3, "mark":"turn_7", "sent":["private"]},
                       {"text":"Yanıt", "user":{"key":"private"}, "mark":{"nested":"private"},
                        "at":["private"], "pictures":["private"], "step":{"input":"private"}},
                       {"thought":"private"}],
            "messages":[{"text":"Eski kayıt", "mark":"bad id", "at":null}],
            "queue":{"photo":"private"}, "older":{"nested":"private"}, "follow":true
        });
        let text = page["entries"][0]["text"].as_str().unwrap().as_ptr();
        let (filtered, partial) = transcript(page);
        assert!(partial);
        assert_eq!(
            filtered["entries"][0]["text"].as_str().unwrap().as_ptr(),
            text
        );
        assert_eq!(
            filtered,
            json!({
                "entries":[{"text":"Açık 🌍", "user":true, "pictures":3, "mark":"turn_7"},
                           {"text":"Yanıt"}],
                "messages":[{"text":"Eski kayıt", "at":null}], "follow":true
            })
        );
    }

    #[test]
    fn oversized_json_never_replaces_a_good_cache_file() {
        let path = std::env::temp_dir().join(format!("huddlemux-limit-{}.z", std::process::id()));
        let old = json!({"ok":true});
        assert!(deflate_write(&path, &old).unwrap());
        // The quotes take it over the limit even though deflate would compress it well.
        let huge = Value::String("a".repeat(MAX_ENTRY_BYTES as usize));
        assert!(!deflate_write(&path, &huge).unwrap());
        assert_eq!(
            inflate_read(&path).unwrap(),
            serde_json::to_vec(&old).unwrap()
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn ssh_chats_and_stories_round_trip_with_lru_eviction() {
        let dir = std::env::temp_dir().join(format!("huddlemux-fast-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let chats =
            json!({"projects":[{"id":"p1","dir":"/tmp"}],"rows":[{"title":"Test"}],"more":false});
        let path = chats_path(&dir, "mac@host:22");
        let mut writer = ChatWriter::default();
        assert!(writer.save_at(&path, 1, &chats).unwrap());
        assert!(!writer.save_at(&path, 2, &chats).unwrap());
        fs::remove_file(&path).unwrap();
        assert!(writer.save_at(&path, 3, &chats).unwrap());
        assert_eq!(load_ssh_chats_at(&dir, "mac@host:22"), Some(chats.clone()));
        let changed = json!({"rows":[{"title":"New"}]});
        assert!(writer.save_at(&path, 5, &changed).unwrap());
        assert!(!writer.save_at(&path, 4, &chats).unwrap());
        assert_eq!(load_ssh_chats_at(&dir, "mac@host:22"), Some(changed));

        let body = json!({"entries":[{"user":true,"text":"hi"}],"older":""});
        for i in 0..4 {
            save_story_at(
                &dir,
                "mac#p1",
                "agy",
                &format!("s{i}"),
                "short",
                &format!("100:{i}"),
                body.clone(),
            )
            .unwrap();
        }
        let path = story_path(&dir, "mac#p1", "agy", "s3", "short");
        let old = SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let (stamp, loaded) = load_story_at(&dir, "mac#p1", "agy", "s3", "short").unwrap();
        assert!(fs::metadata(path).unwrap().modified().unwrap() > old);
        assert_eq!(stamp, "100:3");
        assert_eq!(loaded, body);

        let now = huddlemux_core::time::now();
        let page = json!({"v":1,"revision":0,"offset":0, "now":now + 30, "queue":{"text":"not sent"}, "entries":[
            {"user":true,"text":"hi","at":now-300}, {"step":{"input":"secret","patch":"+private"}},
            {"thought":"private"},{"remark":"temporary"}
        ]});
        save_story_at(&dir, "mac#p1", "agy", "detail", "full", "123:4", page).unwrap();
        let path = story_path(&dir, "mac#p1", "agy", "detail", "full");
        let raw = inflate_read(&path).unwrap();
        let mut record: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(
            record["v"]["entries"],
            json!([{"user":true,"text":"hi","at":now-300}])
        );
        assert!(record["v"].get("queue").is_none());
        record["saved"] = json!(now - 3600);
        assert!(deflate_write(&path, &record).unwrap());
        let (stamp, body) = load_story_at(&dir, "mac#p1", "agy", "detail", "full").unwrap();
        assert_eq!(stamp, "");
        assert!(huddlemux_core::remote::Reply::decode(&serde_json::to_vec(&body).unwrap()).is_ok());
        assert!(body["now"].as_i64().unwrap() >= now + 3630);
        assert_eq!(body["entries"][0]["at"], now - 300);

        prune_stories(&dir.join("stories"), 2, MAX_STORY_BYTES);
        let left = fs::read_dir(dir.join("stories")).unwrap().count();
        assert_eq!(left, 2);

        assert_eq!(format_bytes(0), "0 KB");
        assert_eq!(format_bytes(512), "1 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024 + 500_000), "2,5 MB");

        let _ = fs::remove_dir_all(&dir);
    }
}
