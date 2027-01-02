use crate::connection::{Connection, Source};
use crate::{
    accounts::Account,
    fork::Fork,
    index::{Session, Stats},
    json,
    mode::Mode,
    model::{Provider, clean, safe_id},
    picture::Named,
    quota::Quota,
};
use std::{
    borrow::Cow,
    env,
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

mod context;
pub(crate) mod narration;

#[derive(Clone, Debug, Default)]
pub(crate) struct AcpChoice {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Chat {
    pub last_diff: Option<std::sync::Arc<crate::git::opinion::Proof>>,
    pub connection: Connection,
    /// Whose sign-in of the assistant it uses.
    pub account: Account,
    pub cwd: PathBuf,
    pub id: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub(crate) acp_choice: AcpChoice,
    pub thinking: crate::progress::Detail,
    pub stats: Stats,
    pub context: Option<u64>,
    pub capacity: Option<u64>,
    pub quota: Option<Quota>,
    pub remote: Option<String>,
    pub native: Option<String>,
    /// Per-chat preference supplied by the desktop. None preserves provider defaults.
    /// The window that the program is asked for, in its own numbers (`context_size`). What it
    /// really has stands in `capacity`.
    pub requested_window: Option<u64>,
    pub subagent_limit: Option<std::num::NonZeroU8>,
    /// The user wants no sub-agents at all, see `subagents`.
    pub no_agents: bool,
    /// Who does the work that its assistant hands out.
    pub hands: crate::hands::Choice,
    /// It is itself such a sub-agent, and no chat that the user has begun. This is the folder
    /// of the chat for which it works.
    pub(crate) hired: Option<PathBuf>,
    pub background: bool,
    /// A window shows what the user could write next, if the assistant offers that by itself.
    pub suggests: bool,
    /// How freely Codex or Claude Code may work from the next message on.
    pub mode: Mode,
    /// The next message only asks for a plan.
    pub plan: bool,
    pub source: Option<PathBuf>,
    /// Until it has a session of its own, it begins with that of another chat.
    pub fork: Option<Fork>,
    pub interrupted: bool,
    /// How the user wants to be answered, as a window over SSH has said. Without it counts
    /// what this computer keeps.
    pub persona: Option<std::sync::Arc<crate::persona::Persona>>,
    /// What the assistant has said about its settings and tool servers.
    pub(crate) told: crate::subscription::Told,
}

impl Chat {
    pub fn resume(s: &Session<'_>) -> Result<Self, String> {
        Self::snapshot(s)?.restore()
    }
    pub fn snapshot(s: &Session<'_>) -> Result<Self, String> {
        if !safe_id(&s.log.id) {
            return Err("Geçersiz oturum kimliği.".into());
        }
        let cwd = s.log.cwd.clone();
        if !cwd.is_absolute() {
            return Err(format!(
                "Proje dizini bulunamadı. {}",
                clean(&cwd.to_string_lossy())
            ));
        }
        let chat = Self {
            connection: s.log.connection,
            account: s.log.account,
            cwd,
            id: Some(s.log.id.clone()),
            model: (!s.log.model.is_empty() && validate(&s.log.model).is_ok())
                .then(|| s.log.model.clone()),
            effort: None,
            acp_choice: Default::default(),
            thinking: Default::default(),
            // Codex tells its own sum, and the sub-agents are not in it. What is missing here is
            // counted when the chat goes on (`archive::ledger::catch_up`).
            stats: if s.partial || s.log.connection == Connection::Codex && s.agents > 0 {
                Stats::default()
            } else {
                s.usage
            },
            context: if s.log.connection.profile().is_some()
                && s.log.connection != Connection::LocalAcp(crate::connection::Profile::Antigravity)
            {
                None
            } else {
                let agy = s.log.connection.profile().is_some();
                // What Claude Code says itself, for example about an error, has no tokens.
                let last = s.log.calls.iter().rev().find(|c| c.tokens.total > 0);
                // Without its log only the sums of whole turns are known of agy.
                let last = last.filter(|c| !agy || c.key.is_some());
                last.map(|c| {
                    if s.log.connection.provider() == Provider::Claude || agy {
                        c.tokens.input
                    } else {
                        c.tokens.total
                    }
                })
            },
            capacity: None,
            quota: s.log.quota.clone(),
            remote: match &s.log.source {
                Source::Remote(id) => Some(id.clone()),
                _ => None,
            },
            last_diff: None,
            native: None,
            requested_window: None,
            subagent_limit: None,
            no_agents: false,
            hands: Default::default(),
            hired: None,
            background: false,
            suggests: false,
            mode: Mode::Provider,
            plan: false,
            source: s.log.source.path().map(Path::to_path_buf).or_else(|| {
                if s.log.connection == Connection::LocalAcp(crate::connection::Profile::Antigravity)
                    && let Source::Remote(id) = &s.log.source
                {
                    antigravity_transcript(id)
                } else {
                    None
                }
            }),
            fork: None,
            interrupted: s.log.connection.api() && s.log.skipped > 0,
            persona: None,
            told: Default::default(),
        };
        Ok(chat)
    }
    pub fn restore(self) -> Result<Self, String> {
        if !self.cwd.is_dir() {
            return Err(format!(
                "Proje dizini bulunamadı. {}",
                clean(&self.cwd.to_string_lossy())
            ));
        }
        Ok(self.recall())
    }
    /// The same to read only: what was said in it can be read without the folder as well.
    pub fn recall(self) -> Self {
        let mut chat = self;
        let Some(file) = chat.source.as_deref() else {
            return chat;
        };
        tail(file, |row| {
            let p = &row["payload"];
            let level = if chat.connection.api() {
                row["effort"].text()
            } else if row["type"].text() == "turn_context" {
                p["effort"].text()
            } else if chat.connection == Connection::Claude
                && row["type"].text() == "assistant"
                && !row["isSidechain"].yes()
            {
                row["effort"].text()
            } else {
                ""
            };
            if !level.is_empty() && validate(level).is_ok() {
                chat.effort = (level != "auto").then(|| level.to_owned())
            }
            if row["type"].text() == "compacted" {
                chat.context = None;
            }
            if chat.connection == Connection::Claude {
                chat.context = context::after(row, chat.context)
            }
            if p["type"].text() == "token_count" {
                if let Some(n) = p["info"]["model_context_window"].number() {
                    chat.capacity = Some(n)
                }
                if let Some(n) = p["info"]["last_token_usage"]["total_tokens"].number() {
                    chat.context = Some(n)
                }
            }
        });
        // Claude Code does not start with a level that it does not know.
        if chat.connection == Connection::Claude
            && crate::catalog::Catalog::default().validate(&chat).is_err()
        {
            chat.effort = None
        }
        chat
    }
    pub fn new(provider: Provider, model: Option<String>) -> Result<Self, String> {
        Self::at(
            Connection::resolve(provider, None)?,
            env::current_dir().map_err(|e| e.to_string())?,
            model,
        )
    }
    pub fn at(connection: Connection, cwd: PathBuf, model: Option<String>) -> Result<Self, String> {
        if let Some(s) = &model {
            validate(s)?
        }
        Ok(Self {
            connection,
            account: Account::default(),
            cwd,
            id: None,
            model,
            effort: None,
            acp_choice: Default::default(),
            thinking: Default::default(),
            stats: Stats::default(),
            context: None,
            capacity: None,
            quota: None,
            remote: None,
            last_diff: None,
            native: None,
            requested_window: None,
            subagent_limit: None,
            no_agents: false,
            hands: Default::default(),
            hired: None,
            background: false,
            suggests: false,
            mode: Mode::Provider,
            plan: false,
            source: None,
            fork: None,
            interrupted: false,
            persona: None,
            told: Default::default(),
        })
    }
    /// The provider may resume a session with its defaults. Reapply only
    /// choices that were actually offered in this session.
    pub fn remember_acp_options(&mut self, settings: &crate::stream::Settings) {
        let current = |list: &crate::stream::OptionList| {
            list.items
                .iter()
                .find(|(id, _)| !id.is_empty() && *id == list.current)
                .map(|(id, _)| id.clone())
        };
        self.acp_choice = AcpChoice {
            model: current(&settings.model),
            effort: current(&settings.effort),
            mode: current(&settings.mode),
        };
    }
    /// The own mode of its agent that this chat had in an earlier connection. What was picked
    /// in this one counts more.
    pub(crate) fn had_mode(&mut self, id: &str) {
        let known = self.connection.profile().is_some() && (1..=256).contains(&id.len());
        if known && self.acp_choice.mode.is_none() {
            self.acp_choice.mode = Some(id.into())
        }
    }
    pub fn select(&mut self, model: Option<String>, effort: Option<String>) -> Result<(), String> {
        if self.connection.profile().is_some() {
            self.acp_choice.model = model.clone().filter(|m| m != "auto");
            self.acp_choice.effort = effort.clone().filter(|m| m != "auto");
        }
        if let Some(m) = model {
            validate(&m)?;
            self.model = (m != "auto").then_some(m);
            self.capacity = None;
            self.context = None;
        }
        if let Some(e) = effort {
            validate(&e)?;
            let (level, ultra) = crate::catalog::parts(&e);
            self.effort = crate::catalog::join(level, ultra);
        }
        Ok(())
    }
    /// What counts of `mode` and `plan`. A background chat only reads, whatever
    /// they say.
    pub(crate) fn rights(&self) -> (Mode, bool) {
        if self.background {
            Default::default()
        } else {
            (self.mode, self.plan)
        }
    }
    /// Whoever uses a chat from afar picks these with each message. What was picked
    /// before counts no longer.
    pub(crate) fn restrain(&mut self) {
        (self.mode, self.plan) = Default::default()
    }
    pub fn provider_name(&self) -> String {
        if self.connection.api() {
            format!("{} API", self.connection.provider().api_name())
        } else {
            self.connection.provider().to_string()
        }
    }
    pub fn options(&mut self, args: &[String]) -> Result<(), String> {
        if args.is_empty() {
            return Ok(());
        }
        let flag = match self.connection.provider() {
            Provider::Acp(_) => return Err("ACP ek argüman kabul etmiyor.".into()),
            Provider::Codex => "--profile",
            Provider::Claude => "--agent",
        };
        if self.connection.api() || args.len() != 2 || args[0] != flag {
            return Err(format!(
                "Abonelik bağlantısı için yalnızca -- {flag} AD destekleniyor."
            ));
        }
        validate(&args[1])?;
        self.native = Some(args[1].clone());
        Ok(())
    }
    pub fn model_name(&self) -> &str {
        self.model.as_deref().unwrap_or_else(|| {
            if self.connection.api() {
                crate::api::default_model(self.connection.provider())
            } else {
                "otomatik"
            }
        })
    }
    pub fn description(&self) -> String {
        let name = if self.connection.api() {
            format!("{} API", self.connection.provider().api_name())
        } else {
            let whose = match self.account.usual() {
                true => String::new(),
                false => {
                    let shelf = crate::accounts::Shelf::here().ok();
                    let name = shelf.and_then(|s| s.name(self.connection.provider(), self.account));
                    format!(" · {}", name.unwrap_or_else(|| "bilinmeyen hesap".into()))
                }
            };
            format!(
                "{}{whose} · {}",
                self.connection.provider(),
                self.connection.kind()
            )
        };
        format!(
            "HUDDLEMUX  /  {name}  ·  {}  ·  {}\n  {}",
            format_args!(
                "{}  ·  effort {}  ·  thinking {}",
                clean(self.model_name()),
                self.effort.as_deref().unwrap_or("auto"),
                self.thinking.name()
            ),
            self.id.as_deref().unwrap_or("yeni konuşma"),
            clean(&self.cwd.to_string_lossy())
        )
    }
}
pub fn validate(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 150
        || value.starts_with('-')
        || value.chars().any(char::is_control)
    {
        Err("Geçersiz model, profil veya ajan adı.".into())
    } else {
        Ok(())
    }
}

/// So much of the end of a log is read for its last messages.
const TAIL: u64 = 2 * 1024 * 1024;
/// Whether that is not all of it.
pub fn longer(file: &Path) -> bool {
    file.metadata().is_ok_and(|log| log.len() > TAIL)
}
/// The last lines of a log. None of one that cannot be read.
fn end(file: &Path) -> Vec<u8> {
    let read = || {
        let mut reader = BufReader::new(File::open(crate::storage::ready(file)?)?);
        if reader.get_ref().metadata()?.len() > TAIL {
            reader.seek(SeekFrom::End(-(TAIL as i64)))?;
            reader.skip_until(b'\n')?;
        }
        let mut lines = Vec::new();
        reader.read_to_end(&mut lines)?;
        std::io::Result::Ok(lines)
    };
    read().unwrap_or_default()
}
fn rows(lines: &[u8]) -> impl Iterator<Item = json::Value<'_>> {
    lines.split(|&b| b == b'\n').filter_map(json::parse)
}
fn tail(file: &Path, mut visit: impl FnMut(&json::Value<'_>)) {
    rows(&end(file)).for_each(|v| visit(&v))
}
/// One visible message of a conversation log. `at` is the provider's own
/// time in Unix seconds; None when the log has none (never guessed).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub user: bool,
    pub text: String,
    pub at: Option<i64>,
    /// How many pictures went with it.
    pub pictures: usize,
    /// Where the log can be cut after it. See `fork::mark`.
    pub mark: Option<String>,
}
/// How Claude Code begins the summary that takes the place of a conversation once its
/// context is full. It stands in the log as a message of the user.
pub(crate) const RECAP: &str = "This session is being continued from a previous conversation";
/// The program wrote this message of the user, to go on after a full context. Only the
/// text tells it: older programs on another computer hand over nothing else.
pub fn recap(text: &str) -> bool {
    if !text.starts_with('<') {
        return text.starts_with(RECAP);
    }
    // A note about what others wrote can stand before it, in a tag of its own.
    let end = text.char_indices().nth(2048).map_or(text.len(), |(i, _)| i);
    let head = &text[..end];
    head.lines().any(|line| line.starts_with(RECAP))
}
/// It writes each message once. The others repeat one in several records.
pub(crate) const ONCE: Provider = Provider::Acp(crate::connection::Profile::Antigravity);
pub fn excerpt(file: &Path, api: bool, provider: Provider) -> Vec<(bool, String)> {
    last(file, api, provider, |_| ())
}
/// The last messages of a log. `before` gets those that stand before them, as far as they
/// were read.
pub fn last(
    file: &Path,
    api: bool,
    provider: Provider,
    mut before: impl FnMut((bool, String)),
) -> Vec<(bool, String)> {
    let mut lines = std::collections::VecDeque::new();
    let mut push = |user: bool, text: &str, _: Option<i64>| {
        let text = crate::model::safe(text);
        let text = text.trim_matches('\n');
        let again = provider != ONCE && lines.back().is_some_and(|(u, t)| *u == user && t == text);
        if text.trim().is_empty() || again {
            return;
        }
        while lines.len() >= 12 {
            lines.pop_front().into_iter().for_each(&mut before)
        }
        // end() already bounds the input. Cutting in the middle of a message
        // splits Markdown tables and makes duplicate provider events look distinct.
        lines.push_back((user, text.to_owned()));
    };
    // Antigravity cuts long messages in this log and has them whole in one beside it.
    let whole = crate::archive::restored(file, provider, end(file));
    rows(&whole).for_each(|v| message(&v, api, provider, &mut push));
    lines.into_iter().collect()
}
fn plausible(at: &i64) -> bool {
    crate::time::plausible(*at)
}
/// When a provider wrote a record, if it says so in a way that can be true.
pub(crate) fn logged(v: &json::Value<'_>) -> Option<i64> {
    let raw = v["timestamp"].text();
    let raw = if raw.is_empty() {
        v["created_at"].text()
    } else {
        raw
    };
    crate::time::parse(raw).filter(plausible)
}
/// Where agy keeps the logs of its chats.
fn antigravity_brain() -> Option<PathBuf> {
    let set = std::env::var_os("HUDDLEMUX_AGY_BRAIN").filter(|v| !v.is_empty());
    set.map(PathBuf::from).or_else(|| {
        let home = PathBuf::from(crate::model::home()?);
        Some(home.join(".gemini").join("antigravity-cli").join("brain"))
    })
}
/// Whether the log of an Antigravity chat has no question. A session is there as soon as its
/// models were looked at. Without the folder of the logs nobody can tell.
pub(crate) fn antigravity_unasked(log: Option<&Path>) -> bool {
    let Some(log) = log else {
        return antigravity_brain().is_some_and(|dir| dir.is_dir());
    };
    let Ok(file) = std::fs::File::open(log) else {
        return false;
    };
    let mark = b"\"USER_INPUT\"";
    let mut lines = std::io::BufRead::split(std::io::BufReader::new(file), b'\n');
    !lines.any(|line| line.map_or(true, |line| line.windows(mark.len()).any(|w| w == mark)))
}
/// The first thing that the user said in an Antigravity chat, by its log.
pub(crate) fn antigravity_first(log: &Path) -> Option<String> {
    let lines = std::io::BufRead::split(
        std::io::BufReader::new(std::fs::File::open(log).ok()?),
        b'\n',
    );
    lines.map_while(Result::ok).find_map(|line| {
        let row = json::parse(&line)?;
        if row["type"].text() != "USER_INPUT" {
            return None;
        }
        let (_, text) = told(true, antigravity_user_text(row["content"].text()))?;
        (!text.is_empty()).then(|| text.into_owned())
    })
}
/// On-disk transcript file written by Antigravity CLI for a conversation ID, if present.
pub fn antigravity_transcript(remote: &str) -> Option<PathBuf> {
    if remote.is_empty()
        || !remote
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    let path = antigravity_brain()?
        .join(remote)
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    path.is_file().then_some(path)
}
/// Extracts the user's message body from an Antigravity `USER_INPUT` record.
pub(crate) fn antigravity_user_text(raw: &str) -> &str {
    if let Some((_, rest)) = raw.split_once("<USER_REQUEST>") {
        // The end is missing where agy has cut a long message in its log.
        let body = rest.split_once("</USER_REQUEST>");
        return crate::persona::unframed(body.map_or(rest, |(body, _)| body).trim());
    }
    let body = raw
        .split_once("<ADDITIONAL_METADATA>")
        .map_or(raw, |(head, _)| head);
    let body = body
        .split_once("<SYSTEM_MESSAGE>")
        .map_or(body, |(head, _)| head);
    crate::persona::unframed(body.trim())
}
/// What agy has written down when its context was full. It stands in the log among notes for
/// the model. It is told like the summary of Claude Code, which every window knows.
pub(crate) fn antigravity_summary(raw: &str) -> Option<String> {
    let (_, rest) = raw.split_once("<summary>")?;
    let summary = rest.rfind("</summary>").map_or(rest, |end| &rest[..end]);
    let summary = summary.trim();
    (!summary.is_empty()).then(|| format!("{RECAP} that ran out of context.\n\n{summary}"))
}
/// Whose message a record of Claude Code is: the user's or not. None for what
/// belongs to no message of the main conversation.
pub(crate) fn speaker(v: &json::Value<'_>) -> Option<bool> {
    if v["isMeta"].yes() || v["isSidechain"].yes() {
        return None;
    }
    match v["type"].text() {
        "user" => Some(true),
        "assistant" => Some(false),
        "attachment" if sent_along(v) => Some(true),
        _ => None,
    }
}
/// What the user wrote while Claude Code was working. It goes into the running answer and is
/// logged as an attachment, as is news of tasks and what other sessions send.
pub(crate) fn sent_along(v: &json::Value<'_>) -> bool {
    let sent = &v["attachment"];
    let from = sent["origin"]["kind"].text();
    // Older versions do not say who wrote it. Others begin with a tag of their own.
    let words = match &sent["prompt"] {
        json::Value::Array(parts) => parts.first().map_or("", |part| part["text"].text()),
        text => text.text(),
    };
    let own = from == "human" || from.is_empty() && !words.trim_start().starts_with('<');
    v["type"].text() == "attachment"
        && sent["type"].text() == "queued_command"
        && matches!(sent["commandMode"].text(), "" | "prompt")
        && !sent["isMeta"].yes()
        && own
}
/// The text or the parts of a message in a log of Claude Code.
pub(crate) fn content<'v>(v: &'v json::Value<'v>) -> &'v json::Value<'v> {
    match v["type"].text() {
        "attachment" => &v["attachment"]["prompt"],
        _ => &v["message"]["content"],
    }
}
/// The pictures that went with the message of the user in this record.
pub(crate) fn pictures<'v>(
    v: &'v json::Value<'v>,
    api: bool,
    provider: Provider,
) -> Vec<Named<'v>> {
    let p = &v["payload"];
    let content = match provider {
        _ if api => return Vec::new(),
        Provider::Acp(crate::connection::Profile::Antigravity)
            if v["type"].text() == "USER_INPUT" =>
        {
            // It keeps a copy of its own of every file that went with a message.
            let media = v["media"].items().iter();
            return media
                .filter(|m| m["mime_type"].text().starts_with("image/"))
                .map(|m| Named::Path(m["uri"].text()))
                .collect();
        }
        Provider::Codex if v["type"].text() != "event_msg" => return Vec::new(),
        Provider::Codex if p["type"].text() == "user_message" => {
            let web = p["images"].items().iter();
            let own = p["local_images"].items().iter();
            return web
                .map(|at| Named::Address(at.text()))
                .chain(own.map(|at| Named::Path(at.text())))
                .collect();
        }
        Provider::Codex if p["item"]["type"].text() == "UserMessage" => &p["item"]["content"],
        Provider::Claude if speaker(v) == Some(true) => content(v),
        _ => return Vec::new(),
    };
    let picture = |p: &'v json::Value<'v>| {
        let source = &p["source"];
        match p["type"].text() {
            "local_image" => Some(Named::Path(p["path"].text())),
            "image" if source["type"].text() == "base64" => {
                Some(Named::Data(source["data"].text()))
            }
            "image" if provider == Provider::Claude => Some(Named::Address(source["url"].text())),
            "image" => Some(Named::Address(p["image_url"].text())),
            _ => None,
        }
    };
    content.items().iter().filter_map(picture).collect()
}
/// What the model of Codex got of the pictures of the next message.
pub(crate) fn copies<'v>(v: &'v json::Value<'v>) -> Vec<Named<'v>> {
    let p = &v["payload"];
    if v["type"].text() != "response_item" || p["role"].text() != "user" {
        return Vec::new();
    }
    let parts = p["content"].items().iter();
    let parts = parts.filter(|p| p["type"].text() == "input_image");
    parts
        .map(|p| Named::Address(p["image_url"].text()))
        .collect()
}
pub fn message(
    v: &json::Value<'_>,
    api: bool,
    provider: Provider,
    mut push: impl FnMut(bool, &str, Option<i64>),
) {
    if api {
        // One journal row per exchange, written after the answer: the
        // question has no time of its own.
        push(true, v["user"].text(), None);
        push(
            false,
            v["assistant"].text(),
            v["at"].number::<i64>().filter(plausible),
        );
        return;
    }
    let at = logged(v);
    let mut push = |user: bool, text: &str| push(user, text, at);
    if provider == Provider::Acp(crate::connection::Profile::Antigravity) {
        match v["type"].text() {
            "USER_INPUT" => {
                let text = antigravity_user_text(v["content"].text());
                if !text.is_empty() {
                    push(true, text)
                }
            }
            "CHECKPOINT" => {
                if let Some(text) = antigravity_summary(v["content"].text()) {
                    push(true, &text)
                }
            }
            "PLANNER_RESPONSE" => {
                let text = v["content"].text().trim();
                if !text.is_empty() {
                    push(false, text)
                }
            }
            _ => {}
        }
        return;
    }
    if provider == Provider::Codex {
        let p = &v["payload"];
        if v["type"].text() != "event_msg" {
            return;
        }
        match p["type"].text() {
            "user_message" => push(true, p["message"].text()),
            "agent_message" if p["phase"].text() != "commentary" => {
                push(false, p["message"].text())
            }
            "item_completed" => {
                let item = &p["item"];
                let user = match item["type"].text() {
                    "UserMessage" => true,
                    "AgentMessage" if item["phase"].text() == "final_answer" => false,
                    _ => return,
                };
                let content = item["content"].items();
                if content.len() == 1 {
                    push(user, content[0]["text"].text())
                } else {
                    let text = content.iter().map(|p| p["text"].text()).collect::<String>();
                    push(user, &text)
                }
            }
            _ => {}
        }
    } else if let Some(user) = speaker(v) {
        let content = content(v);
        let texts = content.items().iter();
        let texts = texts.filter_map(|part| match part["type"].text() {
            "text" => Some(part["text"].text()),
            _ => narration::logged(v, part),
        });
        for text in [content.text()].into_iter().chain(texts) {
            // Of what the program wrote in the place of the user only the summary is shown.
            if injected(v) && !recap(text) {
                continue;
            }
            if let Some((user, text)) = told(user, text) {
                push(user, &text)
            }
        }
    }
}
/// Written by Claude Code in the place of the user or the assistant, and marked so: the
/// summary after a compaction, the news of a finished background task, and the answer that
/// it puts after a stopped turn when the chat goes on in a new process.
pub(crate) fn injected(row: &json::Value<'_>) -> bool {
    let filler = || {
        let mut parts = content(row).items().iter();
        row["message"]["model"].text() == "<synthetic>"
            && parts.any(|part| part["text"].text() == "No response requested.")
    };
    // Claude Code keeps no origin of what Huddlemux itself says in the place of the user.
    let news = || {
        let content = content(row);
        let first = content.items().first();
        let text = first.map_or(content.text(), |part| part["text"].text());
        text.starts_with(crate::hands::NEWS)
    };
    row["isCompactSummary"].yes()
        || row["origin"]["kind"].text() == "task-notification"
        || filler()
        || news()
}
/// Claude Code writes this in the place of the user where a turn was stopped.
pub(crate) fn stopped(text: &str) -> bool {
    matches!(
        text.trim(),
        "[Request interrupted by user]" | "[Request interrupted by user for tool use]"
    )
}
/// Who says a text of a Claude Code log, and how. The log has no place of its own for what a
/// command has printed or that a turn was stopped, so both stand there as if the user had
/// written them.
pub(crate) fn told(user: bool, text: &str) -> Option<(bool, Cow<'_, str>)> {
    if !user {
        return Some((user, text.into()));
    }
    if stopped(text) {
        return None;
    }
    let words = words(text)?;
    match printed(text) {
        Some(output) => (!output.is_empty()).then(|| (false, output.into())),
        None => Some((user, words)),
    }
}
/// What a command has printed that the user typed in Claude Code.
fn printed(text: &str) -> Option<String> {
    const TAGS: [&str; 4] = [
        "local-command-stdout",
        "local-command-stderr",
        "bash-stdout",
        "bash-stderr",
    ];
    let begins = |tag: &&&str| text.strip_prefix('<').is_some_and(|t| t.starts_with(**tag));
    TAGS.iter().find(begins)?;
    let parts = TAGS.iter().filter_map(|tag| within(text, tag));
    let parts = parts.map(crate::jobs::bare).map(|s| s.trim().to_owned());
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    Some(parts.join("\n"))
}
/// A text of a Claude Code log as somebody would say it. None for what Claude Code itself
/// writes there when its model is changed: nobody has typed that.
pub(crate) fn words(text: &str) -> Option<Cow<'_, str>> {
    let tags = [
        "<command-name>/model</command-name>",
        "<local-command-stdout>Set model to ",
    ];
    if tags.iter().any(|tag| text.starts_with(tag)) {
        return None;
    }
    Some(command(text).map_or(text.into(), Cow::from))
}
/// Whether the user typed a command in Claude Code, such as `/code-review`.
pub(crate) fn commands(text: &str) -> bool {
    text.starts_with("<command-")
}
/// The parts of a command stand between tags in the log.
fn command(text: &str) -> Option<String> {
    if text.starts_with("<bash-input>") {
        return Some(format!("!{}", within(text, "bash-input")?));
    }
    let name = within(text, "command-name").filter(|name| commands(text) && !name.is_empty())?;
    let words = within(text, "command-args").unwrap_or_default();
    Some(format!("{name} {words}").trim_end().to_owned())
}
fn within<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("<{tag}>"))?;
    Some(rest.split_once(&format!("</{tag}>"))?.0.trim())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_of_an_earlier_connection_never_replaces_one_that_was_picked_since() {
        let agy = Connection::LocalAcp(crate::connection::Profile::Antigravity);
        let mut chat = Chat::at(agy, "/".into(), None).unwrap();
        chat.had_mode("");
        assert_eq!(chat.acp_choice.mode, None);
        chat.had_mode("accept-edits");
        chat.had_mode("auto");
        assert_eq!(chat.acp_choice.mode.as_deref(), Some("accept-edits"));
        let mut claude = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        claude.had_mode("auto");
        assert_eq!(claude.acp_choice.mode, None);
    }

    #[test]
    fn a_summary_of_the_program_is_no_message_of_the_user() {
        let words = format!("{RECAP} that ran out of context.\n\nÖzet");
        assert!(recap(&words));
        assert!(recap(&format!(
            "<artifact-content/>\nBaşkaları yazdı.\n{words}"
        )));
        // The user can quote it.
        for text in [
            format!("Bu ne demek: {words}"),
            format!("Bak\n{words}"),
            "<b>".into(),
        ] {
            assert!(!recap(&text), "{text}")
        }
    }
    #[test]
    fn a_change_of_the_model_is_no_message() {
        let row = |text: &str| {
            let text = json::quote(text);
            format!(r#"{{"type":"user","message":{{"role":"user","content":{text}}}}}"#)
        };
        let command = "<command-name>/model</command-name>\n            <command-message>model</command-message>\n            <command-args>opus</command-args>";
        for text in [
            command,
            "<local-command-stdout>Set model to opus</local-command-stdout>",
        ] {
            assert!(read(&row(text), false, Provider::Claude).is_empty());
        }
        // Another one is shown as it was typed.
        let skill = "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>src çok dikkatli</command-args>";
        let clear = "<command-name>/clear</command-name>\n <command-message>clear</command-message>\n <command-args></command-args>";
        for (text, typed) in [(skill, "/review src çok dikkatli"), (clear, "/clear")] {
            assert_eq!(read(&row(text), false, Provider::Claude)[0].text, typed);
        }
        for text in ["Modeli değiştir", "<b>Soru</b>", "/model"] {
            let read = read(&row(text), false, Provider::Claude);
            assert_eq!((read.len(), read[0].text.as_str()), (1, text));
        }
    }
    #[test]
    fn what_the_program_wrote_is_no_message_of_the_user() {
        let row = |text: &str, more: &str| {
            let text = json::quote(text);
            let row = format!(
                r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"text","text":{text}}}]}}{more}}}"#
            );
            read(&row, false, Provider::Claude)
        };
        // The news of a background task, and where a turn was stopped.
        let news = "<task-notification>\n<task-id>b1</task-id>\n</task-notification>";
        let origin = r#","origin":{"kind":"task-notification"}"#;
        assert!(row(news, origin).is_empty());
        let own = format!("{} Tell the user", crate::hands::NEWS);
        assert!(row(&own, "").is_empty());
        for text in [
            "[Request interrupted by user]",
            "[Request interrupted by user for tool use]",
            "<local-command-stdout></local-command-stdout>",
        ] {
            assert!(row(text, "").is_empty(), "{text}");
        }
        assert_eq!(
            row(&format!("{RECAP}. Özet"), r#","isCompactSummary":true"#).len(),
            1
        );
        // Stands after a stopped turn when the chat goes on in a new process.
        let filler = |model: &str| {
            let row = format!(
                r#"{{"type":"assistant","message":{{"model":"{model}","content":[{{"type":"text","text":"No response requested."}}]}},"isApiErrorMessage":false}}"#
            );
            read(&row, false, Provider::Claude).len()
        };
        assert_eq!((filler("<synthetic>"), filler("claude-haiku-5-5")), (0, 1));
        // What a command has printed is still there, as an answer.
        for (text, user, told) in [
            (
                "<local-command-stdout>Total cost: \u{1b}[1m$0.12\u{1b}[0m</local-command-stdout>",
                false,
                "Total cost: $0.12",
            ),
            (
                "<bash-stdout>a.rs</bash-stdout><bash-stderr>yok</bash-stderr>",
                false,
                "a.rs\nyok",
            ),
            ("<bash-input>ls src</bash-input>", true, "!ls src"),
            (
                "[Request interrupted by user] ne demek?",
                true,
                "[Request interrupted by user] ne demek?",
            ),
        ] {
            let read = row(text, "");
            assert_eq!(
                (read.len(), read[0].user, read[0].text.as_str()),
                (1, user, told)
            );
        }
    }

    #[test]
    fn a_chat_begins_with_the_settings_of_the_user_and_goes_back_to_them() {
        let mut chat = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        assert_eq!((chat.mode, chat.plan), (Mode::Provider, false));
        (chat.mode, chat.plan) = (Mode::Full, true);
        chat.restrain();
        assert_eq!((chat.mode, chat.plan), (Mode::Provider, false));
    }

    #[test]
    fn a_reopened_claude_chat_keeps_the_effort_of_its_last_answer() {
        let dir = env::temp_dir();
        let file = dir.join(format!("hmux-effort-{}.jsonl", std::process::id()));
        let row = |effort: &str, side: bool| {
            format!(
                r#"{{"isSidechain":{side},"message":{{"model":"claude-opus-5-6","role":"assistant","content":[]}},"type":"assistant","effort":"{effort}"}}"#
            )
        };
        // What Claude Code writes itself, for example about an error, names none.
        let own = r#"{"isSidechain":false,"message":{"model":"<synthetic>","content":[]},"type":"assistant"}"#;
        let asked = r#"{"type":"user","effort":"low","message":{"role":"user","content":"Soru"}}"#;
        for (rows, effort) in [
            (vec![row("high", false), row("max", false)], Some("max")),
            (
                vec![row("max", false), own.into(), asked.into()],
                Some("max"),
            ),
            (vec![row("max", false), row("low", true)], Some("max")),
            // A level that Claude Code does not start with.
            (vec![row("turbo", false)], None),
            (vec![own.into()], None),
        ] {
            std::fs::write(&file, rows.join("\n") + "\n").unwrap();
            let mut chat = Chat::at(Connection::Claude, dir.clone(), None).unwrap();
            chat.model = Some("claude-opus-5-6".into());
            chat.source = Some(file.clone());
            assert_eq!(
                chat.restore().unwrap().effort.as_deref(),
                effort,
                "{rows:?}"
            );
        }
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_background_chat_only_reads_whatever_was_picked() {
        let mut chat = Chat::at(Connection::Codex, "/".into(), None).unwrap();
        (chat.mode, chat.plan) = (Mode::Full, true);
        assert_eq!(chat.rights(), (Mode::Full, true));
        chat.background = true;
        assert_eq!(chat.rights(), (Mode::Provider, false));
    }

    fn read(row: &str, api: bool, provider: Provider) -> Vec<Message> {
        let v = json::parse(row.as_bytes()).unwrap();
        let mut out = Vec::new();
        // Callers drop empty texts (Claude passes the string form first).
        message(&v, api, provider, |user, text, at| {
            if !text.is_empty() {
                out.push(Message {
                    user,
                    text: text.into(),
                    at,
                    ..Default::default()
                })
            }
        });
        out
    }

    #[test]
    fn message_reads_provider_times_without_guessing() {
        let at = crate::time::parse("2026-12-21T07:40:00Z");
        let codex = [
            r#"{"timestamp":"2026-12-21T07:40:00.123Z","type":"event_msg","payload":{"type":"user_message","message":"Soru"}}"#,
            r#"{"timestamp":"2026-12-21T07:40:00.123Z","type":"event_msg","payload":{"type":"agent_message","message":"Yanıt"}}"#,
            r#"{"timestamp":"2026-12-21T07:40:00.123Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","phase":"final_answer","content":[{"text":"Son"}]}}}"#,
        ];
        for row in codex {
            let m = read(row, false, Provider::Codex);
            assert_eq!(m.len(), 1, "{row}");
            assert_eq!(m[0].at, at, "{row}");
        }
        let claude = [
            r#"{"type":"user","timestamp":"2026-12-21T10:40:00+03:00","message":{"content":"Soru"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-21T07:40:00.5Z","message":{"content":[{"type":"text","text":"Yanıt"}]}}"#,
        ];
        for row in claude {
            let m = read(row, false, Provider::Claude);
            assert_eq!(m.len(), 1, "{row}");
            assert_eq!(m[0].at, at, "{row}");
        }
        // No time, or one that does not parse, stays unknown.
        for row in [
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"Soru"}}"#,
            r#"{"timestamp":"dün","type":"event_msg","payload":{"type":"user_message","message":"Soru"}}"#,
            r#"{"timestamp":"0000-01-01T00:00:00Z","type":"event_msg","payload":{"type":"user_message","message":"Soru"}}"#,
        ] {
            assert_eq!(read(row, false, Provider::Codex)[0].at, None, "{row}");
        }
        // One API journal row per exchange, written after the answer: only
        // the answer has a time of its own.
        let api = read(
            r#"{"at":1798000000,"user":"Soru","assistant":"Yanıt"}"#,
            true,
            Provider::Codex,
        );
        assert_eq!((api[0].user, api[0].at), (true, None));
        assert_eq!((api[1].user, api[1].at), (false, Some(1_798_000_000)));
        for bad in ["-5", "99999999999999", "1.5e9", "\"1798000000\""] {
            let row = format!(r#"{{"at":{bad},"user":"Soru","assistant":"Yanıt"}}"#);
            assert_eq!(read(&row, true, Provider::Codex)[1].at, None, "{bad}");
        }
    }
}
