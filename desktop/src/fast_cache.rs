//! Compressed, size-bounded local disk cache for instant startup and SSH chat re-opening:
//! 1. Cached SSH chat lists per remote host (0 ms sidebar on launch, revalidated on connect).
//! 2. Last-page story cache per SSH chat (LRU, capped at 50 chats and 25 MB total on disk)
//!    paired with stamp revalidation. Tool steps and queued messages stay off this cache.
//!
//! Files live under `~/.ortak/cache/` with private permissions, may include chat text,
//! and can be cleared in one click from Settings → About.
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use huddlemux_core::{cache::hash, system};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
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

fn root() -> Option<PathBuf> {
    if cfg!(test) || !crate::platform::keeps() {
        return None;
    }
    Some(system::own().ok()?.join("cache"))
}

fn deflate_write(path: &Path, payload: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        system::private(parent).map_err(|e| e.to_string())?;
    }
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(payload).map_err(|e| e.to_string())?;
    let packed = enc.finish().map_err(|e| e.to_string())?;
    system::atomic(path, &packed).map_err(|e| e.to_string())
}

fn inflate_read(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_ENTRY_BYTES {
        return None;
    }
    let packed = fs::read(path).ok()?;
    let dec = DeflateDecoder::new(packed.as_slice());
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
        std::thread::spawn(move || {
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
        let bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_ENTRY_BYTES {
            return Ok(false);
        }
        deflate_write(path, &bytes)?;
        self.saved = stamp();
        Ok(true)
    }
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
    std::thread::spawn(move || {
        let _ = save_story_at(&base, &space, &bin, &session, &steps, &stamp, &payload);
    });
}

/// Keep the visible transcript only. A partial transcript must always fetch
/// the full page, even when the remote file stamp has not changed.
fn transcript(payload: &Value) -> (Value, bool) {
    let mut page = json!({});
    let mut partial = false;
    for key in ["v", "revision", "offset", "older", "now", "follow", "page"] {
        if let Some(value) = payload.get(key) {
            page[key] = value.clone();
        }
    }
    for key in ["entries", "messages"] {
        let Some(rows) = payload[key].as_array() else {
            continue;
        };
        let mut texts = Vec::new();
        for row in rows {
            if !row["text"].is_string() {
                partial = true;
                continue;
            }
            let mut text = json!({});
            for field in ["text", "user", "at", "pictures", "mark"] {
                if let Some(value) = row.get(field) {
                    text[field] = value.clone();
                }
            }
            texts.push(text);
        }
        page[key] = Value::Array(texts);
    }
    (page, partial)
}

fn save_story_at(
    base: &Path,
    space: &str,
    bin: &str,
    session: &str,
    steps: &str,
    stamp: &str,
    payload: &Value,
) -> Result<(), String> {
    if stamp.is_empty() || session.is_empty() {
        return Ok(());
    }
    let (page, partial) = transcript(payload);
    let envelope = json!({ "stamp": stamp, "v": page, "partial": partial,
        "saved": huddlemux_core::time::now() });
    let bytes = serde_json::to_vec(&envelope).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_ENTRY_BYTES {
        return Ok(());
    }
    let path = story_path(base, space, bin, session, steps);
    deflate_write(&path, &bytes)?;
    prune_stories(&base.join("stories"), MAX_STORIES, MAX_STORY_BYTES);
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
    let raw = inflate_read(&story_path(base, space, bin, session, steps))?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    let stamp = v["stamp"].as_str()?.to_owned();
    if stamp.is_empty() {
        return None;
    }
    // Ignore older files that included unfiltered tool output and no clock.
    let saved = v["saved"].as_i64()?;
    let mut body = v.get("v")?.clone();
    if let Some(now) = body["now"].as_i64() {
        // Clock::of compares the host clock with the local clock at read time.
        let elapsed = huddlemux_core::time::now().saturating_sub(saved);
        body["now"] = json!(now.saturating_add(elapsed));
    }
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

/// Total bytes currently used by `~/.ortak/cache/`.
pub(crate) fn total_bytes() -> u64 {
    let Some(base) = root() else { return 0 };
    dir_bytes(&base)
}

/// Clears all files in `~/.ortak/cache/` and returns the remaining size (0).
pub(crate) fn clear_all() -> u64 {
    let Some(base) = root() else { return 0 };
    let _ = fs::remove_dir_all(&base);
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
                &body,
            )
            .unwrap();
        }
        let (stamp, loaded) = load_story_at(&dir, "mac#p1", "agy", "s3", "short").unwrap();
        assert_eq!(stamp, "100:3");
        assert_eq!(loaded, body);

        let now = huddlemux_core::time::now();
        let page = json!({"v":1,"revision":0,"offset":0, "now":now + 30, "queue":{"text":"not sent"}, "entries":[
            {"user":true,"text":"hi","at":now-300}, {"step":{"input":"secret","patch":"+private"}},
            {"thought":"private"},{"remark":"temporary"}
        ]});
        save_story_at(&dir, "mac#p1", "agy", "detail", "full", "123:4", &page).unwrap();
        let path = story_path(&dir, "mac#p1", "agy", "detail", "full");
        let raw = inflate_read(&path).unwrap();
        let mut record: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(
            record["v"]["entries"],
            json!([{"user":true,"text":"hi","at":now-300}])
        );
        assert!(record["v"].get("queue").is_none());
        record["saved"] = json!(now - 3600);
        deflate_write(&path, &serde_json::to_vec(&record).unwrap()).unwrap();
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
