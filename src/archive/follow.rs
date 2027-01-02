//! The log of a chat that another program writes to, most often Claude Code or
//! Codex in a terminal. Both write a text only when it is complete, so it comes
//! in sections and not letter by letter.
use super::{
    Archive, RECORD_LIMIT, SCANNED, WINDOW,
    crew::Crew,
    story::{Entry, Reader, head, injected},
    whole::Whole,
};
use crate::{
    agents::Agent,
    chat::{self, Chat},
    json::{self, Value},
    model::Provider,
    time,
};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// A turn that is silent for so long was cut off with its terminal. Real ones
/// have been quiet for more than ten minutes.
pub const SILENCE: i64 = 30 * 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Runs,
    Done,
    /// The provider recorded an interruption.
    Stopped,
    /// Nobody has written its end.
    Lost,
}
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    /// New entries, and steps of which more is known now.
    pub fresh: Vec<Entry>,
    pub state: State,
    /// When the last row was logged, in Unix seconds.
    pub last: Option<i64>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Same,
    News(News),
    /// The log was written anew. What was read before does not count.
    Anew,
}

/// What a row says about the turn it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sign {
    Begins,
    /// The user typed a command. It may run the assistant or not.
    Command,
    Goes,
    Ends(State),
}

pub struct Follow {
    path: PathBuf,
    chat: Chat,
    /// The first record of the log.
    head: Vec<u8>,
    /// Everything before it was read.
    at: u64,
    /// The length of the log at the last look.
    len: u64,
    reader: Reader,
    state: State,
    last: Option<i64>,
    /// Nobody was told yet that a turn runs.
    first: bool,
    /// What is written now belongs to a turn that is shown already.
    deaf: bool,
    /// When the last question was asked, or a command that made the assistant work.
    asked: Option<i64>,
    /// When a command was typed of which nobody knows yet whether it does.
    typed: Option<i64>,
    crew: Option<Crew>,
    whole: Option<Whole>,
}
impl Follow {
    /// Follows the log of Claude Code or Codex: from the beginning of the turn
    /// that runs, else from the end.
    pub fn open(path: &Path, chat: &Chat) -> io::Result<Self> {
        let mut log = Archive::new(path, chat, "")?;
        let found = Found::look(&mut log)?;
        let head = head(&mut log)?;
        let mut crew = Crew::beside(path, chat, &head);
        if let Some(crew) = &mut crew {
            crew.recall(&mut log, found.whole)
        }
        let begun = crew.as_ref().is_some_and(Crew::needs_start);
        let mut follow = Self {
            path: path.to_owned(),
            chat: chat.clone(),
            reader: Reader::within(chat, &head),
            head,
            at: found.whole,
            len: found.whole,
            state: found.state,
            last: found.last,
            first: false,
            deaf: false,
            asked: begun.then(|| asked(&mut log, found.whole)).flatten(),
            typed: None,
            crew,
            whole: Whole::beside(path, chat.connection.provider()),
        };
        if follow.state == State::Runs && follow.silent() {
            follow.state = State::Lost
        }
        if follow.state == State::Runs {
            follow.at = found.from.unwrap_or(found.whole);
            follow.first = true
        }
        Ok(follow)
    }
    /// The same from the next turn on, after one that Ortak has run itself: the
    /// end of that may still be on its way to the disk.
    pub fn behind(path: &Path, chat: &Chat) -> io::Result<Self> {
        let follow = Self::open(path, chat)?;
        Ok(Self {
            at: follow.len,
            state: State::Done,
            first: false,
            deaf: true,
            ..follow
        })
    }
    /// What comes from here on is told by `read`.
    pub fn at(&self) -> u64 {
        self.at
    }
    pub fn runs(&self) -> bool {
        self.state == State::Runs
    }
    /// The sub-agents that worked since the last question, when there is news of
    /// one. They can go on after the turn has ended.
    pub fn crew(&mut self) -> Option<Vec<Agent>> {
        let crew = self.crew.as_mut().filter(|_| !self.deaf);
        crew?.read(self.asked)
    }
    /// One of them, by its number.
    pub fn member(&self, number: u64) -> Option<&Agent> {
        self.crew.as_ref()?.member(number)
    }
    /// The folders in which something still works that a command of the chat has started.
    pub fn places_apart(&self) -> Vec<PathBuf> {
        let crew = self.crew.as_ref();
        crew.map(Crew::places_apart).unwrap_or_default()
    }
    /// Asks only for the length of the log while nothing was added to it.
    pub fn read(&mut self) -> io::Result<Look> {
        let len = fs::metadata(&self.path)?.len();
        if len < self.at {
            return Ok(Look::Anew);
        }
        let first = std::mem::take(&mut self.first);
        let before = (self.state, self.last);
        let mut fresh = Vec::new();
        if len != self.len || first {
            let mut file = File::open(&self.path)?;
            while let Some((bytes, next)) = grown(&mut file, self.at, len)? {
                let bytes = match &mut self.whole {
                    Some(whole) => whole.restore(bytes),
                    None => bytes,
                };
                for line in bytes.split(|&b| b == b'\n') {
                    if let Some(row) = json::parse(line) {
                        self.row(row, &mut fresh)
                    }
                }
                self.at = next
            }
            self.len = len;
            fresh.extend(self.reader.news())
        }
        if self.state == State::Runs && self.silent() {
            self.state = State::Lost
        }
        let heard = self.state == State::Runs && self.last != before.1;
        if fresh.is_empty() && self.state == before.0 && !heard && !first {
            return Ok(Look::Same);
        }
        Ok(Look::News(News {
            fresh,
            state: self.state,
            last: self.last,
        }))
    }
    fn row(&mut self, row: Value<'_>, fresh: &mut Vec<Entry>) {
        if let Some(crew) = &mut self.crew {
            crew.hear(&row)
        }
        let sign = sign(&row, self.chat.connection.provider());
        if matches!(sign, Some(Sign::Ends(_))) && !self.reader.matches_turn(&row) {
            return;
        }
        self.deaf &= !matches!(sign, Some(Sign::Begins | Sign::Command));
        if self.deaf {
            return;
        }
        let at = chat::logged(&row);
        self.last = at.or(self.last);
        match sign {
            Some(Sign::Command) => self.typed = at,
            Some(Sign::Begins) => (self.asked, self.typed) = (at.or(self.asked), None),
            Some(_) => self.asked = self.typed.take().or(self.asked),
            None => {}
        }
        match sign {
            Some(Sign::Begins) => {
                // Only the turn that runs is kept. The result of a step can
                // still come after a message that was sent into it.
                if self.state != State::Runs || !self.reader.works() {
                    fresh.extend(self.reader.news());
                    self.reader = Reader::within(&self.chat, &self.head)
                }
                self.state = State::Runs
            }
            Some(Sign::Goes) => self.state = State::Runs,
            // Claude's synthetic stop text is not a user message. Codex carries a
            // separate abort event that must survive a later turn in this poll.
            Some(Sign::Ends(State::Stopped))
                if self.chat.connection.provider() == Provider::Claude =>
            {
                self.state = State::Stopped;
                return;
            }
            Some(Sign::Ends(state)) => self.state = state,
            Some(Sign::Command) | None => {}
        }
        self.reader.row(row)
    }
    fn silent(&self) -> bool {
        let written = || fs::metadata(&self.path).ok()?.modified().ok();
        let last = self.last.or_else(|| written().map(time::seconds));
        // It says nothing itself while it waits for a sub-agent.
        let last = last.max(self.crew.as_ref().and_then(Crew::heard));
        last.is_some_and(|last| time::now() - last > SILENCE)
    }
}

