//! In-memory freshness checks for the two side files used by the session list.
//! Transcript calls live in Index::local only. A refresh moves reusable calls
//! into the new registry rows and drops all metadata for vanished sessions.
use super::{Index, Stamp};
use crate::{
    connection::{Connection, Profile, Source},
    json,
    model::{Log, title},
    parse, registry, time,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq)]
struct Revision {
    stamp: Stamp,
    // Also notice replacement files with preserved length and modification time.
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
    #[cfg(windows)]
    created: u64,
}

fn revision(path: &Path) -> Option<Revision> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(windows)]
    use std::os::windows::fs::MetadataExt;

    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(Revision {
        stamp: Stamp {
            modified: meta.modified().ok()?,
            len: meta.len(),
        },
        #[cfg(unix)]
        identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        #[cfg(windows)]
        created: meta.creation_time(),
    })
}

struct Transcript {
    revision: Revision,
    slot: usize,
    has_calls: bool,
    model: String,
    last: i64,
}

#[derive(Default)]
pub(super) struct Auxiliary {
    titles: Option<Revision>,
    registry: Option<Revision>,
    preview: bool,
    transcripts: HashMap<PathBuf, Transcript>,
}

fn transcript(log: &Log) -> Option<PathBuf> {
    match (&log.connection, &log.source) {
        (Connection::LocalAcp(Profile::Antigravity), Source::Remote(id)) => {
            crate::chat::antigravity_transcript(id)
        }
        _ => None,
    }
}

impl Index {
    pub(super) fn scan_titles(&mut self) {
        let path = self.codex.join("session_index.jsonl");
        let current = revision(&path);
        if current.is_some() && self.aux.titles == current {
            return;
        }
        self.aux.titles = None;
        self.titles.clear();
        if !path.is_file() {
            return;
        }
        let result = parse::lines(&path, |_, line| {
            if let Some(v) = json::parse(line) {
                let name = title(v["thread_name"].text());
                if !name.is_empty() {
                    self.titles.insert(v["id"].text().to_string(), name);
                }
            }
        });
        if result.is_ok() {
            self.aux.titles = current;
        } else {
            self.errors += 1;
        }
    }

    fn transcripts_unchanged(&self) -> bool {
        let mut count = 0;
        for log in &self.local {
            if let Some(path) = transcript(log) {
                count += 1;
                if !self
                    .aux
                    .transcripts
                    .get(&path)
                    .is_some_and(|t| revision(&path) == Some(t.revision))
                {
                    return false;
                }
            }
        }
        count == self.aux.transcripts.len()
    }

    pub(super) fn scan_registry(&mut self, preview: bool) {
        let current = revision(&registry::path(&self.own));
        if current.is_some()
            && current == self.aux.registry
            && self.aux.preview == preview
            && self.transcripts_unchanged()
        {
            return;
        }
        let entries = match registry::read(&self.own) {
            Ok(entries) => entries,
            Err(_) => {
                self.aux.registry = None;
                self.aux.transcripts.clear();
                self.local.clear();
                self.errors += 1;
                return;
            }
        };
        let mut transcripts = HashMap::new();
        let mut logs = Vec::with_capacity(entries.len());
        for entry in entries {
            let mut log = entry.log();
            // The name comes with the first answer, or never, and an answer that was stopped
            // has no tokens. Only the log of agy tells whether something was asked.
            log.silent = log.connection == Connection::LocalAcp(Profile::Antigravity)
                && log.title.is_empty()
                && log.calls.is_empty()
                && crate::chat::antigravity_unasked(transcript(&log).as_deref());
            // Until agy has given it a name it is called by what the user said first.
            if log.title.is_empty()
                && !log.silent
                && let Some(text) =
                    transcript(&log).and_then(|p| crate::chat::antigravity_first(&p))
            {
                (log.title, log.first) = crate::naming::both(&text)
            }
            if let Some(path) = transcript(&log)
                && let Some(revision) = revision(&path)
            {
                let slot = logs.len();
                if preview {
                    log.last = log.last.max(time::seconds(revision.stamp.modified));
                    transcripts.insert(
                        path,
                        Transcript {
                            slot,
                            revision,
                            has_calls: false,
                            model: String::new(),
                            last: 0,
                        },
                    );
                } else {
                    let saved = self
                        .aux
                        .transcripts
                        .remove(&path)
                        .filter(|t| !self.aux.preview && revision == t.revision);
                    let usage = if let Some(t) = saved {
                        // Registry metadata and transcript fields are independent.
                        let calls = if t.has_calls {
                            std::mem::take(&mut self.local[t.slot].calls)
                        } else {
                            Vec::new()
                        };
                        Some((calls, t.model, t.last))
                    } else {
                        parse::antigravity_calls(&path).ok()
                    };
                    if let Some((calls, model, last)) = usage {
                        let has_calls = !calls.is_empty();
                        if has_calls {
                            log.calls = calls;
                            if !model.is_empty() {
                                log.model.clone_from(&model);
                            }
                            log.last = log.last.max(last);
                        }
                        transcripts.insert(
                            path,
                            Transcript {
                                slot,
                                revision,
                                has_calls,
                                model,
                                last,
                            },
                        );
                    }
                }
            }
            logs.push(log);
        }
        self.aux.registry = current;
        self.aux.preview = preview;
        self.aux.transcripts = transcripts;
        self.local = logs;
    }
}
