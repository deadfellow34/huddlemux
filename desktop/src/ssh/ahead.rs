//! The queue of another computer can be ahead of what this window knows of it: nobody has read
//! the message yet that began the turn, one has gone into the answer meanwhile, or another
//! window has changed something. The host refuses a change then, as it should, and nobody has
//! to connect again for that. The window looks at the queue there and does what was meant, as
//! long as the message still is the one that the user saw.
use super::{events::restore_queue, transport::Pipe, *};
use huddlemux_core::queue::Entry;

/// How the refusal of a host begins.
pub(super) const CONFLICT: &str = "Uzak sıra değişti";
/// For what the window could not settle by itself.
pub(super) const CHANGED: &str = "Sıra başka bir pencerede değişti. Güncel hâli aşağıda duruyor. Gitmesi için “Sırayı sürdür” düğmesine bas.";
/// A host as old as 0.23.6 does not go on with a queue before its first message was read.
const UNREAD: &str = "Giden mesaj henüz okunmadı. Okununca “Sırayı sürdür” düğmesine yeniden bas.";
/// So often the same is asked for, each time after a look at the queue.
const TRIES: u8 = 3;
/// So long a message waits until it is tried again when the one before it has not been read.
const AGAIN: Duration = Duration::from_secs(2);

/// What is known of the messages for the running answer beyond the queue itself.
#[derive(Default)]
pub struct Ahead {
    /// So often the host has refused one in a row, although nothing was in its way.
    refusals: u8,
    /// None is tried before this moment.
    after: Option<Instant>,
    /// The message on its way was not sent by this window, or before the connection broke. The
    /// host counts it already, and only its ticket tells which one it is.
    joined: bool,
    /// Something was to go into the running answer, and nothing could so far: nobody has read
    /// the message that began it.
    shut: bool,
}
impl Ahead {
    pub(super) fn joined(&self) -> bool {
        self.joined
    }
    /// This window sends one itself, so the numbers of both sides agree again.
    pub(super) fn sends(&mut self) {
        (self.joined, self.shut) = (false, false)
    }
    /// The host has taken a message of this window.
    pub(super) fn heard(&mut self) {
        *self = Self::default()
    }
}

/// The ticket of the message that the host has reserved and nobody has read yet.
fn claimed(there: &Value) -> Option<&str> {
    there["claimed"].as_str().filter(|id| !id.is_empty())
}
fn in_doubt(there: &Value) -> bool {
    number(there, "uncertain") != 0
}
fn accepted(there: &Value, id: u64) -> bool {
    items(&there["accepted"]).iter().any(|n| *n == id)
}
/// Over there it still is the message that is known here.
fn same(row: &Value, known: &Entry) -> bool {
    let files = |n: usize| known.expected_files.is_none_or(|known| known == n);
    row["id"] == known.id
        && row["turn"] == known.turn
        && row["text"] == known.text.as_str()
        && number(row, "file_revision") == known.file_revision
        && row["expected_files"]
            .as_u64()
            .is_none_or(|n| files(n as usize))
}
/// A snapshot may also include the reserved turn starter that a mutation
/// reply hid from this window. It is not part of a relative move.
fn waiting_rows<'a>(there: &'a Value, known: &[Entry]) -> &'a [Value] {
    let mut rows = items(&there["rows"]);
    if claimed(there).is_some()
        && there["steering"] != true
        && rows
            .first()
            .is_some_and(|first| known.iter().all(|e| first["id"] != e.id))
    {
        rows = &rows[1..];
    }
    rows
}
fn unchanged_prefix(rows: &[Value], known: &[Entry]) -> bool {
    rows.len() >= known.len() && rows.iter().zip(known).all(|(row, old)| same(row, old))
}
/// Resume releases every waiting row in order.
pub(super) fn same_waiting(there: &Value, known: &[Entry]) -> bool {
    let rows = waiting_rows(there, known);
    rows.len() == known.len() && unchanged_prefix(rows, known)
}
/// A look at the queue shows the message that began the turn as its first one, and the queue as
/// paused until somebody has read it. The answer to a change leaves both out.
fn as_answer(there: &Value) -> Value {
    let mut there = there.clone();
    if claimed(&there).is_some() {
        there["paused"] = json!(there["resume"] != true);
        if there["steering"] != true
            && let Some(rows) = there["rows"].as_array_mut()
            && !rows.is_empty()
        {
            rows.remove(0);
        }
    }
    there
}
fn look(req: &Value) -> Value {
    json!({"op":"queue","change":"snapshot","project":req["project"],"key":req["key"],
        "revision":req["revision"]})
}

