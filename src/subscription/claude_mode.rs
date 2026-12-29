//! The permission mode of a Claude Code process. What Claude Code says is in force
//! counts, whatever was asked for: an account or an administrator can rule a mode out.
use super::{
    Backend, CLOSED, ENDED, Pipe, Ready,
    ahead::{ANSWER, answers},
    in_force::Watch,
    trace::{self, CONFIG, Past},
};
use crate::{
    chat::Chat,
    connection::Connection,
    json::{self, Value, quote},
    mode::Mode,
    stream::{Event, Sink, proposal},
    system,
};
use std::{io, sync::Arc, time::Instant};

const ASK: &str = "default";
const EDITS: &str = "acceptEdits";
const FULL: &str = "bypassPermissions";
const PLAN: &str = "plan";
/// Asks for the settings from all files and for what the next message uses of them.
pub(super) const SETTINGS: &str = r#"{"subtype":"get_settings"}"#;

const UNPLANNED: &str = concat!(
    "Claude Code plan moduna geçmediği için mesajın durduruldu. ",
    "Yeniden dene, yine olmazsa Claude Code’u güncelle."
);
const STUCK: &str = concat!(
    "Claude Code yeni modu onaylamadı, bu yanıt eski moduyla sürüyor olabilir. ",
    "Bunu istemiyorsan yanıtı durdur."
);

/// What Claude Code calls it. None: the user's own settings decide.
fn name(mode: Mode, plan: bool) -> Option<&'static str> {
    Some(match mode {
        _ if plan => PLAN,
        Mode::Provider => return None,
        Mode::Ask => ASK,
        Mode::Edits => EDITS,
        Mode::Auto => "auto",
        Mode::Full => FULL,
    })
}
fn mode(named: &str) -> Option<Mode> {
    [Mode::Ask, Mode::Edits, Mode::Auto, Mode::Full]
        .into_iter()
        .find(|mode| name(*mode, false) == Some(named))
}
/// How a process is started for a chat. A mode that an earlier one left behind could
/// come back with the session. So then the narrowest is named, until it is known what
/// the user's own settings say.
pub(super) fn flags(chat: &Chat, past: &Past) -> Vec<&'static str> {
    if chat.background || chat.connection != Connection::Claude {
        return vec![];
    }
    let (mode, plan) = chat.rights();
    let left = past.word.is_some() && past.claude.as_deref() != Some(FULL);
    let Some(named) = name(mode, plan).or(left.then_some(ASK)) else {
        return vec![];
    };
    let mut flags = vec!["--permission-mode", named];
    if named == FULL {
        flags.push("--allow-dangerously-skip-permissions")
    }
    flags
}
/// Why the process did not start, told to the user when the mode can be the reason.
/// Claude Code does not run with full access for an administrator account, for example,
/// and an older version does not know the automatic mode.
pub(super) fn unfit(chat: &Chat, why: String, out: &mut dyn Sink) -> String {
    let mode = match chat.rights() {
        (mode @ (Mode::Auto | Mode::Full), false) => mode,
        _ => return why,
    };
    if ![ENDED, CLOSED].contains(&why.as_str()) {
        return why;
    }
    let why = format!(
        "Claude Code “{}” modunda başlatılamadı. Başka bir mod seçip yeniden gönder.",
        mode.label()
    );
    out.event(Event::Notice(why.clone()));
    why
}
fn request(named: &str) -> String {
    format!(
        r#"{{"subtype":"set_permission_mode","mode":{}}}"#,
        quote(named)
    )
}
/// The mode after a request for one. None when it was refused.
fn after(reply: &Value<'_>, asked: &str) -> Option<String> {
    let reply = &reply["response"];
    (reply["subtype"].text() == "success").then(|| {
        let told = ["mode", "permissionMode"].map(|key| reply["response"][key].text());
        let told = told.into_iter().find(|named| !named.is_empty());
        told.unwrap_or(asked).into()
    })
}
/// The mode in the user's own settings. Claude Code asks when they name none.
fn configured(reply: &Value<'_>) -> &'static str {
    let told = &reply["response"]["response"];
    let named = told["effective"]["permissions"]["defaultMode"].text();
    // A file that came with the project can hold back but never set free.
    let own = |source: &Value<'_>| {
        matches!(source["source"].text(), "userSettings" | "policySettings")
            && source["settings"]["permissions"]["defaultMode"].text() == named
    };
    let free = told["sources"].items().iter().any(own);
    let known = [EDITS, PLAN, "dontAsk"].into_iter();
    let known = known.chain(["auto", FULL].into_iter().filter(|_| free));
    known
        .into_iter()
        .find(|known| *known == named)
        .unwrap_or(ASK)
}

