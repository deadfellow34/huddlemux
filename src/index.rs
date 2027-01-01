mod auxiliary;
mod homes;
mod packed;
use crate::{
    accounts::Account,
    archive::{
        follow::{End, SILENCE},
        working::{Crew, PATIENCE, Working},
    },
    cache,
    model::{Log, Provider, Tokens},
    parse,
    quota::{self, Quota},
    time,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, PartialEq, Hash)]
struct Stamp {
    modified: SystemTime,
    len: u64,
}
struct FileInfo {
    path: PathBuf,
    provider: Provider,
    account: Account,
    stamp: Stamp,
    parent: Option<String>,
    cached: Option<cache::Cached>,
}

/// So long after its last change a log may still be held open.
const HELD: Duration = Duration::from_secs(2 * 86_400);

/// Windows tells the size and the time of a file in a folder only as they were
/// when the file was closed last. Codex keeps its log open all the time, so the
/// file itself is asked.
fn measure(path: &Path, item: &fs::DirEntry, provider: Provider) -> io::Result<fs::Metadata> {
    let listed = item.metadata()?;
    let held = |m: &fs::Metadata| {
        let age = m.modified().ok().and_then(|at| at.elapsed().ok());
        m.len() == 0 || age.is_none_or(|age| age < HELD)
    };
    if cfg!(windows) && provider == Provider::Codex && held(&listed) {
        return fs::metadata(path);
    }
    Ok(listed)
}
fn discover<const CHILDREN: bool>(
    dir: &Path,
    base: &Path,
    provider: Provider,
    depth: usize,
    files: &mut Vec<FileInfo>,
    errors: &mut usize,
) {
    let entries = match fs::read_dir(dir) {
        Ok(items) => items,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(_) => {
            *errors += 1;
            return;
        }
    };
    for entry in entries {
        let Ok(item) = entry else {
            *errors += 1;
            continue;
        };
        let Ok(kind) = item.file_type() else {
            *errors += 1;
            continue;
        };
        let path = item.path();
        if kind.is_dir() && depth < 10 {
            if provider == Provider::Claude && depth == 2 && item.file_name() != "subagents" {
                continue;
            }
            // Activity polling excludes child logs. A Claude session directory
            // only contributes children when its name can supply a parent id.
            if !CHILDREN
                && provider == Provider::Claude
                && depth == 1
                && path.file_name().and_then(|s| s.to_str()).is_some()
            {
                continue;
            }
            discover::<CHILDREN>(&path, base, provider, depth + 1, files, errors);
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
            let parent = if provider == Provider::Claude {
                match depth {
                    1 => None,
                    3.. => path
                        .strip_prefix(base)
                        .ok()
                        .and_then(|p| p.iter().nth(1))
                        .and_then(|s| s.to_str())
                        .map(str::to_owned),
                    _ => continue,
                }
            } else {
                None
            };
            let Ok(meta) = measure(&path, &item, provider) else {
                *errors += 1;
                continue;
            };
            if meta.len() == 0 {
                continue;
            }
            let stamp = Stamp {
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                len: meta.len(),
            };
            files.push(FileInfo {
                path,
                provider,
                account: Account::default(),
                stamp,
                parent,
                cached: None,
            });
        }
    }
}

// Fast path for the canonical transcript name. A single chat read does not
// need the size and timestamp of every unrelated conversation.
fn named_transcript(dir: &Path, p: Provider, id: &str, cwd: &Path, depth: u8) -> Option<PathBuf> {
    let items = fs::read_dir(dir).ok()?;
    let mut folders = Vec::new();
    for item in items.flatten() {
        let Ok(kind) = item.file_type() else { continue };
        if kind.is_dir() && depth < 10 && (p == Provider::Codex || depth == 0) {
            folders.push(item.path())
        } else if kind.is_file() && (p == Provider::Codex || depth == 1) {
            let name = item.file_name();
            let Some(stem) = name.to_str().and_then(|s| s.strip_suffix(".jsonl")) else {
                continue;
            };
            if (stem == id
                || p == Provider::Codex && stem.strip_suffix(id).is_some_and(|s| s.ends_with('-')))
                && parse::belongs_to(&item.path(), p, id, cwd)
            {
                return Some(item.path());
            }
        }
    }
    folders.sort_unstable();
    folders
        .into_iter()
        .rev()
        .find_map(|d| named_transcript(&d, p, id, cwd, depth + 1))
}