/// How the log of a chat ends, for a list that does not follow it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct End {
    /// Somebody works on the chat.
    pub runs: bool,
    /// When its last answer was complete, in Unix seconds.
    pub answered: Option<i64>,
}
impl End {
    /// Looks back from the end of the log to the first row that tells. `before`
    /// is what it said when it was so long.
    pub fn of(path: &Path, provider: Provider, before: Option<(u64, Self)>) -> io::Result<Self> {
        Self::by(path, provider, before, |row| sign(row, provider))
    }
    /// The same for the log of a sub-agent of Claude Code. Its rows are no messages of a chat.
    pub(super) fn of_aide(path: &Path, before: Option<(u64, Self)>) -> io::Result<Self> {
        let sign = |row: &Value<'_>| match row["type"].text() {
            _ if row["isMeta"].yes() => None,
            "user" => said(row, true),
            "assistant" => said(row, false),
            _ => None,
        };
        Self::by(path, Provider::Claude, before, sign)
    }
    fn by(
        path: &Path,
        provider: Provider,
        before: Option<(u64, Self)>,
        sign: impl Fn(&Value<'_>) -> Option<Sign>,
    ) -> io::Result<Self> {
        let mut log = Archive::of(path, provider, false)?;
        let mut end = log.ends[0];
        for _ in 0..SCANNED {
            let (start, bytes) = log.chunk(end)?;
            for row in bytes.rsplit(|&b| b == b'\n').filter_map(json::parse) {
                match sign(&row) {
                    Some(Sign::Ends(state)) => {
                        let done = state == State::Done;
                        return Ok(Self {
                            runs: false,
                            answered: chat::logged(&row).filter(|_| done),
                        });
                    }
                    Some(Sign::Begins | Sign::Goes) => return Ok(Self::RUNS),
                    Some(Sign::Command) | None => {}
                }
            }
            if let Some((_, said)) = before.filter(|(len, _)| start <= *len) {
                return Ok(said);
            }
            if start == 0 {
                return Ok(Self::default());
            }
            end = start
        }
        let long = provider == Provider::Codex && Found::tells(&mut log)?;
        Ok(if long { Self::RUNS } else { Self::default() })
    }
    const RUNS: Self = Self {
        runs: true,
        answered: None,
    };
}

