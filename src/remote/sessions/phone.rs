//! What the page of the share shows besides the messages: how a chat stands, what was done in
//! it, and with which assistant, model and effort it goes on. The page comes from this very
//! program, so its questions, marked with "page", need not fit another version.
//!
//! Of a step goes what it was about, never the change (`steps`). How freely an assistant works
//! is not picked here.
use super::*;
use crate::{
    agents::public,
    allowance::{self, Dashboard, kept},
    archive::story::Part,
    connection::Connection,
    indicators::{Context, rights_for},
    json::{self, Value, quote},
    marks::{self, Change},
    remote::{
        bridge::{
            available, chosen,
            story::{Room, Steps, encode},
        },
        metrics::gauge,
    },
    stream::OptionList,
};
use std::path::Path;

mod files;
mod steps;
pub(in crate::remote) use files::Shot;
pub(super) use steps::shown;

/// An assistant is not asked again so soon what is left of its quota.
const AGAIN: Duration = Duration::from_secs(60);
/// So many chats are remembered that began here or were listed.
const CHATS: usize = 4096;

/// A thought without what the numbers of a running answer leave out of it as well.
fn thought(text: &str) -> String {
    let lines = text.lines().map(public);
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    lines.join("\n")
}
/// The rows of a plan without what may hold a secret.
pub(super) fn plan(rows: &[String]) -> Vec<String> {
    rows.iter().map(|row| public(row)).collect()
}
/// An entry of the log of a chat in `dir`, which stands at `place`. None when nothing is left
/// of it.
fn told(entry: &Entry, dir: &Path, place: &str) -> Option<String> {
    let part = match &entry.part {
        Part::Text(text) if entry.user => return Some(files::along(entry, text, place)),
        Part::Thought(text) => Part::Thought(Some(thought(text)).filter(|t| !t.is_empty())?),
        Part::Plan(rows) => Part::Plan(plan(rows)),
        Part::Step(tool) => Part::Step(Box::new(shown(tool))),
        _ => return Some(encode(entry, Some(Steps::Short))),
    };
    let entry = Entry {
        part,
        ..entry.clone()
    };
    let row = encode(&entry, Some(Steps::Short));
    let row = json::parse(row.as_bytes())?;
    Some(steps::named(row, dir).encode())
}
fn options(list: &OptionList) -> String {
    let row = |(id, name): &(String, String)| format!("[{},{}]", quote(id), quote(name));
    let rows: Vec<_> = list.items.iter().take(128).map(row).collect();
    format!(
        r#"{{"now":{},"all":[{}]}}"#,
        quote(&list.current),
        rows.join(",")
    )
}
/// How full a chat is, from its last turn here and from its log. Once the turn has ended the
/// chat can go on elsewhere, and then the log knows better. Not every assistant keeps one.
fn filled(turn: Option<Context>, works: bool, log: Context) -> Context {
    match turn.filter(|turn| turn.used.is_some()) {
        Some(turn) if works || log.used.is_none() => turn,
        Some(turn) => Context {
            capacity: log.capacity.or(turn.capacity),
            ..log
        },
        None => log,
    }
}
/// What was picked, or nothing for what the chat has.
fn picks<'a>(v: &'a Value<'a>) -> Option<(&'a str, &'a str)> {
    v["model"]
        .exists()
        .then(|| (v["model"].text(), v["effort"].text()))
}
/// Tells a page that the last answer of the chat is still to come.
const LATER: &str = r#","later":true"#;
impl Turn {
    /// What was asked and when, for a page that opens the chat in the middle of the answer.
    fn told(&self) -> String {
        let text = self.question.as_ref().map_or("null".into(), |q| quote(q));
        format!(
            r#","turn":{{"at":{},"text":{text},"pictures":{}}}"#,
            self.at, self.pictures
        )
    }
    fn later(&self) -> bool {
        self.output.lock().is_ok_and(|p| p.later)
    }
    /// The answer from `offset` on and the steps after `seen`. More of the answer than the
    /// steps that were told is not told either.
    fn now(
        &self,
        (offset, seen): (usize, u64),
        dir: &Path,
        reply: &mut Reply,
    ) -> Result<String, String> {
        self.read(offset, reply)?;
        let p = self.output.lock().map_err(|_| STALE)?;
        let (steps, (until, _)) = p.steps.since(seen, Steps::Short);
        let steps = steps::news(&steps, dir).ok_or(STALE)?;
        if reply.active {
            let end = until.max(offset).min(reply.offset);
            reply.delta.truncate(end - offset);
            reply.offset = end
        }
        let later = if p.later { LATER } else { "" };
        Ok(format!(
            r#"{later},{steps}"now":{{{}"agents":[{}],"seconds":{}}}"#,
            p.metrics.fields(),
            crate::agents::encode(&p.agents),
            self.since.elapsed().as_secs()
        ))
    }
}
impl Board {
    // Don't write for a stale page. Launch checks again after the disk work,
    // since another device may have started a turn by then.
    fn upload_allowed(&self, key: u64, revision: u64) -> Result<(), String> {
        let state = self.state.lock().map_err(|_| GONE)?;
        let slot = state.slots.get(&key).ok_or(GONE)?;
        if slot.revision != revision || slot.works() {
            return Err(STALE.into());
        }
        if !self.allowed(&slot.chat) {
            return Err(GONE.into());
        }
        Ok(())
    }