/// What has come to the logs since they were read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grown {
    /// A chat that is not listed yet, or not by a name.
    New,
    /// More in a chat that is listed.
    Known,
}
/// A chat that was written to in the last half hour.
#[derive(Clone, Debug, PartialEq)]
pub struct Lively {
    pub path: PathBuf,
    /// When that was, in Unix seconds.
    pub last: i64,
    pub end: End,
    /// Its sub-agents that work, also after the answer.
    pub crew: Crew,
}
/// A look at the logs that reads none of them whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pulse {
    pub grown: Option<Grown>,
    /// All of them, or None while nothing is new about them.
    pub lively: Option<Vec<Lively>>,
}
pub struct Index {
    codex: PathBuf,
    claude: PathBuf,
    data: HashMap<PathBuf, (Stamp, Log)>,
    direct: HashMap<PathBuf, (Stamp, Log)>,
    local: Vec<Log>,
    /// Chats of the archive by their id, with their sub-agents.
    packed: HashMap<String, (Stamp, Vec<Log>)>,
    aux: auxiliary::Auxiliary,
    preview_only: bool,
    pub own: PathBuf,
    titles: HashMap<String, String>,
    errors: usize,
    claude_limits: HashMap<Account, Quota>,
    /// Logs that `grew` has called new. One that cannot be read stays unknown.
    announced: HashMap<PathBuf, Stamp>,
    /// How the logs ended that were written to lately.
    ends: HashMap<PathBuf, (Stamp, End)>,
    working: Working,
}
impl Index {
    pub fn new() -> Result<Self, String> {
        let root = |p: Provider, var: &str| {
            crate::accounts::ordinary(p).ok_or_else(|| format!("HOME veya {var} ayarlanmalı."))
        };
        Ok(Self {
            codex: root(Provider::Codex, "CODEX_HOME")?,
            claude: root(Provider::Claude, "CLAUDE_CONFIG_DIR")?,
            data: HashMap::new(),
            direct: HashMap::new(),
            local: Vec::new(),
            packed: HashMap::new(),
            aux: Default::default(),
            preview_only: false,
            own: crate::system::own()?,
            titles: HashMap::new(),
            errors: 0,
            claude_limits: HashMap::new(),
            announced: HashMap::new(),
            ends: HashMap::new(),
            working: Working::default(),
        })
    }

    /// An index of these sessions that reads no files.
    #[cfg(test)]
    pub(crate) fn of(logs: Vec<Log>) -> Self {
        Self {
            codex: PathBuf::new(),
            claude: PathBuf::new(),
            data: HashMap::new(),
            direct: HashMap::new(),
            local: logs,
            packed: HashMap::new(),
            aux: Default::default(),
            preview_only: false,
            own: PathBuf::new(),
            titles: HashMap::new(),
            errors: 0,
            claude_limits: HashMap::new(),
            announced: HashMap::new(),
            ends: HashMap::new(),
            working: Working::default(),
        }
    }
    /// Reads the chats of this folder of Claude Code from now on.
    #[cfg(test)]
    pub(crate) fn at(&mut self, claude: &Path) {
        self.claude = claude.to_owned()
    }
    /// A look that keeps nothing in the home of the user.
    #[cfg(test)]
    pub(crate) fn look(&mut self) {
        self.data.clear();
        for f in self.logs().0 {
            let log = parse::read(&f.path, f.provider, 0, f.parent.as_deref(), None, false);
            let mut log = log.unwrap();
            log.account = f.account;
            self.data.insert(f.path, (f.stamp, log));
        }
        self.scan_packed();
        self.settle()
    }
    pub fn home(&self, p: Provider) -> &Path {
        match p {
            Provider::Acp(_) => &self.own,
            Provider::Codex => &self.codex,
            Provider::Claude => &self.claude,
        }
    }