/// What becomes of a change that was refused, after a look at the queue.
#[derive(Debug, PartialEq)]
enum Meant {
    /// It means the same as before.
    Again,
    /// It is so already.
    Done,
    /// The user has to see it first.
    Else,
}
fn meant(req: &Value, there: &Value, known: &[Entry]) -> Meant {
    let held = claimed(there).is_some() || in_doubt(there);
    let (rows, key) = (items(&there["rows"]), number(req, "entry"));
    let place = rows.iter().position(|row| number(row, "id") == key);
    let selected = known.iter().find(|e| e.id == key);
    let stays = place.is_some_and(|i| selected.is_some_and(|e| same(&rows[i], e)));
    // Nothing takes the place of a message that is reserved.
    let free = |from: usize| !held || place.is_some_and(|i| i >= from);
    match req["change"].as_str().unwrap_or_default() {
        "add" | "pause" => Meant::Again,
        "resume" if !same_waiting(there, known) => Meant::Else,
        "resume" if there["resume"] == true => Meant::Done,
        "resume" if !held => Meant::Again,
        "remove" if place.is_none() => Meant::Done,
        // Repeating a move against a reordered queue can apply it twice.
        // A pure append does not disturb the order this window saw.
        "up" | "down" | "end" if !unchanged_prefix(waiting_rows(there, known), known) => {
            Meant::Else
        }
        "edit" | "remove" | "down" | "end" if stays && free(1) => Meant::Again,
        "up" if stays && free(2) => Meant::Again,
        _ => Meant::Else,
    }
}
/// Asks the host for something about its queue. What cannot be settled here comes back as a
/// conflict, with the queue as it stands there.
pub(super) fn asks(pipe: &Pipe, mut req: Value, known: &[Entry]) -> Result<(u64, Value), String> {
    let mut tries = 1;
    loop {
        let why = match pipe.exchange(req.clone()) {
            Err(e) if e.starts_with(CONFLICT) => e,
            other => return other,
        };
        let Ok((seq, there)) = pipe.exchange(look(&req)) else {
            return Err(why);
        };
        match meant(&req, &there, known) {
            Meant::Again if tries < TRIES => req["version"] = there["version"].clone(),
            Meant::Done => return Ok((seq, as_answer(&there))),
            _ => return Ok((seq, json!({"conflict":there,"reason":why,"asked":req}))),
        }
        tries += 1
    }
}