/// A change during a turn that Claude Code has not answered yet.
struct Change {
    id: String,
    named: String,
    at: Instant,
}
#[derive(Default)]
pub(super) struct Modes {
    mode: Mode,
    plan: bool,
    /// The mode of the user's own settings, once Claude Code has named it.
    own: Option<String>,
    /// The mode in force, as far as that is known.
    real: Option<String>,
    /// Nobody named a mode yet, so the first one to be told is the user's own.
    bare: bool,
    /// The process can be given full access.
    free: bool,
    /// The session has, or may have, another mode than the user's own.
    away: bool,
    /// Edits are allowed because of an answer on a card, until the user picks a mode.
    carded: bool,
    begun: bool,
    /// The mode at the start of a turn that did not seem to be the one of the user.
    early: Option<String>,
    change: Option<Change>,
    /// What the user picked while the turn ran.
    taken: Option<Mode>,
    /// What the user wants, whether it is in force or not, and that of it which Claude Code
    /// has not been told yet.
    wish: Mode,
    due: Option<Mode>,
    watch: Watch,
}
impl Modes {
    pub(super) fn new(chat: &Chat, past: Past) -> Self {
        let flags = flags(chat, &past);
        let named = flags.get(1).copied();
        let own = past.claude.as_deref() == Some(FULL);
        Self {
            real: named.map(str::to_owned),
            bare: named.is_none(),
            free: named == Some(FULL) || named.is_none() && own,
            away: past.word.is_some(),
            own: past.claude,
            watch: past.watch,
            ..Self::default()
        }
    }
    pub(super) fn own(&self) -> Option<String> {
        self.own.clone()
    }
    pub(super) fn watch(&self) -> Watch {
        self.watch.clone()
    }
    pub(super) fn trace(&self) -> Option<&'static str> {
        // Not only Ortak changes the mode. Claude can begin to plan by itself, and the
        // session takes that up again in the next process.
        let real = self.real.as_deref().filter(|real| *real != ASK);
        let other = real.is_some() && real != self.own.as_deref();
        (self.away || other).then_some(CONFIG)
    }
    pub(super) fn taken(&mut self) -> Option<Mode> {
        self.taken.take()
    }
    /// Between two turns the user has picked another mode. `poll` passes it on.
    pub(super) fn rule(&mut self, mode: Mode) {
        (self.wish, self.due) = (mode, Some(mode))
    }
    /// Claude is heard with this mode. An answer to a change can have waited for that.
    pub(super) fn heard_with(&mut self, mode: Mode) {
        if self.wish != mode {
            self.rule(mode)
        }
        if let Some(change) = &mut self.change {
            change.at = Instant::now()
        }
    }
    /// How freely its sub-agents of another assistant may work (`hands`): as the user has
    /// picked, and never beyond what is in force here. While nobody can tell that, it is no
    /// more than `before`.
    pub(super) fn reach(&self, before: Mode) -> Mode {
        let real = match self.real.as_deref() {
            _ if self.plan => return Mode::Ask,
            None => before,
            // It plans, or has a mode that is unknown here.
            Some(real) => mode(real).unwrap_or(Mode::Ask),
        };
        match self.wish {
            Mode::Provider if self.real.is_none() => Mode::Ask,
            Mode::Provider => real,
            wish => wish.within(real),
        }
    }
    /// A change that Claude Code has not answered yet.
    pub(super) fn changing(&self) -> bool {
        self.change.is_some()
    }
    /// Whether the line is the answer to it, or names the mode that is in force since.
    pub(super) fn concerns(&self, line: &Value<'_>) -> bool {
        let named = line["subtype"].text() == "status" && line["permissionMode"].exists();
        named || self.change.as_ref().is_some_and(|c| answers(line, &c.id))
    }
    /// What the next message is sent with.
    fn pick(&mut self, mode: Mode, plan: bool) {
        (self.wish, self.due) = (mode, None);
        self.carded &= (mode, plan) == (self.mode, self.plan);
        self.watch.pick(mode);
        if self.change.is_some() {
            self.unsure()
        }
        self.away |= name(mode, plan).is_some();
        (self.mode, self.plan) = (mode, plan);
        (self.begun, self.early) = (false, None)
    }
    /// Nobody can tell what is in force, so the next message says it again.
    fn unsure(&mut self) {
        (self.change, self.real, self.away) = (None, None, true)
    }
    /// Claude Code does not say whether it has changed the mode. What was in force before
    /// may go on, and the window shows that.
    fn stuck(&mut self, out: &mut dyn Sink) {
        let real = self.real.as_deref().and_then(mode);
        self.unsure();
        if real.is_some() {
            self.watch.see(real, true, out)
        }
        out.event(Event::Notice(STUCK.into()))
    }
    /// The user's own mode is wanted after another one. Claude can also begin to plan
    /// by itself. If the user has seen that plan, the next message answers it.
    fn returns(&self, seen: bool) -> bool {
        let planning = seen && self.real.as_deref() == Some(PLAN);
        name(self.mode, self.plan).is_none() && (self.away || planning)
    }
    /// Whether this process can do it at all. Some versions let a plan do everything
    /// where full access is possible.
    fn able(&self) -> bool {
        let named = name(self.mode, self.plan).or(self.own.as_deref());
        match named {
            Some(PLAN) => !self.free,
            Some(FULL) => self.free,
            _ => true,
        }
    }
    /// The mode to ask for before the next message, if it is not in force already.
    fn wanted(&self, seen: bool) -> Option<&str> {
        let own = self.returns(seen);
        let own = own.then(|| self.own.as_deref().unwrap_or(ASK));
        let named = name(self.mode, self.plan).or(own)?;
        let real = self.real.as_deref();
        let narrow = matches!(self.mode, Mode::Provider | Mode::Ask) && !self.plan;
        let kept = self.carded && narrow && real == Some(EDITS);
        (real != Some(named) && !kept).then_some(named)
    }
    /// Tells when it is not the mode the user picked.
    fn tell(&mut self, out: &mut dyn Sink) {
        let Some(real) = self.real.as_deref() else {
            return;
        };
        // A plan only holds back, and what is not answered yet is no news.
        if self.plan || real == PLAN || self.change.is_some() {
            return;
        }
        let picked = name(self.mode, false).or(self.own.as_deref());
        let now = if picked.is_none_or(|picked| picked == real) {
            Some(self.mode)
        } else {
            mode(real)
        };
        // Without a mode of Ortak it can only come from the user.
        let agreed = self.carded || self.mode == Mode::Provider && !self.away;
        self.watch.see(now, agreed, out)
    }
    fn now(&mut self, real: String, out: &mut dyn Sink) {
        (self.real, self.carded) = (Some(real), false);
        self.tell(out)
    }
    /// Every turn begins with this line. An error ends the turn. Claude Code can still
    /// be at one of its own, which says nothing about the message.
    pub(super) fn opened(
        &mut self,
        line: &Value<'_>,
        ours: bool,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        let named = line["permissionMode"].text();
        if ours {
            return self.begin(named, out);
        }
        self.early = Some(named.into());
        Ok(())
    }
    /// Claude answers the message. Not every version says when it begins with it, so
    /// the last turn that was opened can have been the right one.
    pub(super) fn begun(&mut self, out: &mut dyn Sink) -> Result<(), String> {
        match self.early.take() {
            Some(named) if !self.begun => self.begin(&named, out),
            _ => Ok(()),
        }
    }
    fn begin(&mut self, named: &str, out: &mut dyn Sink) -> Result<(), String> {
        if !named.is_empty() {
            self.real = Some(named.into())
        }
        if std::mem::take(&mut self.bare) && !self.away {
            // A session can come back in the middle of a plan. That says nothing about
            // the settings, so Claude Code is asked for them when they are needed.
            self.own = self.real.clone().filter(|real| real != PLAN);
            self.free = named == FULL
        }
        self.begun = true;
        if self.plan && !self.carded && self.real.as_deref() != Some(PLAN) {
            out.event(Event::Notice(UNPLANNED.into()));
            return Err(UNPLANNED.into());
        }
        self.tell(out);
        // From here on nothing is left that the user did not configure.
        let own = self.real == self.own || self.real.as_deref() == Some(ASK);
        if own && self.mode == Mode::Provider && !self.plan {
            self.away = false
        }
        Ok(())
    }
    /// The mode has changed while the turn runs. What was said before the turn is old.
    pub(super) fn report(&mut self, line: &Value<'_>, out: &mut dyn Sink) {
        let named = line["permissionMode"].text();
        if self.begun && !named.is_empty() {
            self.real = Some(named.into());
            self.tell(out)
        }
    }
    /// The user allows edits for the session on a card. That is meant for this window,
    /// not for whoever opens the session next.
    pub(super) fn allowed(
        &mut self,
        lock: &mut Option<Arc<system::Lock>>,
        id: Option<&str>,
        out: &mut dyn Sink,
    ) {
        (self.real, self.carded, self.away) = (Some(EDITS.into()), true, true);
        // The engine tries again after the turn, so the answer does not wait for it.
        let _ = mark(lock, id);
        self.tell(out)
    }
    /// Hands over the plan when Claude asks to leave plan mode. It gets a no, so the
    /// mode stays until the next message.
    pub(super) fn planned(&mut self, line: &Value<'_>, out: &mut dyn Sink) {
        let request = &line["request"];
        if request["tool_name"].text() != "ExitPlanMode" {
            return;
        }
        self.real = Some(PLAN.into());
        if let Some(plan) = proposal(request["input"]["plan"].text()) {
            out.event(Event::Proposal(plan))
        }
    }
    fn change(&mut self, pipe: &mut Pipe, named: &str) -> Result<(), String> {
        let id = pipe.request(&request(named))?;
        self.change = Some(Change {
            id,
            named: named.into(),
            at: Instant::now(),
        });
        Ok(())
    }
    /// Passes on what the user picks while the turn runs or after it, one change after the
    /// other.
    pub(super) fn poll(
        &mut self,
        pipe: &mut Pipe,
        lock: &mut Option<Arc<system::Lock>>,
        id: Option<&str>,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        if let Some(change) = &self.change {
            if pipe.ignored(change.at) >= ANSWER {
                self.stuck(out)
            }
            return Ok(());
        }
        let due = self.due.take();
        let Some(mode) = due.or_else(|| out.take_mode()) else {
            return Ok(());
        };
        self.wish = mode;
        if due.is_none() {
            self.taken = Some(mode)
        }
        // The mode counts for what comes after the plan.
        if self.plan {
            return Ok(());
        }
        let named = match name(mode, false).or(self.own.as_deref()) {
            Some(FULL) if !self.free => {
                out.event(Event::Notice(later(mode)));
                return Ok(());
            }
            Some(named) => named.to_owned(),
            // No other mode than the user's own was in force so far.
            None if !self.away => return Ok(()),
            // Which one that is, only the next message asks. The narrowest counts until then.
            None => ASK.to_owned(),
        };
        if mode != Mode::Provider {
            if let Err(e) = mark(lock, id) {
                self.taken = None;
                let end = "sohbet eski moduyla sürüyor";
                out.event(Event::Notice(trace::unsaved(end, &e)));
                return Ok(());
            }
            self.away = true
        }
        (self.mode, self.carded) = (mode, false);
        self.watch.pick(mode);
        self.change(pipe, &named)
    }
    /// Takes the answer to a change. False when the line is something else.
    pub(super) fn answered(
        &mut self,
        line: &Value<'_>,
        pipe: &mut Pipe,
        out: &mut dyn Sink,
    ) -> Result<bool, String> {
        let ours = |change: &mut Change| answers(line, &change.id);
        let Some(change) = self.change.take_if(ours) else {
            return Ok(false);
        };
        match after(line, &change.named) {
            Some(real) => self.now(real, out),
            // Whatever is in force could be freer than what the user wants.
            None if change.named != ASK => self.change(pipe, ASK)?,
            None => self.stuck(out),
        }
        Ok(true)
    }
}
/// Notes in the lock file that the session has another mode, before it has it. A new
/// session gets that file as soon as Claude Code has named it.
fn mark(lock: &mut Option<Arc<system::Lock>>, id: Option<&str>) -> io::Result<()> {
    if let (None, Some(id)) = (&lock, id) {
        // Without the lock the turn goes on, and the engine tells why after it.
        *lock = system::session_lock(Connection::Claude, id)
            .ok()
            .map(Arc::new)
    }
    match lock {
        Some(lock) => trace::write(lock, Some(CONFIG)),
        None => Ok(()),
    }
}
fn later(mode: Mode) -> String {
    format!(
        "“{}” bir sonraki mesajında geçerli olur, bu yanıt eski moduyla sürüyor.",
        mode.label()
    )
}