    // New subscription sessions don't yet have a source path. Avoid building
    // the entire usage index just to read a single local conversation.
    pub fn transcript(&self, provider: Provider, id: &str, cwd: &Path) -> Option<PathBuf> {
        if !crate::model::safe_id(id) {
            return None;
        }
        match provider {
            Provider::Acp(crate::connection::Profile::Antigravity) => {
                if let Some(path) = crate::chat::antigravity_transcript(id) {
                    return Some(path);
                }
                let from_local = self.local.iter().find_map(|log| {
                    if log.id == id
                        && let crate::connection::Source::Remote(remote) = &log.source
                    {
                        crate::chat::antigravity_transcript(remote)
                    } else {
                        None
                    }
                });
                if from_local.is_some() {
                    return from_local;
                }
                let entries = crate::registry::read(&self.own).ok()?;
                return entries.into_iter().find_map(|entry| {
                    let log = entry.log();
                    if log.id == id
                        && let crate::connection::Source::Remote(remote) = &log.source
                    {
                        crate::chat::antigravity_transcript(remote)
                    } else {
                        None
                    }
                });
            }
            Provider::Acp(_) => return None,
            _ => {}
        }
        let hit = self.newest(provider, |base| {
            named_transcript(base, provider, id, cwd, 0)
        });
        if provider == Provider::Claude {
            return hit.or_else(|| self.packed_transcript(id, cwd));
        }
        if hit.is_some() {
            return hit;
        }
        let mut files = Vec::new();
        let mut errors = 0;
        for (_, home) in self.homes(provider) {
            let base = home.join(homes::below(provider));
            discover::<true>(&base, &base, provider, 0, &mut files, &mut errors);
        }
        let suffix = format!("-{id}");
        let named = |f: &FileInfo| {
            f.path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s == id || provider == Provider::Codex && s.ends_with(&suffix))
        };
        files.retain(|f| f.parent.is_none() && (provider == Provider::Codex || named(f)));
        // Codex logs from older versions or exports may have a different name.
        files.sort_unstable_by_key(|f| (!named(f), std::cmp::Reverse(f.stamp.modified)));
        files
            .into_iter()
            .find(|f| parse::belongs_to(&f.path, provider, id, cwd))
            .map(|f| f.path)
    }

    pub fn latest_quota(&self, provider: Provider) -> Option<&Quota> {
        self.quota_of(provider, Account::default())
    }
    pub fn quota_of(&self, provider: Provider, account: Account) -> Option<&Quota> {
        match provider {
            Provider::Acp(_) => None,
            Provider::Codex => self
                .data
                .values()
                .filter(|(_, log)| log.account == account)
                .filter_map(|(_, log)| log.quota.as_ref())
                .max_by_key(|q| q.rank()),
            Provider::Claude => self.claude_limits.get(&account),
        }
    }
    pub fn refresh(&mut self) {
        self.scan(false)
    }
    // The lightweight index is consumed by the welcome screen only. Never
    // reuse a partial call list in a usage report or resume operation.
    pub fn preview(&mut self) {
        self.scan(true)
    }
    /// What is new since the last look. Sub-agents have no place in the list, so
    /// what they write does not count.
    pub fn pulse(&mut self) -> Pulse {
        let files = self.logs_with_children::<false>().0;
        let (lively, new) = self.recent(&files);
        Pulse {
            lively: new.then_some(lively),
            grown: self.grew(files),
        }
    }
    /// The listed chats that were written to in the last half hour.
    pub fn written_to(&mut self) -> Vec<Lively> {
        self.recent(&self.logs_with_children::<false>().0).0
    }
    /// Scan and report activity from the same filesystem snapshot. A later
    /// pulse still walks the tree independently to discover external writes.
    pub fn scan_with_activity(&mut self, full: bool) -> Vec<Lively> {
        self.scan(!full);
        let logs = self.data.iter().filter_map(|(path, (stamp, log))| {
            let p = log.connection.provider();
            log.parent.is_none().then_some((path.as_path(), p, *stamp))
        });
        let local = self.antigravity_files();
        let agy = local
            .iter()
            .map(|f| (f.path.as_path(), f.provider, f.stamp));
        Self::lively(&mut self.ends, &mut self.working, logs.chain(agy)).0
    }
    fn recent(&mut self, files: &[FileInfo]) -> (Vec<Lively>, bool) {
        let logs = files.iter().filter(|f| {
            f.parent.is_none()
                && self
                    .data
                    .get(&f.path)
                    .is_some_and(|(_, log)| log.parent.is_none())
        });
        let local = self.antigravity_files();
        let all = logs
            .chain(&local)
            .map(|f| (f.path.as_path(), f.provider, f.stamp));
        Self::lively(&mut self.ends, &mut self.working, all)
    }
    /// On-disk transcripts of Antigravity chats in the local registry.
    fn antigravity_files(&self) -> Vec<FileInfo> {
        let mut out = Vec::new();
        for log in &self.local {
            if log.connection
                != crate::connection::Connection::LocalAcp(crate::connection::Profile::Antigravity)
            {
                continue;
            }
            let crate::connection::Source::Remote(remote) = &log.source else {
                continue;
            };
            let Some(path) = crate::chat::antigravity_transcript(remote) else {
                continue;
            };
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.len() == 0 {
                continue;
            }
            let Ok(modified) = meta.modified() else {
                continue;
            };
            out.push(FileInfo {
                path,
                provider: Provider::Acp(crate::connection::Profile::Antigravity),
                account: Account::default(),
                stamp: Stamp {
                    modified,
                    len: meta.len(),
                },
                parent: None,
                cached: None,
            });
        }
        out
    }
    /// The same with a word on whether something is new about them. It costs the
    /// end of each log that has grown.
    fn lively<'a>(
        previous: &mut HashMap<PathBuf, (Stamp, End)>,
        working: &mut Working,
        files: impl Iterator<Item = (&'a Path, Provider, Stamp)>,
    ) -> (Vec<Lively>, bool) {
        let now = time::now();
        let mut ends = HashMap::new();
        let mut crews = HashMap::new();
        let mut new = false;
        let mut all = Vec::new();
        for (path, provider, stamp) in files {
            let last = time::seconds(stamp.modified);
            // The log of the chat is silent while its sub-agents go on.
            let mut crew = Crew::default();
            if provider == Provider::Claude && last >= now - PATIENCE {
                crew = working.of(path);
                // Also when it is over by now, or it would be read again at every look.
                crews.insert(path.to_owned(), crew);
            }
            if last < now - SILENCE && crew.agents == 0 {
                continue;
            }
            let before = previous.get(path).copied();
            let end = match before {
                Some((old, end)) if old == stamp => end,
                _ => {
                    let known = before.map(|(stamp, end)| (stamp.len, end));
                    let known = known.filter(|(len, _)| *len <= stamp.len);
                    let end = End::of(path, provider, known).unwrap_or_default();
                    // A chat that goes on says so once.
                    new |= !(end.runs && before.is_some_and(|(_, old)| old == end));
                    end
                }
            };
            ends.insert(path.to_owned(), (stamp, end));
            all.push(Lively {
                path: path.to_owned(),
                last: last.max(crew.heard),
                end,
                crew,
            })
        }
        new |= working.tell(crews);
        new |= previous.keys().any(|path| !ends.contains_key(path));
        *previous = ends;
        (all, new)
    }
    /// Whether a scan would find something new.
    fn grew(&mut self, files: Vec<FileInfo>) -> Option<Grown> {
        let mut known = false;
        let mut new = false;
        for f in files {
            let log = match self.data.get(&f.path) {
                Some((stamp, _)) if *stamp == f.stamp => continue,
                Some((_, log)) if log.parent.is_some() => continue,
                found => found.map(|(_, log)| log),
            };
            if log.is_some_and(|l| !l.title.is_empty() || self.titles.contains_key(&l.id)) {
                known = true
            } else if self.announced.insert(f.path, f.stamp) != Some(f.stamp) {
                new = true
            }
        }
        match (new, known) {
            (true, _) => Some(Grown::New),
            (_, true) => Some(Grown::Known),
            _ => None,
        }
    }
    /// Every log of Codex and Claude Code, and how many folders could not be read.
    fn logs(&self) -> (Vec<FileInfo>, usize) {
        self.logs_with_children::<true>()
    }
    fn scan(&mut self, preview: bool) {
        if self.preview_only && !preview {
            self.data.clear();
            self.direct.clear();
            self.packed.clear();
        }
        self.preview_only = preview;
        let store = cache::path(&self.codex, &self.claude)
            .filter(|_| self.data.is_empty())
            .map(|p| {
                if preview {
                    p.with_extension("preview")
                } else {
                    p
                }
            });
        self.errors = 0;
        self.scan_registry(preview);
        let (mut files, errors) = self.logs();
        self.errors += errors;
        let paths: HashSet<_> = files.iter().map(|f| f.path.as_path()).collect();
        self.data.retain(|path, _| paths.contains(path.as_path()));
        files.retain(|f| {
            self.data
                .get(&f.path)
                .is_none_or(|(stamp, _)| *stamp != f.stamp)
        });
        let mut dirty = false;
        if let Some(path) = &store {
            let mut old = cache::load(path, preview)
                .or_else(|| {
                    // Reuse a pre-upgrade full index once, before .preview exists.
                    dirty = true;
                    if preview {
                        cache::load(&path.with_extension("idx"), true)
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
            for file in &mut files {
                file.cached = old.remove(&cache::hash((&file.path, file.provider, file.stamp)));
                dirty |= file.cached.is_none();
            }
            dirty |= !old.is_empty();
        }
        files.sort_unstable_by_key(|f| std::cmp::Reverse(f.stamp.len));
        if !files.is_empty() {
            let n = thread::available_parallelism()
                .map_or(4, usize::from)
                .min(if preview { 4 } else { 8 })
                .min(files.len());
            thread::scope(|scope| {
                let mut batches = Vec::new();
                let mut jobs: Vec<Vec<_>> = (0..n).map(|_| Vec::new()).collect();
                for (i, f) in files.into_iter().enumerate() {
                    jobs[i % n].push(f);
                }
                for job in jobs {
                    batches.push(scope.spawn(move || {
                        job.into_iter()
                            .map(|mut f| {
                                let cached = f.cached.take();
                                let had_cache = cached.is_some();
                                let read = |data| {
                                    parse::read(
                                        &f.path,
                                        f.provider,
                                        time::seconds(f.stamp.modified),
                                        f.parent.as_deref(),
                                        data,
                                        preview,
                                    )
                                };
                                let result = read(cached);
                                let result = if had_cache
                                    && !result.as_ref().is_ok_and(|log| log.skipped == 0)
                                {
                                    read(None)
                                } else {
                                    result
                                };
                                (f, result)
                            })
                            .collect::<Vec<_>>()
                    }));
                }
                for batch in batches {
                    let Ok(results) = batch.join() else {
                        self.errors += 1;
                        continue;
                    };
                    for (file, res) in results {
                        match res {
                            Ok(mut log) => {
                                log.account = file.account;
                                self.data.insert(file.path.clone(), (file.stamp, log));
                            }
                            Err(_) => {
                                self.data.remove(&file.path);
                                self.errors += 1;
                            }
                        }
                    }
                }
            });
        }
        if let Some(path) = store
            && dirty
        {
            let saved = cache::save(
                &path,
                self.data.iter().map(|(p, (stamp, log))| {
                    (cache::hash((p, log.connection.provider(), *stamp)), log)
                }),
            );
            if saved.is_ok() {
                cache::sweep(&path)
            }
        }
        let mut native = Vec::new();
        let base = self.own.join("sessions");
        discover::<true>(
            &base,
            &base,
            Provider::Codex,
            0,
            &mut native,
            &mut self.errors,
        );
        let mut current = HashMap::new();
        for f in native {
            let saved = self
                .direct
                .remove(&f.path)
                .filter(|(stamp, _)| *stamp == f.stamp);
            if let Some(data) = saved {
                current.insert(f.path, data);
            } else if let Ok(log) = crate::journal::index(&f.path) {
                current.insert(f.path, (f.stamp, log));
            } else {
                self.errors += 1;
            }
        }
        self.direct = current;
        self.scan_packed();
        self.scan_titles();
        self.settle();
        self.claude_limits = quota::load_claude(self.homes(Provider::Claude));
    }

    pub fn snapshot(&self, filter: &Filter, days: u32, now: i64) -> Report<'_> {
        let mut logs: Vec<_> = self
            .data
            .values()
            .chain(self.direct.values())
            .map(|(_, l)| l)
            .chain(&self.local)
            .chain(self.packed_logs())
            .collect();
        // A parent transcript takes precedence over history copied into a subagent.
        logs.sort_unstable_by_key(|l| {
            let last = std::cmp::Reverse(l.last);
            (l.parent.is_some(), l.older, last, &l.id, l.account)
        });
        let owners = codex_owners(&logs);
        let mut result = Report {
            errors: self.errors,
            claude: self.latest_quota(Provider::Claude),
            ..Report::default()
        };
        let mut roots = HashMap::new();
        let mut seen = HashMap::new();
        // A chat that went on in another account has its sub-agents in both folders.
        let mut helpers = HashSet::new();
        let query = fold(&filter.search);
        let since = time::since(now, days);
        let month = time::since(now, 30);
        for log in logs {
            result.skipped += log.skipped;
            if let Some(q) = log.quota.as_ref().filter(|_| log.account.usual())
                && result.codex.is_none_or(|prev| q.rank() > prev.rank())
            {
                result.codex = Some(q)
            }
            let p = log.connection.provider();
            if filter.connection.is_some_and(|c| c != log.connection) {
                continue;
            }
            if filter.api.is_some_and(|api| {
                api != log.connection.api() || log.connection.profile().is_some()
            }) || filter.provider.is_some_and(|f| p != f)
            {
                continue;
            }
            let parent =
                if log.connection == crate::connection::Connection::Codex && log.parent.is_some() {
                    owners.get(log.id.as_str()).copied().unwrap_or("")
                } else {
                    log.parent.as_deref().unwrap_or(&log.id)
                };
            if log.parent.is_none() && !roots.contains_key(&(log.connection, parent)) {
                let label = if p == Provider::Codex && !log.connection.api() {
                    self.titles.get(parent).unwrap_or(&log.title)
                } else {
                    &log.title
                };
                let label = if label.is_empty() {
                    "Başlıksız oturum"
                } else {
                    label
                };
                let in_scope = filter.all || filter.matches_dir(&log.cwd);
                let ok = query.is_empty()
                    || [
                        label,
                        &log.first,
                        &log.model,
                        parent,
                        &log.cwd.to_string_lossy(),
                        p.bin(),
                        log.label(),
                        p.api_name(),
                    ]
                    .iter()
                    .any(|s| fold(s).contains(&query));
                if ok && in_scope {
                    roots.insert((log.connection, parent), result.sessions.len());
                    result.sessions.push(Session {
                        log,
                        label,
                        last: log.last,
                        agents: 0,
                        partial: false,
                        usage: Stats::default(),
                        period: Stats::default(),
                    });
                }
            }
            let mut session = roots
                .get(&(log.connection, parent))
                .map(|i| &mut result.sessions[*i]);
            if let Some(s) = &mut session {
                s.partial |= log.partial;
                let helper = log.parent.is_some();
                let new = helper && helpers.insert((log.connection, parent, log.id.as_str()));
                s.agents += usize::from(new);
            }
            // Antigravity step numbers restart at zero in each transcript.
            // Keep the global identity for copied Claude/Codex history.
            let session_key = match p {
                Provider::Acp(crate::connection::Profile::Antigravity) => Some(match &log.source {
                    crate::connection::Source::Remote(id) if !id.is_empty() => id.as_str(),
                    _ => log.id.as_str(),
                }),
                _ => None,
            };
            // A call ID is stored once as a u64. Keep its namespace on the
            // whole set rather than repeating the provider and ID on every row.
            let seen = seen.entry((p, session_key)).or_insert_with(HashSet::new);
            for call in log.calls.iter().rev() {
                if filter.model.as_ref().is_some_and(|m| m != &call.model) {
                    continue;
                }
                if let Some(key) = &call.key
                    && !seen.insert(*key)
                {
                    continue;
                }
                if session.is_none() && (!query.is_empty() || !filter.all) {
                    continue;
                }
                // A call contributes to several totals at the same price.
                let cost = crate::hud::estimate(&call.model, call.tokens);
                if let Some(s) = &mut session {
                    s.usage.add(call.tokens, cost, log.parent.is_some());
                }
                if call.at < since || call.at > now + 60 {
                    continue;
                }
                if let Some(s) = &mut session {
                    s.period.add(call.tokens, cost, false)
                }
                let model = if call.model.is_empty() {
                    "bilinmiyor"
                } else {
                    &call.model
                };
                let channel = if log.connection.api() {
                    &mut result.api
                } else if log.connection.subscription() {
                    &mut result.subscription
                } else {
                    &mut result.local
                };
                channel.add(call.tokens, cost, false);
                if call.at >= month {
                    result
                        .daily
                        .entry((time::since(call.at, 1), p))
                        .or_default()
                        .add(call.tokens, cost, false);
                }
                for stats in [
                    result.by_model.entry((p, model)).or_default(),
                    result.by_provider.entry(p).or_default(),
                    &mut result.total,
                ] {
                    stats.add(call.tokens, cost, log.parent.is_some());
                }
            }
        }
        result.sessions.retain(|s| {
            s.log.connection.profile().is_some() && (filter.silent || !s.silent())
                || !s.log.title.is_empty()
                || self.titles.contains_key(&s.log.id)
                || s.usage.count > 0
                || s.agents > 0
        });
        result.sessions.sort_unstable_by_key(|s| {
            (
                std::cmp::Reverse(s.last),
                s.log.connection.provider(),
                &s.log.id,
            )
        });
        result
    }
}

/// Some Codex versions only record the immediate parent. Walk outward from
/// known roots once, so event order and depth don't affect attribution and
/// orphaned cycles cannot consume unbounded work or join a conversation.
fn codex_owners<'a>(logs: &[&'a Log]) -> HashMap<&'a str, &'a str> {
    let codex = logs
        .iter()
        .copied()
        .filter(|l| l.connection == crate::connection::Connection::Codex);
    let mut children = HashMap::<&str, Vec<&str>>::new();
    for log in codex.clone() {
        if let Some(parent) = log.parent.as_deref().filter(|p| crate::model::safe_id(p)) {
            children.entry(parent).or_default().push(&log.id);
        }
    }
    let mut owners = HashMap::new();
    let mut pending = Vec::new();
    for log in codex.filter(|log| log.parent.is_none()) {
        if children.is_empty() {
            break;
        }
        let root = log.id.as_str();
        pending.push(root);
        while let Some(parent) = pending.pop() {
            let Some(ids) = children.remove(parent) else {
                continue;
            };
            for id in ids {
                if id != root
                    && let std::collections::hash_map::Entry::Vacant(slot) = owners.entry(id)
                {
                    slot.insert(root);
                    pending.push(id);
                }
            }
        }
    }
    owners
}

