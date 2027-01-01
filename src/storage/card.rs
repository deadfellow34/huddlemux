//! What the list and the search know of a chat in the archive without opening its pack.
use super::{
    place::{Files, Spot, chat_id, one_name},
    vault::{self, Vault},
};
use crate::{
    connection::Source,
    json::{self, quote},
    model::{Log, safe_id, title},
    time,
};
use std::{io, path::Path};

const LARGE: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub id: String,
    /// The folder of Claude Code in which the chat was.
    pub project: String,
    pub title: String,
    /// What the user wrote first, when the title is only a part of it.
    pub first: String,
    pub cwd: String,
    pub model: String,
    /// When something was said in it last.
    pub last: i64,
    /// When it was packed.
    pub at: i64,
    /// All its files, and what is left of them in the pack.
    pub bytes: u64,
    pub packed: u64,
    /// How long its log was, and how all its files looked.
    pub log: u64,
    pub stamp: u64,
    /// Its sub-agents, in the order in which their calls are kept.
    pub subs: Vec<String>,
}
impl Card {
    /// The first of the logs is that of the chat.
    pub fn new(logs: &[Log], project: &str, files: &Files, stamp: u64, packed: u64) -> Self {
        let mut card = Self {
            project: project.to_owned(),
            at: time::now(),
            bytes: files.bytes(),
            packed,
            log: files.log().map_or(0, |log| log.len),
            stamp,
            subs: logs.iter().skip(1).map(|log| log.id.clone()).collect(),
            ..Self::default()
        };
        if let Some(log) = logs.first() {
            card.id.clone_from(&log.id);
            card.title.clone_from(&log.title);
            card.first.clone_from(&log.first);
            card.cwd = log.cwd.to_string_lossy().into_owned();
            card.model.clone_from(&log.model);
            card.last = log.last
        }
        card
    }
    pub fn encode(&self) -> String {
        let subs: Vec<_> = self.subs.iter().map(|id| quote(id)).collect();
        format!(
            r#"{{"id":{},"project":{},"title":{},"first":{},"cwd":{},"model":{},"last":{},"at":{},"bytes":{},"packed":{},"log":{},"stamp":{},"subs":[{}]}}"#,
            quote(&self.id),
            quote(&self.project),
            quote(&self.title),
            quote(&self.first),
            quote(&self.cwd),
            quote(&self.model),
            self.last,
            self.at,
            self.bytes,
            self.packed,
            self.log,
            self.stamp,
            subs.join(",")
        )
    }
    pub fn parse(data: &[u8]) -> Option<Self> {
        let v = json::parse(data).filter(|v| data.len() <= LARGE && v.unique_object())?;
        let own = |key: &str| v[key].text().to_owned();
        let (id, project) = (own("id"), own("project"));
        if !chat_id(&id) || !one_name(&project) {
            return None;
        }
        Some(Self {
            id,
            project,
            title: title(v["title"].text()),
            first: title(v["first"].text()),
            cwd: own("cwd"),
            model: title(v["model"].text()),
            last: v["last"].number()?,
            at: v["at"].number()?,
            bytes: v["bytes"].number()?,
            packed: v["packed"].number()?,
            log: v["log"].number()?,
            stamp: v["stamp"].number()?,
            subs: v["subs"].items().iter().map(|v| v.text().into()).collect(),
        })
    }
    /// The chat and its sub-agents as the index has them. A quick look counts no calls.
    pub fn logs(&self, vault: &Vault, quick: bool) -> Vec<Log> {
        let path = vault.log(&self.id);
        let calls = (!quick).then(|| crate::cache::load(&vault.calls_file(&self.id), false));
        let mut calls = calls.flatten();
        let known = calls.is_some();
        let mut one = |at: u64, id: &str| {
            let mut log = Log::empty(vault::OF);
            let saved = calls.as_mut().and_then(|all| all.remove(&at));
            log.id = id.to_owned();
            log.cwd = self.cwd.clone().into();
            log.partial = !known;
            if let Some(saved) = saved {
                log.last = saved.last;
                log.model = saved.model;
                log.calls = saved.calls;
                log.partial = saved.partial
            }
            log
        };
        let mut logs = vec![Log {
            source: Source::File(path.clone()),
            title: self.title.clone(),
            first: self.first.clone(),
            model: self.model.clone(),
            last: self.last,
            ..one(0, &self.id)
        }];
        let folder = path.with_extension("").join("subagents");
        for (at, id) in (1..).zip(&self.subs).filter(|(_, id)| safe_id(id)) {
            logs.push(Log {
                source: Source::File(folder.join(format!("{id}.jsonl"))),
                parent: Some(self.id.clone()),
                ..one(at, id)
            })
        }
        logs
    }
}

/// Reads the logs of a chat: its own first, then those of its sub-agents.
pub(super) fn logs(spot: &Spot, id: &str, files: &Files) -> io::Result<Vec<Log>> {
    let read = |name: &str, of| {
        let file = files.0.iter().find(|f| f.name == name);
        let path = spot.at(name).zip(file);
        let (path, file) = path.ok_or(io::ErrorKind::NotFound)?;
        vault::log(&path, file.at, of)
    };
    let mut all = vec![read(&format!("{id}.jsonl"), None)?];
    let agents = format!("{id}/subagents/");
    let subs = files.0.iter().filter(|f| {
        f.name.starts_with(&agents) && Path::new(&f.name).extension().is_some_and(|e| e == "jsonl")
    });
    for sub in subs.filter(|f| f.len > 0) {
        // One that cannot be read is packed like the others, it only counts nothing.
        all.extend(read(&sub.name, Some(id)).ok())
    }
    for log in &mut all {
        // Rows that are no JSON are no reason to forget the others.
        log.skipped = 0
    }
    Ok(all)
}
