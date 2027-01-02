//! Owned by the worker which constructed it. No global cwd, environment or HTTP state.
use crate::{
    acp,
    agents::Roster,
    api::Api,
    chat::Chat,
    chores::Chore,
    connection::Connection,
    fork,
    http::Transport,
    mode::Mode,
    model::safe_id,
    picture::{self, Picture},
    servers::{Order, Server},
    stream::{Event, Sink},
    subscription::{
        Backend, Ready, Winding,
        trace::{self, Past},
    },
    system, takeover,
};
use std::{env, path::Path, sync::Arc, thread, time::Duration};

const CREW: &str = "Bu ayar için asistanın yeniden başlaması gerekiyor, bu da çalışan alt ajanları durdurur. Mesajın gönderilmedi. Bitmelerini bekle, onları durdur ya da ayarı eski haline getir.";
/// Commands do end with it. One of them can be a server that never stops by itself, and nobody
/// would get the setting then.
const CHORES: &str = "Bu ayar için asistan yeniden başladı. Arkada çalışan işleri de durdu.";
/// The user reads why a command in the background is gone.
pub fn chores_ended(notice: &str) -> bool {
    notice == CHORES
}
/// Nothing was sent, because that would have ended sub-agents.
pub fn crew_kept(notice: &str) -> bool {
    notice == CREW
}
/// The user reads why nothing was sent.
fn told(why: String, out: &mut dyn Sink) -> String {
    out.event(Event::Notice(why.clone()));
    why
}

/// The lock of the session, also when another Ortak still has it and lets go.
fn claim(c: Connection, id: &str, out: &mut dyn Sink) -> Result<system::Lock, String> {
    takeover::take(takeover::key(c, id), out, || system::session_lock(c, id))
}