fn fold(s: &str) -> String {
    s.replace('İ', "i").to_lowercase()
}

#[derive(Default, Clone, PartialEq)]
pub struct Filter {
    pub provider: Option<Provider>,
    pub model: Option<String>,
    pub connection: Option<crate::connection::Connection>,
    pub api: Option<bool>,
    pub search: String,
    /// Also chats in which nothing was ever said.
    pub silent: bool,
    pub dir: PathBuf,
    pub all: bool,
}
impl Filter {
    fn matches_dir(&self, path: &Path) -> bool {
        path == self.dir || path.is_absolute() && path.canonicalize().is_ok_and(|p| p == self.dir)
    }
    pub fn scope(&self) -> String {
        if self.all {
            "Bu makinedeki tüm konuşmalar".into()
        } else {
            format!(
                "Bu klasör · {}",
                crate::model::clean(&self.dir.to_string_lossy())
            )
        }
    }
}

#[derive(Default)]
pub struct Report<'a> {
    pub sessions: Vec<Session<'a>>,
    pub by_provider: BTreeMap<Provider, Stats>,
    pub daily: BTreeMap<(i64, Provider), Stats>,
    pub by_model: BTreeMap<(Provider, &'a str), Stats>,
    pub total: Stats,
    pub api: Stats,
    pub local: Stats,
    pub subscription: Stats,
    pub codex: Option<&'a Quota>,
    pub claude: Option<&'a Quota>,
    pub errors: usize,
    pub skipped: usize,
}
impl<'a> Report<'a> {
    pub fn resolve(&self, prefix: &str) -> Result<&Session<'a>, String> {
        if prefix.is_empty() {
            return Err("Oturum kimliği gerekli.".into());
        }
        let mut found = self
            .sessions
            .iter()
            .filter(|s| s.log.id.starts_with(prefix));
        let first = found.next().ok_or("Bu kimlikle bir oturum bulunamadı.")?;
        if found.next().is_some() {
            return Err(
                "Birden fazla eşleşme var. Kimliği uzatın veya --provider ile daraltın.".into(),
            );
        }
        Ok(first)
    }
    pub fn short_id<'b>(&self, id: &'b str) -> &'b str {
        let mut n = 8.min(id.len());
        while n < id.len()
            && self
                .sessions
                .iter()
                .any(|s| s.log.id != id && s.log.id.starts_with(&id[..n]))
        {
            n += 1
        }
        &id[..n]
    }
    pub fn incomplete_split(&self) -> bool {
        let t = self.total.tokens;
        t.input.saturating_add(t.output) != t.total
    }
    pub fn warning(&self) -> Option<String> {
        (self.errors + self.skipped > 0).then(|| {
            format!(
                "Atlanan dosya {} · Geçersiz veya büyük satır {} · Toplam eksik olabilir.",
                self.errors, self.skipped
            )
        })
    }
}