    fn page_send(&self, v: &Value<'_>, reply: &mut Reply) -> Result<(), String> {
        use crate::remote::attachments::{MAX_IMAGES, caption};

        if !self.write {
            return Err(WATCH.into());
        }
        let key = v["key"].number().ok_or(BAD)?;
        let revision = v["revision"].number().ok_or(BAD)?;
        let Value::Object(fields) = v else {
            return Err(BAD.into());
        };
        let mut images = fields.iter().filter(|(name, _)| name == "images");
        let mut text = match &v["text"] {
            Value::String(s) => s.as_ref(),
            Value::Null => "",
            _ => return Err(BAD.into()),
        };
        let upload = if let Some((_, value)) = images.next() {
            let Value::Array(items) = value else {
                return Err(BAD.into());
            };
            if images.next().is_some()
                || items.is_empty()
                || items.len() > MAX_IMAGES
                || items.iter().any(|item| item.text().is_empty())
            {
                return Err(BAD.into());
            }
            if text.len() > 96 * 1024 || text.contains('\0') {
                return Err("Mesaj boş ya da çok uzun. En çok 96 KiB gönderilebilir.".into());
            }
            if text.trim().is_empty() {
                text = caption(items.len());
            }
            self.upload_allowed(key, revision)?;
            let data: Vec<_> = items.iter().map(Value::text).collect();
            Some(Upload::decode(&data)?)
        } else {
            None
        };
        let picked = picks(v).map(|(model, effort)| self.picked(key, model, effort));
        let task = Task::Send(text.to_owned(), upload);
        self.launch(key, revision, task, picked.transpose()?, true, reply)
    }