impl Target {
    /// What is to go into the answer waits: nobody has read the message that began it yet, or
    /// the host has just said so.
    pub(super) fn holds_directions(&mut self) -> bool {
        if self.delivery.first_unread() {
            self.delivery.sooner(AGAIN);
            self.ahead.shut = true;
            return true;
        }
        self.ahead.after.is_some_and(|at| at > Instant::now())
    }
}
impl Tab {
    /// Nobody has read the message yet that began the turn. The host has reserved it.
    pub(crate) fn first_unread(&self) -> bool {
        let s = self.ssh.as_ref();
        s.is_some_and(|s| s.delivery.first_unread())
    }
    /// That message, when this window found it so after a break. It is the first one of the
    /// queue as well then, until somebody has read it.
    pub(crate) fn watched_first(&self) -> Option<u64> {
        self.ssh.as_ref()?.delivery.active_entry
    }
    /// The host has reserved this message for the running answer, whoever has sent it.
    pub(super) fn on_its_way(&mut self, id: u64, ticket: &str) {
        let rows = self.followups.queue.rows();
        let text = rows.iter().find(|e| e.id == id).map(|e| e.text.clone());
        let (Some(text), None) = (text, &self.followups.direction) else {
            return;
        };
        let Some(s) = &mut self.ssh else { return };
        if !s.delivery.steers_again(id, ticket) {
            return;
        }
        s.ahead.joined = true;
        self.on_way(text, Some(id));
        self.followups.can_steer = true
    }
    /// The answer is over. What was to go into it and found no way in goes after it, like
    /// everything else in the queue. One that was stopped or has failed leaves that to the user.
    pub(crate) fn found_no_way_in(&mut self, well: bool) {
        let s = self.ssh.as_mut();
        let shut = s.is_some_and(|s| std::mem::take(&mut s.ahead.shut));
        if shut && well && self.followups.direction.is_none() {
            self.followups.unmark_all()
        }
    }
    /// The queue as it stands there. What was paused here stays paused.
    fn takes_queue(&mut self, there: &Value) -> bool {
        let paused = self.followups.queue.paused;
        let took = restore_queue(self, &as_answer(there), false).is_ok();
        if paused {
            self.followups.queue.pause()
        }
        took
    }
    /// The local files or request to steer would end up on a different row after a retry.
    fn selection_changed(&self, there: &Value) -> bool {
        let (f, rows) = (&self.followups, items(&there["rows"]));
        let gone = |e: &Entry| !rows.iter().any(|row| same(row, e));
        f.queue
            .rows()
            .iter()
            .any(|e| (f.wants_steer(e.id) || !f.pictures(e.id).is_empty()) && gone(e))
    }
    /// The host has not taken a message of the queue for the running answer. False when the
    /// user has to look at the queue.
    fn not_steered(&mut self, count: u64, there: &Value) -> bool {
        let Some(s) = &mut self.ssh else { return true };
        let f = &mut self.followups;
        let rows = f.queue.rows().iter();
        let row = f
            .steered_id()
            .and_then(|id| rows.clone().find(|e| e.id == id));
        // A row can be edited and then sent by another window before our request.
        // Only the receipt for this particular send confirms the words we saw.
        let confirmed = row.filter(|row| {
            let ticket = s.delivery.upload_ticket(row.id);
            accepted(there, row.id)
                && !ticket.is_empty()
                && there["accepted_deliveries"][row.id.to_string()] == ticket
        });
        if let Some(row) = confirmed
            && let Some(text) = f.direction.take()
        {
            s.delivery.accepted();
            s.delivery.accepted_steer(row.id);
            s.ahead.heard();
            self.steered(text);
            return !self.selection_changed(there) && self.takes_queue(there);
        }
        s.steer_serial = count.saturating_sub(1);
        s.delivery.steer_refused();
        let Some(row) = row.cloned().filter(|row| !accepted(there, row.id)) else {
            f.stays();
            return false;
        };
        f.stays();
        let stands = items(&there["rows"]).iter().any(|there| same(there, &row));
        if in_doubt(there) || !stands || self.selection_changed(there) || !self.takes_queue(there) {
            return false;
        }
        self.tries_again(row.id, there)
    }
    fn tries_again(&mut self, id: u64, there: &Value) -> bool {
        let ticket = claimed(there);
        if let Some(ticket) = ticket.filter(|_| there["steering"] == true) {
            let first = items(&there["rows"]).first();
            self.on_its_way(first.map_or(0, |row| number(row, "id")), ticket);
        }
        let Some(s) = &mut self.ssh else { return true };
        s.ahead.shut = ticket.is_some() && there["steering"] != true;
        if ticket.is_none() {
            s.ahead.refusals += 1
        }
        if s.ahead.refusals >= TRIES {
            return false;
        }
        s.ahead.after = ticket.map(|_| Instant::now() + AGAIN);
        self.followups.steers_first(id);
        true
    }
}
impl App {
    /// What was meant here cannot be done with the queue as it stands there. Mostly somebody
    /// else has changed it. Nothing of it goes before the user has seen it.
    pub(super) fn queue_differs(&mut self, id: u64, told: &Value) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let there = &told["conflict"];
        let changes = changes(t, there);
        t.error = match restore_queue(t, there, true) {
            Ok(deferred) => {
                self.keep.defer_queue_edits(t, deferred);
                why(told).into()
            }
            Err(e) => e,
        };
        t.followups.halt();
        t.followups.show = true;
        t.followups.interrupt_add = false;
        if let Some(s) = &mut t.ssh {
            s.queue_changes = changes
        }
    }
    /// The host has refused a message for the running answer, and has told how its queue stands.
    pub(super) fn steer_refused(&mut self, id: u64, count: u64, told: &Value) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        if !t.not_steered(count, &told["conflict"]) {
            self.queue_differs(id, told);
            return Task::none();
        }
        self.ssh_steers(id)
    }
    /// The first message of the queue was to begin a turn, and the queue was ahead. It goes
    /// again when it still is the first one and nothing is in its way. None when it cannot.
    pub(super) fn begins_again(&mut self, id: u64, told: &Value) -> Option<Task<Msg>> {
        let (there, mut req) = (&told["conflict"], told["asked"].clone());
        let t = self.tabs.iter_mut().find(|t| t.id == id)?;
        let s = t.ssh.as_mut()?;
        let (row, _) = s.delivery.claimed_row()?;
        let first = items(&there["rows"]).first()?;
        let free = claimed(there).is_none() && !in_doubt(there) && there["paused"] != true;
        if !free || !same(first, row) || s.ahead.refusals > 0 {
            return None;
        }
        let entry = row.id;
        s.ahead.refusals = 1;
        s.queue_version = get(there, "version");
        req["version"] = there["version"].clone();
        // The refused try has used up its ticket.
        s.delivery.goes_again(&mut req, entry).ok()?;
        Some(self.ssh_request(id, Op::Run, req))
    }
}

/// Why the user has to look at the queue.
fn why(told: &Value) -> &'static str {
    let there = &told["conflict"];
    match told["asked"]["change"].as_str() {
        // The queue says itself what is in doubt.
        _ if in_doubt(there) => "",
        Some("resume") if claimed(there).is_some() => UNREAD,
        _ => CHANGED,
    }
}
/// What is different over there, for the line under the queue.
fn changes(t: &Tab, there: &Value) -> String {
    let old = t.followups.queue.rows();
    let short = |text: &str| text.chars().take(42).collect::<String>();
    let mut changes = Vec::new();
    let remote = items(&there["rows"]);
    for (i, row) in remote.iter().enumerate() {
        let previous = old.iter().position(|e| row["id"] == e.id);
        if previous != Some(i)
            || previous.is_some_and(|j| {
                row["text"] != old[j].text || number(row, "file_revision") != old[j].file_revision
            })
        {
            changes.push(format!("{}. {}", i + 1, short(&get(row, "text"))));
        }
    }
    let gone = |e: &&Entry| !remote.iter().any(|row| row["id"] == e.id);
    changes.extend(
        old.iter()
            .filter(gone)
            .map(|e| format!("− {}", short(&e.text))),
    );
    if changes.is_empty() {
        return String::new();
    }
    let title = crate::lang::say("Uzak sırada değişenler");
    format!("{title} · {}", changes.join(" · "))
}

#[cfg(test)]
mod tests;