impl Backend {
    pub(super) fn claude_ready(
        &mut self,
        (mode, plan): (Mode, bool),
        out: &mut dyn Sink,
    ) -> Result<Ready, String> {
        let seen = out.questions();
        self.rights.pick(mode, plan);
        if self.rights.own.is_none() && self.rights.returns(seen) {
            let line = self.pipe.control(SETTINGS, out)?;
            // Without an answer the narrowest settings count.
            let line = line.unwrap_or_default();
            let v = json::parse(&line).unwrap_or(Value::Null);
            self.rights.own = Some(configured(&v).into())
        }
        if !self.rights.able() {
            return Ok(Ready::Restart);
        }
        let Some(named) = self.rights.wanted(seen) else {
            return Ok(Ready::Yes);
        };
        let mut named = named.to_owned();
        loop {
            let line = self.pipe.control(&request(&named), out)?;
            let reply = line.as_deref().and_then(json::parse);
            match reply.and_then(|v| after(&v, &named)) {
                Some(real) if !plan || real == PLAN => {
                    self.rights.now(real, out);
                    return Ok(Ready::Yes);
                }
                // Refused. Never something freer: the user is asked instead.
                None if line.is_some() && !plan && named != ASK => named = ASK.into(),
                _ => return Ok(Ready::Restart),
            }
        }
    }
    /// Claude Code names a new session in its first turn. From then on whoever opens it
    /// after a crash has to find the word.
    pub(super) fn claude_named(&mut self, out: &mut dyn Sink) -> Result<(), String> {
        if self.rights.trace().is_none() {
            return Ok(());
        }
        mark(&mut self.lock, self.id.as_deref()).map_err(|e| {
            let why = trace::unsaved("mesajın durduruldu", &e);
            out.event(Event::Notice(why.clone()));
            why
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(mode: Mode, plan: bool) -> Chat {
        let chat = Chat::at(Connection::Claude, "/".into(), None).unwrap();
        Chat { mode, plan, ..chat }
    }
    fn past(word: Option<&str>, own: Option<&str>) -> Past {
        Past {
            word: word.map(str::to_owned),
            claude: own.map(str::to_owned),
            ..Past::default()
        }
    }

    #[test]
    fn only_a_pick_of_full_access_opens_the_way_to_it() {
        let none = past(None, None);
        for (mode, plan, named) in [
            (Mode::Provider, false, None),
            (Mode::Ask, false, Some("default")),
            (Mode::Edits, false, Some("acceptEdits")),
            (Mode::Auto, false, Some("auto")),
            (Mode::Full, true, Some("plan")),
            (Mode::Provider, true, Some("plan")),
        ] {
            let chat = chat(mode, plan);
            let wanted = named.map_or(vec![], |named| vec!["--permission-mode", named]);
            assert_eq!(flags(&chat, &none), wanted, "{mode:?}");
            assert!(!Modes::new(&chat, none.clone()).free);
        }
        let full = chat(Mode::Full, false);
        let free = "--allow-dangerously-skip-permissions";
        let wanted = ["--permission-mode", "bypassPermissions", free];
        assert_eq!(flags(&full, &none), wanted);
        assert!(Modes::new(&full, none.clone()).free);
        let background = Chat {
            background: true,
            ..full.clone()
        };
        assert!(flags(&background, &past(Some(CONFIG), None)).is_empty());
        let codex = Chat {
            connection: Connection::Codex,
            ..full
        };
        assert!(flags(&codex, &none).is_empty());
    }

    #[test]
    fn its_hired_sub_agents_get_what_is_picked_and_no_more_than_is_in_force() {
        let reach = |mode, plan, real: Option<&str>, before| {
            let mut modes = Modes::new(&chat(mode, plan), past(None, None));
            modes.pick(mode, plan);
            modes.real = real.map(str::to_owned);
            modes.reach(before)
        };
        use Mode::*;
        for (picked, real, given) in [
            (Full, "bypassPermissions", Full),
            // An administrator has ruled it out, or Claude Code has not agreed yet.
            (Full, "default", Ask),
            (Auto, "acceptEdits", Edits),
            (Ask, "bypassPermissions", Ask),
            // It has begun to plan by itself.
            (Full, "plan", Ask),
            (Edits, "dontAsk", Ask),
            // The user's own settings: what Claude Code says about them.
            (Provider, "default", Ask),
            (Provider, "acceptEdits", Edits),
            (Provider, "auto", Auto),
            (Provider, "bypassPermissions", Full),
            (Provider, "something new", Ask),
        ] {
            assert_eq!(reach(picked, false, Some(real), Full), given, "{real}");
            assert_eq!(reach(picked, true, Some(real), Full), Ask);
        }
        // Nobody knows it for a moment: it stays as it was, but the user can narrow it.
        assert_eq!(reach(Provider, false, None, Auto), Ask);
        assert_eq!(reach(Full, false, None, Edits), Edits);
        assert_eq!(reach(Ask, false, None, Full), Ask);
    }

    #[test]
    fn what_an_earlier_process_left_begins_with_the_narrowest() {
        let own = chat(Mode::Provider, false);
        let asks = ["--permission-mode", "default"];
        // The file is not asked for a mode, whatever it says.
        for word in ["config", "auto", "bypassPermissions", ""] {
            assert_eq!(flags(&own, &past(Some(word), None)), asks);
            assert_eq!(flags(&own, &past(Some(word), Some("acceptEdits"))), asks);
            // Claude Code itself told this window so, and its settings give it.
            assert!(flags(&own, &past(Some(word), Some(FULL))).is_empty());
        }
        assert!(flags(&own, &past(None, Some("acceptEdits"))).is_empty());
        let auto = chat(Mode::Auto, false);
        assert_eq!(flags(&auto, &past(Some(CONFIG), None))[1], "auto");
    }

    #[test]
    fn the_answers_of_claude_code_are_read_as_they_are_meant() {
        let read = |payload: &str| {
            let line = format!(r#"{{"response":{{{payload}}}}}"#);
            after(&json::parse(line.as_bytes()).unwrap(), "auto")
        };
        for (payload, mode) in [
            (
                r#""subtype":"success","response":{"mode":"default"}"#,
                Some("default"),
            ),
            (
                r#""subtype":"success","response":{"permissionMode":"plan"}"#,
                Some("plan"),
            ),
            // Not every host names it.
            (r#""subtype":"success""#, Some("auto")),
            (r#""subtype":"error","error":"off""#, None),
            ("", None),
        ] {
            assert_eq!(read(payload).as_deref(), mode, "{payload}");
        }
    }

    #[test]
    fn a_file_of_the_project_sets_nobody_free() {
        let read = |mode: &str, source: &str| {
            let settings = format!(r#"{{"permissions":{{"defaultMode":{mode}}}}}"#);
            let line = format!(
                r#"{{"response":{{"response":{{"effective":{settings},"sources":[{{"source":"{source}","settings":{settings}}}]}}}}}}"#
            );
            configured(&json::parse(line.as_bytes()).unwrap())
        };
        for source in ["userSettings", "policySettings"] {
            assert_eq!(read(r#""auto""#, source), "auto");
            assert_eq!(read(r#""bypassPermissions""#, source), "bypassPermissions");
        }
        for source in ["projectSettings", "localSettings", "", "yeni"] {
            assert_eq!(read(r#""auto""#, source), "default");
            assert_eq!(read(r#""bypassPermissions""#, source), "default");
            assert_eq!(read(r#""acceptEdits""#, source), "acceptEdits");
            for other in [r#""manual""#, r#""yolo""#, "null", "5"] {
                assert_eq!(read(other, source), "default");
            }
        }
        assert_eq!(configured(&Value::Null), "default");
    }
}