#[derive(Default)]
pub struct Engine {
    subscription: Option<Backend>,
    /// The connection while a stopped turn comes to its end. Above the lock, because
    /// the process has to be gone before another one may open the session.
    winding: Option<Winding>,
    /// The session of the last connection, and what the next one has to know of it.
    past: Option<(String, Past)>,
    /// The chat went on without this connection.
    outgrown: bool,
    /// Whoever owns the engine shows what an assistant says by itself between two turns,
    /// with `listen`.
    pub heeds: bool,
    api: Option<Api>,
    pub local: Option<acp::Client>,
    /// The connection shares it during a turn. It is given back with the last holder.
    lock: Option<Arc<system::Lock>>,
    pub transport: Option<fn() -> Box<dyn Transport>>,
    /// Another Ortak wants the chat, but something still runs here.
    busy: Option<system::Lock>,
    /// What the window has to be told of the time between two turns.
    said: Vec<Event>,
    /// What the commands of the chat have started. It outlives the connection.
    outside: crate::archive::crew::Outside,
}
/// Stands for the window between two turns.
struct Aside<'a> {
    hud: &'a mut crate::hud::Hud,
    said: &'a mut Vec<Event>,
}
impl Sink for Aside<'_> {
    fn state(&mut self) -> &mut crate::hud::Hud {
        self.hud
    }
    fn push(&mut self, _: &str) {}
    fn event(&mut self, e: Event) {
        self.said.push(e)
    }
}
impl Engine {
    #[cfg(all(test, unix))]
    pub(crate) fn with(conn: Backend) -> Self {
        Self {
            subscription: Some(conn),
            heeds: true,
            ..Self::default()
        }
    }
    #[cfg(all(test, unix))]
    pub(crate) fn subscription_mut(&mut self) -> &mut Backend {
        self.subscription.as_mut().unwrap()
    }
    /// Another engine goes on with the same chat. What the commands of the chat have started
    /// is looked after all the same.
    pub fn renew(&mut self, next: Self) {
        self.outside.rest();
        let outside = std::mem::take(&mut self.outside);
        *self = next;
        self.outside = outside
    }
    /// Reads what comes between two messages. True when the sub-agents have changed.
    pub fn idle(&mut self, h: &mut crate::hud::Hud) -> bool {
        let changed = self.between(h);
        let crew = &mut h.progress.agents;
        let conn = self.subscription.as_mut();
        let counted = conn.is_some_and(|conn| conn.count_crew(crew));
        self.outside.look(crew) || counted || changed
    }
    fn between(&mut self, h: &mut crate::hud::Hud) -> bool {
        if let Some(local) = &mut self.local {
            local.look()
        }
        let r = &mut h.progress.agents;
        if !self.works(r) && !self.attends() && !self.tends() {
            return false;
        }
        if let Some(b) = &mut self.subscription {
            let changed = b.idle(r);
            b.lock = self.lock.clone();
            let said = &mut self.said;
            b.pass_on(&mut Aside { hud: h, said });
            b.lock = None;
            changed
        } else if self.winding.is_some() {
            r.stopped();
            true
        } else if r.running() {
            r.disconnected();
            true
        } else {
            false
        }
    }
    /// The user has picked another mode between two turns. What goes on beside the chat, and
    /// what the assistant says by itself, keeps to it from now on. Only Codex cannot do that:
    /// it takes a mode with a message.
    pub fn rule(&mut self, mode: Mode) {
        if let Some(conn) = &mut self.subscription {
            conn.rule(mode)
        }
        if let Some(local) = &mut self.local {
            local.rule(mode)
        }
    }
    /// What the window has to be told since the last look.
    pub fn news(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.said)
    }
    /// The chat that nobody else can go on with because of this engine.
    pub fn holds(&self) -> Option<u64> {
        if let Some(local) = &self.local {
            return local.holds();
        }
        if let Some(api) = &self.api {
            return Some(api.key());
        }
        self.lock.as_ref().map(|lock| lock.key())
    }
    /// To be called now and then between two messages: another Ortak that has a message for
    /// the chat gets it. `working` when something of the last answer still runs. The next
    /// message here takes the chat back in the same way.
    pub fn hand_over(&mut self, working: bool) -> bool {
        let Some(key) = self.holds().filter(|&key| takeover::wanted(key)) else {
            self.busy = None;
            return false;
        };
        if working || !self.can_release() {
            if self.busy.is_none() {
                self.busy = takeover::busy(key)
            }
            return false;
        }
        // The process has to be gone before another one may open the session.
        self.winding = None;
        drop(self.disconnect());
        self.local = None;
        self.api = None;
        self.lock = None;
        self.busy = None;
        true
    }
    /// A stopped turn may still be waiting for its process to finish.
    pub fn can_release(&self) -> bool {
        self.winding.as_ref().is_none_or(|w| w.over()) && !self.talks() && self.chores().is_empty()
    }
    /// Something of the last answer still works: a sub-agent of `crew`, a command that was
    /// left running, or the assistant itself without having been asked. All of that ends
    /// with this engine.
    pub fn works(&self, crew: &Roster) -> bool {
        crew.running() || self.talks() || !self.chores().is_empty()
    }
    /// The part of it that comes to an end by itself, unlike a server.
    pub fn unfinished(&self, crew: &Roster) -> bool {
        self.helped(crew) || self.talks()
    }
    /// Sub-agents or a workflow go on.
    pub fn helped(&self, crew: &Roster) -> bool {
        let conn = self.subscription.as_ref();
        crew.running() || conn.is_some_and(|conn| conn.chores.workflow())
    }
    /// The assistant speaks without having been asked.
    pub fn talks(&self) -> bool {
        let local = self.local.as_ref().is_some_and(acp::Client::talks);
        local || self.subscription.as_ref().is_some_and(Backend::talks)
    }
    /// Nobody listens to what the assistant has begun to say by itself.
    pub fn unheard(&mut self) {
        if let Some(conn) = &mut self.subscription {
            conn.unheard()
        }
        if let Some(local) = &mut self.local {
            local.unheard()
        }
    }
    /// Ends everything that still works beside the chat.
    pub(crate) fn stop(&mut self, crew: &mut Roster) {
        if let Some(conn) = self.disconnect() {
            self.winding = Winding::start(conn, crew)
        }
        // A command ends only with its program. The next message opens the session again.
        self.local
            .take_if(|local| !local.left().is_empty() || local.talks());
        crew.stopped()
    }
    /// Something can still come before the next message.
    pub fn attends(&self) -> bool {
        let conn = self.subscription.as_ref();
        let local = self.local.as_ref();
        self.heeds
            && (conn.is_some_and(Backend::attends) || local.is_some_and(acp::Client::attends))
    }
    /// The assistant has begun to answer without a message. `listen` reads it.
    pub fn speaks(&self) -> bool {
        let local = self.local.as_ref().is_some_and(acp::Client::speaks);
        local || self.subscription.as_ref().is_some_and(Backend::speaks)
    }
    /// The commands that run on without the assistant waiting for them.
    pub fn chores(&self) -> &[Chore] {
        match (&self.subscription, &self.local) {
            (Some(conn), _) => conn.chores.rows(),
            (None, Some(local)) => local.left(),
            (None, None) => &[],
        }
    }
    /// The MCP servers of the assistant. None while it has no process.
    pub fn servers(&self) -> &[Server] {
        let conn = self.subscription.as_ref();
        conn.map_or(&[], Backend::servers)
    }
    /// A question about them waits for its answer, so `idle` has to be called.
    pub fn tends(&self) -> bool {
        self.subscription.as_ref().is_some_and(Backend::tends)
    }
    /// Connects one of them again, or switches it off or on.
    pub fn order_server(&mut self, order: Order) {
        if let Some(conn) = &mut self.subscription {
            // An assistant that is gone is noticed by the next look.
            let _ = conn.order_server(order);
        }
    }
    /// Ends one of them, or a sub-agent of `crew`, by its name.
    pub fn end(&mut self, id: &str, crew: &Roster) -> Result<(), String> {
        let conn = self.subscription.as_mut();
        conn.map_or(Ok(()), |conn| conn.end(id, crew))
    }
    /// A turn that the assistant began by itself, as after a command it left running.
    pub fn listen(&mut self, chat: &mut Chat, out: &mut dyn Sink) -> Result<(), String> {
        if self.local.is_some() {
            return self.listen_local(chat, out);
        }
        let Some(conn) = self.subscription.as_mut().filter(|conn| conn.talks()) else {
            return Ok(());
        };
        out.session(chat);
        let _busy = self.lock.as_ref().and_then(|l| takeover::busy(l.key()));
        conn.lock = self.lock.clone();
        conn.heard_with(chat.rights().0);
        let result = conn.listen(out);
        conn.reported_diff.clear();
        conn.lock = None;
        if let Some(mode) = conn.picked() {
            chat.mode = mode
        }
        if let Some(lock) = &self.lock {
            let _ = trace::write(lock, conn.trace());
        }
        if result.is_ok() {
            out.event(Event::Stop("Tamamlandı".into()))
        } else {
            self.broke_off(out, true)
        }
        result
    }
    fn listen_local(&mut self, chat: &mut Chat, out: &mut dyn Sink) -> Result<(), String> {
        let Some(client) = self.local.as_mut().filter(|local| local.speaks()) else {
            return Ok(());
        };
        out.session(chat);
        let _busy = client.holds().and_then(takeover::busy);
        client.rule(chat.rights().0);
        let result = client.listen(out);
        if let Some(mode) = client.picked() {
            chat.mode = mode
        }
        self.sync(chat);
        if result.is_err() {
            self.local = None
        }
        result
    }
    /// A turn without a good end takes the connection with it, and that takes the sub-agents.
    fn broke_off(&mut self, out: &mut dyn Sink, winds: bool) {
        let Some(conn) = self.disconnect().filter(|_| out.cancelled()) else {
            return;
        };
        let crew = &mut out.state().progress.agents;
        if winds {
            self.winding = Winding::start(conn, crew)
        }
        if crew.running() {
            // The user has ended them, so nobody has to wonder what became of them.
            crew.stopped();
            out.agents()
        }
    }
    /// False when only a new process can do what the chat asks for now.
    fn adapts(&mut self, chat: &Chat, crew: bool) -> bool {
        let conn = self.subscription.as_mut();
        conn.is_none_or(|conn| conn.reconfigure(chat, crew))
    }
    /// Another process does it. That never ends a sub-agent: it works for something that the
    /// user has asked for, and a setting that has changed since does not take that back.
    fn restart(&mut self, out: &mut dyn Sink) -> Result<(), String> {
        if self.subscription.is_some() && out.state().progress.agents.running() {
            return Err(told(CREW.into(), out));
        }
        let ends = !self.chores().is_empty();
        self.let_go(out);
        if ends {
            out.event(Event::Notice(CHORES.into()))
        }
        Ok(())
    }
    /// The next message gets a new process. The commands of this one end with it.
    fn let_go(&mut self, out: &mut dyn Sink) {
        if !self.chores().is_empty() {
            out.event(Event::Chores(Vec::new()))
        }
        self.disconnect();
    }
    /// Somebody has gone on with the chat outside of this engine, as in a terminal. An
    /// assistant reads its log only when it starts, so the next message needs a new one.
    pub fn outgrow(&mut self) {
        self.outgrown = true
    }
    fn disconnect(&mut self) -> Option<Backend> {
        let conn = self.subscription.take()?;
        self.outside.rest();
        self.past = conn.id.clone().map(|id| (id, conn.past()));
        Some(conn)
    }
    /// Waits until the turn that the user stopped is over. The message would join it.
    fn settle(&mut self, chat: &Chat, out: &mut dyn Sink) -> Result<(), String> {
        let Some(winding) = &self.winding else {
            return Ok(());
        };
        out.state().progress.phase = "Önceki yanıt durduruluyor".into();
        while !winding.over() {
            out.refresh();
            if out.cancelled() {
                return Err("İstek durduruldu.".into());
            }
            thread::sleep(Duration::from_millis(24))
        }
        let conn = self.winding.take().and_then(Winding::finish);
        self.subscription = conn.filter(|conn| conn.id == chat.id);
        Ok(())
    }
    fn connect(&mut self, chat: &mut Chat, out: &mut dyn Sink) -> Result<(), String> {
        out.state().moved(chat.account);
        // What an earlier message has begun ended with the connection before.
        if out.state().progress.agents.running() {
            out.state().progress.agents.disconnected();
            out.agents()
        }
        let mut past = match &self.past {
            Some((id, past)) if chat.id.as_ref() == Some(id) => past.clone(),
            _ => Past::default(),
        };
        // The file counts, but nothing that happens to it makes this window forget.
        let word = self.lock.as_ref().and_then(|lock| trace::read(lock));
        past.word = word.or(past.word);
        if chat.id.is_none() && chat.fork.is_some() && !chat.background {
            // A copy could bring the mode of the other chat along.
            past.word = Some(trace::CONFIG.into())
        }
        let blind = past.word.is_none();
        let mut conn = Backend::connect(chat, past, out)?;
        conn.heeded = self.heeds;
        conn.outside = self.outside.goes_on(chat);
        // A provider can resolve a stored alias to its canonical thread ID.
        // Acquire that lock before releasing the alias or sending the first prompt.
        if let Some(id) = conn.id.as_ref().filter(|s| safe_id(s))
            && chat.id.as_ref() != Some(id)
        {
            let lock = claim(chat.connection, id, out)?;
            let left = blind && trace::read(&lock).is_some();
            self.lock = Some(Arc::new(lock));
            chat.id = Some(id.clone());
            (chat.source, chat.fork) = (None, None);
            if left {
                // Only now is it known that a mode has to be taken back.
                drop(conn);
                return self.connect(chat, out);
            }
        }
        self.subscription = Some(conn);
        Ok(())
    }
    /// Opens a connection if there is none, and has it do what the chat asks for.
    fn ready(&mut self, chat: &mut Chat, out: &mut dyn Sink) -> Result<(), String> {
        for _ in 0..2 {
            if self.subscription.is_none() {
                self.connect(chat, out)?
            }
            let conn = self
                .subscription
                .as_mut()
                .ok_or("Abonelik bağlantısı bulunamadı.")?;
            match conn.prepare(chat, out) {
                Ok(Ready::Yes) => return Ok(()),
                Ok(Ready::Restart) => self.restart(out)?,
                Ok(Ready::No(why)) => {
                    out.event(Event::Notice(why.clone()));
                    return Err(why);
                }
                Err(why) => {
                    self.disconnect();
                    return Err(why);
                }
            }
        }
        let why =
            "Asistan bu ayarlarla başlatılamadı. Başka bir mod veya model seçip yeniden gönder.";
        out.event(Event::Notice(why.into()));
        Err(why.into())
    }
    pub fn open(
        &mut self,
        chat: &mut Chat,
        history: bool,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        if self.local.is_none() {
            let mut choices = chat.acp_choice.clone();
            if chat.id.is_none() {
                choices.model = chat.model.clone();
                choices.effort = chat.effort.clone();
            }
            // An ACP client holds unsent personal instructions until its first
            // prompt. Commit its session ID only after setup succeeds too.
            let mut opening = chat.clone();
            let mut client = acp::Client::open(&mut opening, history, out)?;
            // Do not retain a partially configured client on failure. A retry
            // must never silently send with the provider's default settings.
            for (kind, choice) in [
                ("mode", &choices.mode),
                ("model", &choices.model),
                ("effort", &choices.effort),
            ] {
                if let Some(value) = choice {
                    client.configure(kind, value, out)?;
                }
            }
            if chat.id.is_some()
                && choices.model.is_none()
                && let Some(model) = &chat.model
            {
                let effort = choices.effort.as_deref().or(chat.effort.as_deref());
                let (model, effort) = client.as_before(model, effort, out)?;
                choices.effort = effort.or(choices.effort);
                choices.model = model
            }
            client.news(out);
            self.local = Some(client);
            // The next connection begins with the defaults of the agent again.
            opening.acp_choice = choices;
            *chat = opening;
        }
        self.sync(chat);
        Ok(())
    }
    fn sync(&self, chat: &mut Chat) {
        if let Some(c) = &self.local {
            let current = |s: &str| (!s.is_empty()).then(|| s.to_owned());
            chat.model = current(&c.settings.model.current);
            chat.effort = current(&c.settings.effort.current);
            // What was chosen may have changed since, as a mode does with the plan.
            let keep = &mut chat.acp_choice;
            for (choice, now) in [
                (&mut keep.model, &c.settings.model.current),
                (&mut keep.effort, &c.settings.effort.current),
                (&mut keep.mode, &c.settings.mode.current),
            ] {
                *choice = choice.take().and_then(|_| current(now))
            }
        }
    }
    pub fn configure(
        &mut self,
        chat: &mut Chat,
        kind: &str,
        value: &str,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        if self.local.is_none() && chat.connection.profile().is_some() {
            // A cached picker can be used before the first turn or after an idle release.
            // Don't reapply a stale choice just before replacing it.
            let mut opening = chat.clone();
            if kind == "model" {
                opening.acp_choice.model = None;
                opening.acp_choice.effort = None;
                opening.model = None;
                opening.effort = None;
            } else if kind == "effort" {
                opening.acp_choice.effort = None;
                if opening.id.is_none() {
                    opening.effort = None;
                }
            } else if kind == "mode" {
                opening.acp_choice.mode = None;
            }
            let result = self.open(&mut opening, false, out);
            if self.local.is_some() {
                *chat = opening;
                self.sync(chat);
            }
            result?;
        }
        let client = self.local.as_mut().ok_or("Önce modelleri yükle.")?;
        client.configure(kind, value, out)?;
        client.news(out);
        let choice = &mut chat.acp_choice;
        match kind {
            "model" => choice.model = Some(value.into()),
            "effort" => choice.effort = Some(value.into()),
            _ => choice.mode = Some(value.into()),
        }
        self.sync(chat);
        Ok(())
    }
    pub fn send(
        &mut self,
        chat: &mut Chat,
        base: &Path,
        text: &str,
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        self.send_with(chat, base, text, &[], out)
    }
    /// A message with pictures. What counts are the files as they are now.
    pub fn send_with(
        &mut self,
        chat: &mut Chat,
        base: &Path,
        text: &str,
        pictures: &[Picture],
        out: &mut dyn Sink,
    ) -> Result<(), String> {
        if text.is_empty() || text.len() > 96 * 1024 {
            return Err("Mesaj sınırı 96 KiB.".into());
        }
        let pictures = &picture::again(pictures).map_err(|why| told(why, out))?;
        if chat.connection.api() && !pictures.iter().all(Picture::is_from_phone) {
            let why = "Doğrudan API sohbetleri yalnızca metin taşır, görsel eklenemez.";
            return Err(told(why.into(), out));
        }
        if !chat.cwd.is_absolute() || !chat.cwd.is_dir() {
            return Err("Proje dizini bulunamadı.".into());
        }
        chat.last_diff = None;
        let p = chat.connection.provider();
        if chat.connection.profile().is_some() {
            self.open(chat, false, out)?;
            out.session(chat);
            let _busy = self.holds().and_then(takeover::busy);
            let client = self.local.as_mut().ok_or("ACP bağlantısı yok.")?;
            if !pictures.is_empty() && !client.caps.pictures {
                let why = format!("{} görsel kabul etmiyor.", chat.connection.label());
                return Err(told(why, out));
            }
            client.rule(chat.rights().0);
            let asked = crate::subagents::asked(chat);
            let result = client.send_with_limit(text, pictures, asked, out);
            if let Some(mode) = client.picked() {
                chat.mode = mode
            }
            self.sync(chat);
            if result.is_err() {
                self.local = None
            }
            return result;
        }
        if chat.connection.api() {
            if env::var(p.key()).map_or(true, |s| s.is_empty()) {
                out.event(Event::Failure(crate::failure::Failure::of(
                    crate::failure::Kind::Login,
                )));
                return Err(format!(
                    "{} tanımlı değil. Abonelik için /sub kullan.",
                    p.key()
                ));
            }
            if self.api.is_none() {
                let id = chat.id.as_deref();
                let open = || match self.transport {
                    Some(transport) => Api::with_transport(base, id, p, transport()),
                    None => Api::open(base, id, p),
                };
                self.api = Some(match id {
                    Some(id) => takeover::take(crate::api::key(p, id), out, open)?,
                    None => open()?,
                })
            }
            let _busy = self.holds().and_then(takeover::busy);
            let api = self.api.as_mut().ok_or("API bağlantısı bulunamadı.")?;
            api.journal.effort = chat.effort.clone();
            if let Some(t) = api.send_with(chat.model_name(), &chat.cwd, text, pictures, out)? {
                out.state().record(t)
            }
            chat.interrupted = false;
            chat.id = Some(api.journal.id().into());
            chat.source = Some(
                base.join("sessions")
                    .join(format!("{}.jsonl", api.journal.id())),
            );
            return Ok(());
        }
        self.settle(chat, out)?;
        // A program that has ended by itself since cannot take the message either.
        let ended = self.subscription.as_mut().is_some_and(Backend::ended);
        if std::mem::take(&mut self.outgrown) || ended {
            self.let_go(out)
        }
        if self.lock.is_none()
            && let Some(id) = &chat.id
        {
            self.lock = Some(Arc::new(claim(chat.connection, id, out)?))
        }
        let _busy = self.holds().and_then(takeover::busy);
        if !self.adapts(chat, out.state().progress.agents.running()) {
            self.restart(out)?
        }
        self.ready(chat, out)?;
        let conn = self
            .subscription
            .as_mut()
            .ok_or("Abonelik bağlantısı bulunamadı.")?;
        if let Some(why) = conn.keeps(text) {
            return Err(told(why.into(), out));
        }
        out.session(chat);
        let before = (matches!(
            p,
            crate::model::Provider::Codex | crate::model::Provider::Claude
        ) && !chat.background)
            .then(|| crate::git::opinion::Snapshot::capture(&chat.cwd, "--all").ok())
            .flatten();
        if let (Some(lock), Some(word)) = (&self.lock, conn.trace()) {
            trace::write(lock, Some(word)).map_err(|e| {
                let why = trace::unsaved("mesajın gönderilmedi", &e);
                out.event(Event::Notice(why.clone()));
                why
            })?
        }
        conn.lock = self.lock.clone();
        conn.reported_diff.clear();
        let result = conn
            .send(text, pictures, out)
            .and_then(|()| conn.takes_typed(text, chat, out));
        let result = match result {
            Err(why) if conn.id.is_none() => Err(fork::failed(chat, why, out)),
            result => result,
        };
        if let Some(mode) = conn.picked() {
            chat.mode = mode
        }
        let loose = conn.loose();
        if result.is_ok() && !conn.reported_diff.is_empty() {
            chat.last_diff = before.and_then(|b| b.finish(&conn.reported_diff));
        }
        conn.reported_diff.clear();
        let held = conn.lock.take();
        if let Some(id) = conn.id.as_ref().filter(|id| safe_id(id))
            && chat.id.as_ref() != Some(id)
        {
            crate::accounts::follow(chat, id);
            (chat.source, chat.fork) = (None, None);
            chat.id = Some(id.clone());
            // A new session can have its lock since it was named.
            self.lock = match held {
                Some(lock) if self.lock.is_none() => Some(lock),
                _ => Some(Arc::new(system::session_lock(chat.connection, id)?)),
            }
        }
        if let Some(lock) = self.lock.as_ref().filter(|_| !chat.background) {
            // A word that stays by mistake only makes the next process careful.
            let _ = trace::write(lock, conn.trace());
        }
        if result.is_ok() {
            out.event(Event::Stop("Tamamlandı".into()));
            if loose && !self.works(&out.state().progress.agents) {
                // Nobody would see what it still does.
                self.disconnect();
            }
        } else {
            self.broke_off(out, !chat.background)
        }
        result
    }
}
pub struct Probe(pub crate::hud::Hud);
impl Probe {
    pub fn new(chat: &Chat) -> Self {
        Self(crate::hud::Hud::new(chat, &Default::default()))
    }
}
impl Sink for Probe {
    fn state(&mut self) -> &mut crate::hud::Hud {
        &mut self.0
    }
    fn push(&mut self, _: &str) {}
}