/// How a log ends.
struct Found {
    /// The end of the last whole line.
    whole: u64,
    state: State,
    /// Where the running turn begins. When that is too far away, a place not far from the
    /// end: the steps that run now begin behind it.
    from: Option<u64>,
    last: Option<i64>,
}
impl Found {
    /// Looks from the end of the log back to the beginning of its last turn.
    fn look(log: &mut Archive) -> io::Result<Self> {
        let provider = log.provider;
        let mut end = log.ends[0];
        let mut found = Self {
            whole: end,
            state: State::Done,
            from: None,
            last: None,
        };
        let mut near = None;
        for n in 0..SCANNED {
            let (start, bytes) = log.chunk(end)?;
            near = near.or((!bytes.is_empty()).then_some(start));
            let mut rest = &bytes[..];
            if n == 0 {
                rest = &rest[..whole(rest)];
                found.whole = start + rest.len() as u64
            }
            while !rest.is_empty() {
                let new = |b: &u8| *b == b'\n';
                let line = rest.strip_suffix(b"\n").unwrap_or(rest);
                let from = line.iter().rposition(new).map_or(0, |i| i + 1);
                let row = json::parse(&line[from..]);
                found.last = found.last.or(row.as_ref().and_then(chat::logged));
                match row.and_then(|row| sign(&row, provider)) {
                    Some(Sign::Begins) => {
                        found.state = State::Runs;
                        found.from = Some(start + from as u64);
                        return Ok(found);
                    }
                    Some(Sign::Goes) => found.state = State::Runs,
                    Some(Sign::Ends(state)) => {
                        if found.state == State::Runs {
                            found.from = Some(start + rest.len() as u64)
                        } else {
                            found.state = state
                        }
                        return Ok(found);
                    }
                    Some(Sign::Command) | None => {}
                }
                rest = &rest[..from]
            }
            if start == 0 {
                found.from = Some(0);
                return Ok(found);
            }
            end = start
        }
        // Every row of an answer of Claude Code tells how it goes on. Codex writes only
        // where a turn begins and where it ends, and an end would have been found here.
        // Old versions wrote neither.
        if provider == Provider::Codex && Self::tells(log)? {
            found.state = State::Runs
        }
        found.from = near;
        Ok(found)
    }
    /// Whether the first turn of a Codex log says that it begins.
    fn tells(log: &mut Archive) -> io::Result<bool> {
        let (_, bytes) = log.chunk(WINDOW.min(log.ends[0]))?;
        let mut rows = bytes.split(|&b| b == b'\n').filter_map(json::parse);
        Ok(rows.any(|row| codex(&row) == Some(Sign::Begins)))
    }
}
/// Windows that are looked through for the last question.
const REACH: usize = 64;
/// When the user asked the last question before this place, or typed a command that made
/// the assistant work. A turn that began too far away counts from as far back as was looked.
fn asked(log: &mut Archive, mut end: u64) -> Option<i64> {
    let provider = log.provider;
    let (mut first, mut works) = (None, false);
    for _ in 0..REACH {
        let (start, bytes) = log.chunk(end).ok()?;
        let lines = bytes.rsplit(|&b| b == b'\n').filter(|line| speaks(line));
        for row in lines.filter_map(json::parse) {
            first = chat::logged(&row).or(first);
            match sign(&row, provider) {
                Some(Sign::Begins) => return first,
                Some(Sign::Command) if works => return first,
                Some(Sign::Goes | Sign::Ends(_)) => works = true,
                Some(Sign::Command) | None => {}
            }
        }
        if start == 0 {
            break;
        }
        end = start
    }
    first
}
/// Claude Code also logs what it sends. Those rows are long and tell nothing here.
pub(super) fn speaks(line: &[u8]) -> bool {
    !line.is_empty() && !line.starts_with(br#"{"type":"api-request"#)
}
/// The length of the whole lines. The last one may lack its end and still be
/// complete.
fn whole(bytes: &[u8]) -> usize {
    let lines = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    match json::parse(&bytes[lines..]) {
        Some(_) => bytes.len(),
        None => lines,
    }
}
/// The next whole lines and where they end. None while there are none.
pub(super) fn grown(file: &mut File, at: u64, len: u64) -> io::Result<Option<(Vec<u8>, u64)>> {
    let mut span = WINDOW;
    loop {
        let end = len.min(at.saturating_add(span));
        file.seek(SeekFrom::Start(at))?;
        let mut buf = vec![0; end.saturating_sub(at) as usize];
        file.read_exact(&mut buf)?;
        if let Some(i) = buf.iter().rposition(|&b| b == b'\n') {
            buf.truncate(i + 1);
            return Ok(Some((buf, at + i as u64 + 1)));
        }
        if end >= len {
            return Ok(None);
        }
        // The rest of such a line is no record either.
        if span >= RECORD_LIMIT {
            return Ok(Some((Vec::new(), end)));
        }
        span *= 2
    }
}

fn sign(row: &Value<'_>, provider: Provider) -> Option<Sign> {
    match provider {
        Provider::Codex => codex(row),
        Provider::Claude => claude(row),
        Provider::Acp(crate::connection::Profile::Antigravity) => antigravity(row),
        Provider::Acp(_) => None,
    }
}
fn antigravity(row: &Value<'_>) -> Option<Sign> {
    let own = matches!(row["type"].text(), "PLANNER_RESPONSE" | "GENERIC");
    if own && row["status"].text() == "CANCELED" {
        return Some(Sign::Ends(State::Stopped));
    }
    match row["type"].text() {
        "USER_INPUT" => Some(Sign::Begins),
        "PLANNER_RESPONSE" => {
            if !row["tool_calls"].items().is_empty() {
                Some(Sign::Goes)
            } else if !row["content"].text().trim().is_empty() {
                Some(Sign::Ends(State::Done))
            } else {
                None
            }
        }
        _ => None,
    }
}
pub(super) fn codex(row: &Value<'_>) -> Option<Sign> {
    if row["type"].text() != "event_msg" {
        return None;
    }
    match row["payload"]["type"].text() {
        "task_started" | "turn_started" => Some(Sign::Begins),
        "task_complete" | "turn_complete" => Some(Sign::Ends(State::Done)),
        "turn_aborted" => Some(Sign::Ends(State::Stopped)),
        _ => None,
    }
}
fn claude(row: &Value<'_>) -> Option<Sign> {
    let over = row["type"].text() == "system" && row["subtype"].text() == "turn_duration";
    if over && !row["isSidechain"].yes() {
        return Some(Sign::Ends(State::Done));
    }
    // It goes into the turn that runs already.
    if chat::sent_along(row) {
        return (!row["isSidechain"].yes()).then_some(Sign::Goes);
    }
    said(row, chat::speaker(row)?)
}
/// What a message says about its turn. Those of sub-agents are told apart by their log.
pub(super) fn said(row: &Value<'_>, user: bool) -> Option<Sign> {
    if injected(row) {
        return None;
    }
    let content = &row["message"]["content"];
    let has = |kind: &str| content.items().iter().any(|p| p["type"].text() == kind);
    if !user {
        return match row["message"]["stop_reason"].text() {
            "" => None,
            "tool_use" | "pause_turn" => Some(Sign::Goes),
            // Every row of an answer says how it ends. The text is still to come.
            _ if has("thinking") => None,
            _ => Some(Sign::Ends(State::Done)),
        };
    }
    if has("tool_result") {
        return Some(Sign::Goes);
    }
    let texts = content.items().iter().map(|p| p["text"].text());
    let mut texts = texts.chain([content.text()]).map(str::trim_start);
    let Some(text) = texts.find(|text| !text.is_empty()) else {
        return has("image").then_some(Sign::Begins);
    };
    if text.starts_with("[Request interrupted") {
        return Some(Sign::Ends(State::Stopped));
    }
    if chat::commands(text) {
        // A change of the model is no message, so no turn begins with it.
        return chat::words(text).map(|_| Sign::Command);
    }
    let own = ["<local-command-", "<bash-"];
    let typed = !own.iter().any(|tag| text.starts_with(tag));
    typed.then_some(Sign::Begins)
}

#[cfg(test)]
pub(super) mod tests;
