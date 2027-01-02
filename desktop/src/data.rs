use crate::sidebar::series::{Run, find};
use huddlemux_core::{
    archive::fold,
    catalog::Catalog,
    chat::Chat,
    connection::Connection,
    index::{Filter, Index, Lively, Pulse, Session},
    model::{Provider, clean},
    system, time,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug)]
pub struct Row {
    pub title: String,
    pub query: String,
    pub key: String,
    pub chat: Chat,
    pub last: i64,
}
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub cards: Vec<huddlemux_core::allowance::Card>,
    /// The further accounts, when somebody looked for them.
    pub accounts: Option<Arc<crate::accounts::Known>>,
    pub rows: Vec<Row>,
    /// Chats that were only opened. No list shows them, but a tab that has one goes on.
    pub silent: Vec<Row>,
    pub catalog: Arc<Catalog>,
    pub warning: String,
    /// The chats that somebody may be working on now.
    pub lively: Vec<Lively>,
    /// What all chats of `day` would have cost over the API.
    pub today: f64,
    pub day: i64,
    /// The same for each chat up to now, by its key.
    pub spent: HashMap<String, f64>,
    /// The chats of programs that begin over and over with the same words.
    pub series: HashSet<String>,
}
pub type Store = Arc<Mutex<Option<Index>>>;
/// Those that programs began over and over, and every run of `codex exec`: one script starts
/// many of them, each in a folder of its own. Whatever Huddlemux has worked on is the user's.
fn series(sessions: &[Session<'_>]) -> HashSet<String> {
    let key = |s: &Session<'_>| format!("{}:{}", s.log.connection, s.log.id);
    let runs: Vec<_> = sessions.iter().filter(|s| s.log.program).collect();
    let keys: Vec<_> = runs.iter().map(|s| key(s)).collect();
    let runs = runs.iter().zip(&keys).map(|(s, key)| Run {
        key,
        dir: &s.log.cwd,
        name: &s.log.title,
        words: match s.log.first.as_str() {
            "" => &s.log.title,
            first => first,
        },
    });
    let mut series = find(runs);
    let alone = |s: &&Session<'_>| s.log.program && s.log.connection.provider() == Provider::Codex;
    series.extend(sessions.iter().filter(alone).map(key));
    let ours = |s: &Session<'_>| system::worked_on(s.log.connection, &s.log.id);
    for s in sessions.iter().filter(|s| s.log.program) {
        let key = key(s);
        if series.contains(&key) && ours(s) {
            series.remove(&key);
        }
    }
    series
}
pub fn scan(store: Store, full: bool) -> Result<Arc<Library>, String> {
    let mut guard = store.lock().map_err(|_| "Arşiv kilitli.")?;
    if guard.is_none() {
        *guard = Some(Index::new()?)
    }
    let index = guard.as_mut().ok_or("Arşiv açılamadı.")?;
    let lively = index.scan_with_activity(full);
    let report = index.snapshot(
        &Filter {
            all: true,
            silent: true,
            ..Default::default()
        },
        0,
        time::now(),
    );
    let day = time::since(time::now(), 1);
    let today = report.daily.iter().filter(|((at, _), _)| *at == day);
    let today = today.map(|(_, stats)| stats.usd).sum();
    let spent = report.sessions.iter().filter(|s| s.usage.usd > 0.);
    let spent = spent.map(|s| {
        let key = format!("{}:{}", s.log.connection, s.log.id);
        (key, s.usage.usd)
    });
    let spent = spent.collect();
    let series = series(&report.sessions);
    let (silent, rows): (Vec<_>, Vec<_>) = report.sessions.iter().partition(|s| s.silent());
    let [silent, rows] = [silent, rows].map(|sessions| {
        let row = |s: &huddlemux_core::index::Session<'_>| {
            let chat = Chat::snapshot(s).ok()?;
            let key = format!("{}:{}", chat.connection, s.log.id);
            let title = if chat.remote.is_some() && s.log.title.is_empty() {
                format!(
                    "{} · {}",
                    chat.connection.provider().bin(),
                    report.short_id(&s.log.id)
                )
            } else {
                clean(s.label)
            };
            let query = fold(&format!(
                "{} {} {} {} {}",
                title,
                clean(&s.log.first),
                key,
                s.log.model,
                chat.cwd.display()
            ));
            Some(Row {
                chat,
                key,
                title,
                query,
                last: s.last,
            })
        };
        sessions.into_iter().filter_map(row).collect()
    });
    Ok(Arc::new(Library {
        accounts: Some(Arc::new(crate::accounts::Known::read())),
        cards: huddlemux_core::allowance::cached(index),
        rows,
        silent,
        catalog: Arc::new(Catalog::load(index)),
        warning: report.warning().unwrap_or_default(),
        lively,
        today,
        day,
        spent,
        series,
    }))
}
/// What has come to the logs since the last look. None while a scan is under way.
pub fn pulse(store: &Store) -> Option<Pulse> {
    let pulse = store.try_lock().ok()?.as_mut()?.pulse();
    (pulse != Pulse::default()).then_some(pulse)
}
/// Where Codex or Claude Code keeps the log of a chat.
pub fn log(store: &Store, chat: &Chat) -> Option<PathBuf> {
    let (provider, id) = (chat.connection.provider(), chat.id.as_deref()?);
    let guard = store.lock().ok()?;
    guard.as_ref()?.transcript(provider, id, &chat.cwd)
}
#[derive(Default, Clone, Debug)]
pub struct Usage {
    pub days: u32,
    pub model: String,
    pub report: huddlemux_core::allowance::Dashboard,
    pub filter: Option<Connection>,
    pub owner: String,
    pub loading: bool,
    pub error: String,
    pub day: Option<i64>,
    /// Every model is listed, not only the most used ones.
    pub more: bool,
    /// Which of the three lists of where it went is open.
    pub part: usize,
    pub last: Option<std::time::Instant>,
}
pub fn usage(
    store: Store,
    dir: PathBuf,
    all: bool,
    settings: Usage,
) -> Result<huddlemux_core::allowance::Dashboard, String> {
    let mut guard = store.lock().map_err(|_| "Arşiv kilitli.")?;
    let index = guard.as_mut().ok_or("Arşiv hazırlanıyor. Tekrar dene.")?;
    index.refresh();
    let filter = Filter {
        all,
        dir,
        connection: settings.filter,
        model: (!settings.model.is_empty()).then_some(settings.model),
        ..Default::default()
    };
    let mut report = huddlemux_core::allowance::Dashboard::read(index, &filter, settings.days);
    drop(guard);
    report.merge(&settings.report.cards);
    Ok(report)
}
/// Starts the provider and asks it who it is. This sends no message.
pub fn diagnose(
    c: Connection,
    dir: PathBuf,
    action: &crate::probes::Probe,
) -> Result<crate::probes::Found, String> {
    use crate::probes::{Found, Probe};
    let chat = Chat::at(c, dir, None)?;
    let Some(profile) = c.profile() else {
        huddlemux_core::subscription::check(&chat)?;
        let version = system::version(c.provider(), &chat.cwd);
        return Ok(Found {
            version: version.unwrap_or_default(),
            words: "Abonelik girişi doğrulandı.".into(),
        });
    };
    let mut sink = huddlemux_core::engine::Probe::new(&chat);
    let mut acp = huddlemux_core::acp::Client::initialize(profile, &chat.cwd, &mut sink)?;
    // The rest of the text is for the terminal.
    let status = acp.status();
    let version = status.split(" · ").next().unwrap_or_default().to_owned();
    let words = match action {
        Probe::Sync(all) => match acp.sync(*all, &mut sink)? {
            0 => "Yeni oturum yok.".into(),
            n => format!("{n} oturum yenilendi."),
        },
        _ => "Bağlantı hazır. Program, hesabın türünü bildirmiyor.".into(),
    };
    Ok(Found { version, words })
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::model::{Log, Provider};

    #[test]
    fn a_single_run_of_codex_exec_is_already_automatic() {
        let log = |provider, id: &str, program| {
            let mut log = Log::empty(provider);
            (log.id, log.program) = (id.to_owned(), program);
            log
        };
        let logs = [
            log(Provider::Codex, "lone-exec-run", true),
            log(Provider::Codex, "typed-by-hand", false),
            log(Provider::Claude, "lone-claude-run", true),
        ];
        let sessions: Vec<_> = logs
            .iter()
            .map(|log| Session {
                log,
                label: "",
                last: 0,
                agents: 0,
                partial: false,
                usage: Default::default(),
                period: Default::default(),
            })
            .collect();
        let found: Vec<_> = series(&sessions).into_iter().collect();
        assert_eq!(found, [format!("{}:lone-exec-run", logs[0].connection)]);
    }
}