    /// The answer to one question of a device, in the form that goes over the wire.
    pub fn answer(&self, data: &[u8]) -> Result<String, String> {
        let v = json::parse(data).ok_or(BAD)?;
        if !v["page"].yes() {
            return self.run(Request::decode(data)?).map(|r| r.encode());
        }
        if self.stop.load(Ordering::Acquire) {
            return Err(EXPIRED.into());
        }
        let mut reply = Reply {
            writable: self.write,
            ..Default::default()
        };
        let key = || v["key"].number::<u64>().ok_or(BAD);
        let revision = || v["revision"].number::<u64>().ok_or(BAD);
        let more = match v["op"].text() {
            "list" => {
                reply = self.run(Request::decode(data)?)?;
                format!(r#","share":{}"#, quote(&self.notice_scope))
            }
            "read" => self.pages(key()?, v["before"].text(), &mut reply)?,
            "poll" => {
                let mut state = self.state.lock().map_err(|_| GONE)?;
                let slot = state.slots.get_mut(&key()?).ok_or(STALE)?;
                let turn = slot.turn.clone().ok_or(STALE)?;
                reply.revision = slot.revision;
                if slot.revision != revision()? {
                    return Err(STALE.into());
                }
                let offset = v["offset"].number().ok_or(BAD)?;
                let seen = v["seen"].number().unwrap_or(0);
                let more =
                    turn.now((offset, seen), &slot.chat.cwd, &mut reply)? + &turn.permit(&v)?;
                if !reply.active {
                    state.settle()
                }
                more
            }
            "send" => {
                self.page_send(&v, &mut reply)?;
                String::new()
            }
            "configure" => {
                let kind = v["kind"].text();
                if !matches!(kind, "model" | "effort") {
                    return Err(BAD.into());
                }
                let task = Task::Configure(kind.into(), v["value"].text().into());
                self.launch(key()?, revision()?, task, None, true, &mut reply)?;
                String::new()
            }
            "decide" => {
                self.decide(key()?, revision()?, &v, data)?;
                String::new()
            }
            // How it stands everywhere, for the notes of a page that is not in view.
            "stands" => self.stands()?,
            "mark" => {
                self.mark(key()?, v["what"].text(), v["on"].yes())?;
                String::new()
            }
            "facts" => self.facts(key()?, v["fresh"].yes())?,
            "assistants" => self.assistants(),
            "new" => {
                let row = self.begin(v["key"].number(), v["connection"].text())?;
                reply.sessions.push(row);
                String::new()
            }
            _ => return self.run(Request::decode(data)?).map(|r| r.encode()),
        };
        let mut encoded = reply.encode();
        encoded.pop();
        Ok(encoded + &more + "}")
    }
    fn pages(&self, key: u64, before: &str, reply: &mut Reply) -> Result<String, String> {
        let (mut rows, mut room) = (Vec::new(), Room::of(Some(Steps::Short)));
        let dir = self.chat(key)?.cwd;
        // Each entry has a name that stays the same while the log grows.
        let here = self.page(key, before, &mut Reply::default())?;
        let here = here.map(|page| (page.end, page.skip));
        let place = |n: usize| here.map(|(end, skip)| format!("{end}.{}", skip.saturating_add(n)));
        let mut count = 0;
        let from = place(0).unwrap_or_default();
        *reply = self.story(key, &from, &mut |entry| {
            let place = place(count).unwrap_or_default();
            count += 1;
            let Some(row) = told(entry, &dir, &place) else {
                return true;
            };
            let fits = room.takes(row.len());
            if fits {
                rows.push(row)
            }
            fits
        })?;
        rows.reverse();
        let state = self.state.lock().map_err(|_| GONE)?;
        let turn = state.slots.get(&key).and_then(|slot| slot.turn.as_ref());
        let turn = turn.filter(|_| before.is_empty());
        let turn = turn.map_or(String::new(), |turn| match reply.active {
            true => turn.told(),
            false if turn.later() => LATER.into(),
            false => String::new(),
        });
        let rows = rows.join(",");
        let approves = self.approve;
        Ok(format!(
            r#","approves":{approves},"entries":[{rows}]{turn}"#
        ))
    }
    /// The models and what they can do, read again when a program has written another list.
    pub(super) fn catalog(&self) -> Result<Arc<Catalog>, String> {
        let mut kept = self.catalog.lock().map_err(|_| GONE)?;
        if let Some(known) = kept.as_ref().filter(|c| !c.stale()) {
            return Ok(known.clone());
        }
        let new = Arc::new(Catalog::load(&Index::new()?));
        *kept = Some(new.clone());
        Ok(new)
    }
    fn chat(&self, key: u64) -> Result<Chat, String> {
        let mut state = self.state.lock().map_err(|_| GONE)?;
        let slot = state.slots.get_mut(&key).ok_or(GONE)?;
        slot.settle();
        let chat = slot.chat.clone();
        self.allowed(&chat).then_some(chat).ok_or(GONE.into())
    }
    fn picked(
        &self,
        key: u64,
        model: &str,
        effort: &str,
    ) -> Result<(Option<String>, Option<String>), String> {
        let chat = self.chat(key)?;
        let now = chat.model.clone().unwrap_or_else(|| "auto".into());
        let next = chosen(&*self.catalog()?, &chat, model, effort)?;
        let model = next.model.unwrap_or_else(|| "auto".into());
        let effort = next.effort.unwrap_or_else(|| "auto".into());
        // The same model keeps what is known of its context.
        Ok(((model != now).then_some(model), Some(effort)))
    }
    fn assistants(&self) -> String {
        let row = |c: &Connection| {
            let installed = available(*c, &self.scope.dir);
            format!(
                r#"{{"connection":{},"installed":{installed}}}"#,
                quote(c.label())
            )
        };
        // Nothing that costs extra begins here.
        let all = Connection::ALL.iter().filter(|c| !c.api());
        let rows: Vec<_> = all.map(row).collect();
        format!(r#","assistants":[{}]"#, rows.join(","))
    }
    /// A new chat in the folder of another one, or in that of the share. A path never comes
    /// from a device.
    fn begin(&self, like: Option<u64>, name: &str) -> Result<Session, String> {
        if !self.write {
            return Err(WATCH.into());
        }
        let mut all = Connection::ALL.iter().filter(|c| !c.api());
        let connection = *all.find(|c| c.label() == name).ok_or(BAD)?;
        let dir = match like {
            Some(key) => self.chat(key)?.cwd,
            None => self.scope.dir.clone(),
        };
        if !available(connection, &dir) {
            return Err("Bu asistan bilgisayarında bulunamadı.".into());
        }
        let chat = Chat::at(connection, dir, None)?;
        let mut state = self.state.lock().map_err(|_| GONE)?;
        if state.slots.len() >= CHATS {
            return Err("Çok fazla sohbet açık. Paylaşımı yeniden başlat.".into());
        }
        state.last += 1;
        let row = Session {
            key: state.last,
            connection: connection.label().into(),
            project: clean(&chat.cwd.to_string_lossy()),
            ..Default::default()
        };
        state.slots.insert(row.key, Slot::new(chat));
        Ok(row)
    }
    /// Lifts a chat to the top of the lists, or puts it away. The chat itself stays as it is.
    fn mark(&self, key: u64, what: &str, on: bool) -> Result<(), String> {
        if !self.write {
            return Err(WATCH.into());
        }
        let change = match what {
            "pin" => Change::Pin(on),
            "away" => Change::Away(if on { time::now() } else { 0 }),
            _ => return Err(BAD.into()),
        };
        let chat = self.chat(key)?;
        let id = chat.id.ok_or("Sohbet henüz boş.")?;
        marks::set(chat.connection, &id, change)
    }
    /// What the assistants said last of their quotas, here or to another window.
    fn cards(&self) -> Result<Vec<Card>, String> {
        let cards = allowance::cached(&*self.index.lock().map_err(|_| GONE)?);
        let mut all = Dashboard {
            cards,
            ..Default::default()
        };
        let state = self.state.lock().map_err(|_| GONE)?;
        let turns = state.slots.values().filter_map(|slot| slot.turn.as_ref());
        for turn in turns {
            if let Ok(p) = turn.output.lock()
                && let Some(cards) = &p.metrics.limits
            {
                all.merge(cards)
            }
        }
        Ok(all.cards)
    }
    /// Asks the program of the assistant itself, which sends no message.
    fn asks(&self, owner: allowance::Owner, dir: &std::path::Path) {
        if !self.write || !allowance::ASKED.contains(&owner.0) {
            return;
        }
        let Ok(mut asked) = self.asked.lock() else {
            return;
        };
        if asked.get(&owner).is_some_and(|at| at.elapsed() < AGAIN) {
            return;
        }
        asked.insert(owner, Instant::now());
        drop(asked);
        let answer = allowance::ask_of(owner, dir);
        if answer.is_ok() {
            let mut cards = kept::read_of(owner);
            allowance::take_of(&mut cards, owner, answer);
            kept::keep(owner, &cards)
        }
    }
    fn facts(&self, key: u64, fresh: bool) -> Result<String, String> {
        let chat = self.chat(key)?;
        let provider = chat.connection.provider();
        if fresh && !chat.connection.api() {
            self.asks((provider, chat.account), &chat.cwd)
        }
        let catalog = self.catalog()?;
        // The log knows the effort of Codex and how full the chat is.
        let logged = chat.clone().restore().unwrap_or_else(|_| chat.clone());
        let hud = Hud::new(&logged, &catalog);
        let (context, works, settings, crew) = {
            let state = self.state.lock().map_err(|_| GONE)?;
            let slot = state.slots.get(&key).ok_or(GONE)?;
            let turn = slot.turn.as_ref().and_then(|turn| turn.output.lock().ok());
            let context = turn.as_ref().and_then(|p| p.metrics.context());
            let works = turn.as_ref().is_some_and(|p| !p.done);
            // Those of the last answer. What a script has started may go on after it, and
            // no answer tells of that any more.
            let crew = turn.as_ref().map(|p| crate::agents::encode(&p.agents));
            (context, works, slot.settings.clone(), crew)
        };
        let crew = crew.map_or(String::new(), |rows| format!(r#","agents":[{rows}]"#));
        // What an ACP assistant says later stands nowhere else.
        let place = self.page(key, "", &mut Reply::default());
        let log = place.is_ok_and(|place| place.is_some());
        let context = filled(context, works, hud.snapshot());
        let mut cards = self.cards()?;
        cards.retain(|c| c.owner() == (provider, chat.account));
        let told = cards
            .iter()
            .filter(|c| !c.windows.is_empty())
            .map(|c| c.at)
            .max();
        let now = time::now();
        let quota = rights_for(chat.connection, &cards, &hud.model, now);
        let quota = quota.iter().filter_map(|q| {
            let (used, reset) = (q.used?, q.reset.unwrap_or(0));
            Some(format!(
                r#"{{"name":{},"used":{used:.1},"reset":{reset}}}"#,
                quote(&q.name)
            ))
        });
        let quota: Vec<_> = quota.collect();
        let models = catalog.models(&logged);
        let models = models.iter().map(|m| {
            let levels = quote(&m.levels.join(" "));
            format!("[{},{levels}]", quote(&m.id))
        });
        let models: Vec<_> = models.collect();
        // An ACP assistant tells its own choices, and only once it was started.
        let offers = match chat.connection.profile() {
            Some(_) => format!(
                r#","options":{{"model":{},"effort":{}}}"#,
                options(&settings.model),
                options(&settings.effort)
            ),
            None => String::new(),
        };
        Ok(format!(
            r#","facts":{{"connection":{},"model":{},"effort":{},"picked":{},"dir":{},"context":{},"quota":[{}],"asked":{},"asks":{},"book":{},"models":[{}],"log":{log},"now":{now}{crew}{offers}}}"#,
            quote(chat.connection.label()),
            quote(&hud.model),
            quote(&hud.effort),
            chat.model.is_some(),
            quote(&clean(&chat.cwd.to_string_lossy())),
            gauge(context),
            quota.join(","),
            told.unwrap_or(0),
            self.write && allowance::ASKED.contains(&provider) && !chat.connection.api(),
            self.books.tell(Some(chat.clone())),
            models.join(",")
        ))
    }
}
#[cfg(test)]
mod tests;