pub struct Session<'a> {
    pub log: &'a Log,
    pub label: &'a str,
    pub last: i64,
    pub agents: usize,
    /// A quick look has read only some of what it has used.
    pub partial: bool,
    pub usage: Stats,
    /// What of it falls into the period of the report.
    pub period: Stats,
}
impl Session<'_> {
    /// It was only opened, nothing was said in it, and no process has it open right now.
    pub fn silent(&self) -> bool {
        self.log.silent
            && match &self.log.source {
                crate::connection::Source::Remote(id) => {
                    crate::system::session_lock(self.log.connection, id).is_ok()
                }
                crate::connection::Source::File(_) => true,
            }
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Stats {
    pub tokens: Tokens,
    pub sub: u64,
    pub count: usize,
    pub usd: f64,
    pub unpriced: bool,
}
impl Stats {
    pub fn record(&mut self, model: &str, t: Tokens) {
        self.add(t, crate::hud::estimate(model, t), false);
    }
    pub(crate) fn add(&mut self, t: Tokens, cost: Option<f64>, sub: bool) {
        self.count += 1;
        self.tokens += t;
        if let Some(cost) = cost {
            self.usd += cost
        } else {
            self.unpriced = true
        }
        if sub {
            self.sub = self.sub.saturating_add(t.total);
        }
    }
}

#[cfg(test)]
mod tests;
