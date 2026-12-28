//! A queue head belongs to its delivery receipt until the agent accepts it.
//! Both the reservation and the row are in one atomic, versioned snapshot.
mod handoff;
use super::{BAD, Root, delivery, random_code};
use crate::{
    chat::Chat,
    json::{self, Value, quote},
    model::safe_id,
    queue::Queue,
    system,
};
use std::{
    fs,
    io::Read,
    path::Path,
    thread,
    time::{Duration, Instant},
};
const IO: &str = "Uzak mesaj sırası kaydedilemedi. Geçmişi yeniden aç.";
const CONFLICT: &str = "Uzak sıra değişti. Yeniden bağlanıp mesajları denetle.";
const MAX: usize = 400 * 1024;
const RECENT: usize = 16;
/// Far longer than a change takes. Whoever holds the queue for longer hangs.
const PATIENCE: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Receipts {
    claimed: String,
    steering: bool,
    uncertain: u64,
    // IDs identify rows. Only a matching delivery ID proves the local
    // attachments went with that particular send.
    accepted: Vec<(u64, String)>,
}
impl Receipts {
    fn read(data: &Value<'_>, q: &Queue) -> Result<Self, String> {
        let claimed = data["claimed"].text().to_owned();
        let uncertain = data["uncertain"].number().unwrap_or(0);
        if !claimed.is_empty() && (!delivery::valid(&claimed) || q.rows().is_empty())
            || uncertain != 0 && q.rows().first().is_none_or(|row| row.id != uncertain)
        {
            return Err(IO.into());
        }
        let accepted = data["accepted"]
            .items()
            .iter()
            .take(RECENT)
            .filter_map(|id| id.number::<u64>())
            .map(|id| {
                let ticket = data["accepted_deliveries"][&id.to_string()].text();
                (
                    id,
                    if delivery::valid(ticket) {
                        ticket.to_owned()
                    } else {
                        String::new()
                    },
                )
            })
            .collect();
        Ok(Self {
            claimed,
            steering: data["steering"].yes(),
            uncertain,
            accepted,
        })
    }
    fn reconcile(&mut self, root: &Root, q: &mut Queue) {
        if self.claimed.is_empty() {
            return;
        }
        let head = q.rows()[0].id;
        if let Ok((_, status)) = delivery::Ticket::read(root, &self.claimed)
            && let Some(v) = json::parse(status.as_bytes())
        {
            // A failed or interrupted turn may already have produced output.
            if v["delivery"].text() == "accepted" {
                q.remove(head);
                self.accepted
                    .insert(0, (head, std::mem::take(&mut self.claimed)));
                self.accepted.truncate(RECENT);
                return;
            }
            if matches!(v["state"].text(), "starting" | "running") {
                return;
            }
        }
        self.claimed.clear();
        self.uncertain = head;
        q.pause();
    }
    fn encode(&self, identity: &str, version: &str, q: &Queue, hide_active: bool) -> String {
        // For a live send, keep the old client contract: the requested row
        // no longer appears among the waiting follow-ups. Fresh reads show
        // the original row, paused, so local attachments can be matched.
        let active = !self.claimed.is_empty();
        let rows = q
            .rows()
            .iter()
            .skip(usize::from(active && hide_active && !self.steering))
            .map(|r| {
                let files = r
                    .expected_files
                    .map_or_else(String::new, |n| format!(r#","expected_files":{n}"#));
                format!(
                    r#"{{"id":{},"turn":{},"text":{}{files},"file_revision":{}}}"#,
                    r.id,
                    r.turn,
                    quote(&r.text),
                    r.file_revision
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let accepted: Vec<_> = self.accepted.iter().map(|(id, _)| *id).collect();
        let deliveries = self
            .accepted
            .iter()
            .filter(|(_, ticket)| !ticket.is_empty())
            .map(|(id, ticket)| format!(r#""{id}":{}"#, quote(ticket)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"identity":{},"version":{},"serial":{},"paused":{},"rows":[{}],"claimed":{},"uncertain":{},"accepted":{accepted:?},"accepted_deliveries":{{{deliveries}}},"resume":{},"steering":{}}}"#,
            quote(identity),
            quote(version),
            q.serial,
            q.paused || active && !hide_active,
            rows,
            quote(&self.claimed),
            self.uncertain,
            active && !q.paused,
            active && self.steering
        )
    }
}

// A receipt may be the only proof of acceptance while a desktop is offline.
// Keep it past the usual TTL only while the queue still references it.
pub(super) fn awaits(ticket: &Path) -> bool {
    let marker = ticket.join("queue");
    let Ok(meta) = marker.symlink_metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() != 16 {
        return false;
    }
    let Ok(key) = fs::read_to_string(marker) else {
        return true;
    };
    if !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let Ok(dir) = system::own() else { return true };
    let dir = dir.join("ssh-queues");
    let path = dir.join(key).with_extension("json");
    if dir.is_symlink()
        || path.is_symlink()
        || path
            .metadata()
            .is_ok_and(|m| !m.is_file() || m.len() > MAX as u64)
    {
        return true;
    }
    match fs::read(&path) {
        Ok(buf) => json::parse(&buf).is_none_or(|q| {
            ticket
                .file_name()
                .is_some_and(|id| id == q["claimed"].text())
        }),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// Another connection reads or changes the same queue for a moment. That is no conflict: only
/// the version tells whether anything has changed.
fn own_turn(lock: &Path) -> Result<system::Lock, String> {
    let start = Instant::now();
    loop {
        match system::lock(lock, false) {
            Err(e) if e == system::HELD && start.elapsed() < PATIENCE => {
                thread::sleep(Duration::from_millis(5))
            }
            other => return other.map_err(|_| CONFLICT.into()),
        }
    }
}

pub(super) fn transact(
    root: &Root,
    chat: &Chat,
    request: Option<&Value<'_>>,
    claim: Option<(&str, &delivery::Ticket)>,
) -> Result<String, String> {
    let id = chat
        .id
        .as_deref()
        .filter(|s| safe_id(s))
        .ok_or("Önce kalıcı uzak oturum kimliğini bekle.")?;
    let identity = format!("{}:{}:{}", root.id, chat.connection.command(), id);
    let dir = system::own()?.join("ssh-queues");
    let name = format!("{:016x}", crate::cache::hash(&identity));
    let base = dir.join(&name);
    let mut receipts = Receipts::default();
    if dir.is_symlink() {
        return Err(IO.into());
    }
    if request.is_none() && !base.with_extension("json").exists() {
        return Ok(receipts.encode(&identity, "", &Queue::default(), false));
    }
    system::private(&dir).map_err(|_| IO)?;
    let path = base.with_extension("json");
    let lock = base.with_extension("lock");
    if path.is_symlink() || lock.is_symlink() {
        return Err(IO.into());
    }
    let _guard = own_turn(&lock)?;
    let mut q = Queue::default();
    let mut version = String::new();
    match fs::File::open(&path) {
        Ok(f) => {
            let mut buf = vec![];
            f.take((MAX + 1) as u64)
                .read_to_end(&mut buf)
                .map_err(|_| IO)?;
            if buf.len() > MAX {
                return Err(IO.into());
            }
            let data = json::parse(&buf).ok_or(IO)?;
            if data["identity"].text() != identity {
                return Err(CONFLICT.into());
            }
            version = data["version"].text().to_string();
            if version.len() != 24 {
                return Err(IO.into());
            }
            q = Queue::decode(&data)?;
            receipts = Receipts::read(&data, &q)?;
            if !receipts.claimed.is_empty() {
                q.paused = !data["resume"].yes();
                receipts.reconcile(root, &mut q);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err(IO.into()),
    }
    let Some(v) = request else {
        return Ok(receipts.encode(&identity, &version, &q, false));
    };
    if v["version"].text() != version || v["session"].text() != id {
        return Err(CONFLICT.into());
    }
    let key = v["entry"].number::<u64>().unwrap_or_default();
    if let Some((text, ticket)) = claim {
        let steering = v["op"].text() == super::QUEUE_STEER;
        if (q.paused && !steering)
            || !receipts.claimed.is_empty()
            || receipts.uncertain != 0
            || (!steering && q.rows().first().is_none_or(|r| r.id != key))
        {
            return Err(CONFLICT.into());
        }
        let row = q
            .rows()
            .iter()
            .find(|r| r.id == key && r.text == text)
            .ok_or(CONFLICT)?;
        if row
            .expected_files
            .is_some_and(|n| n != v["files"].items().len())
        {
            return Err("Sıradaki mesajın ekleri eksik. Düzenleyip yeniden ekle veya yalnızca metni kaydet.".into());
        }
        if steering {
            // Explicit steering can select any row, including while paused.
            // Promote only this row under the same lock as its reservation.
            // The normal receipt code can then reconcile even on an older host.
            if v["turn"].number() != Some(row.turn) {
                return Err(CONFLICT.into());
            }
            let paused = q.paused;
            let row = row.clone();
            q.remove(key);
            q.restore(row);
            q.paused = paused;
        }
        system::atomic(&ticket.path.join("queue"), name.as_bytes()).map_err(|_| IO)?;
        receipts.claimed.clone_from(&ticket.id);
        receipts.steering = steering;
    } else {
        let active = !receipts.claimed.is_empty();
        let held = active || receipts.uncertain != 0;
        let head = q.rows().first().map(|row| row.id);
        let change = v["change"].text();
        // A reserved head cannot change position or owner. Other rows may
        // still be added, edited and reordered while the worker is running.
        let touches_head = match change {
            "handoff" | "import" => held,
            "up" => held && q.rows().get(1).is_some_and(|row| row.id == key),
            "down" | "end" => held && head == Some(key),
            "resume" => held,
            "edit" | "remove" => held && head == Some(key),
            _ => false,
        };
        if touches_head {
            return Err(CONFLICT.into());
        }
        match change {
            "add" => {
                q.add(v["text"].text().into(), v["turn"].number().ok_or(BAD)?)?;
                q.set_expected(q.serial, crate::queue::expected_files(v)?, 0)?;
            }
            "pause" => q.paused = true,
            "resume" => q.paused = false,
            "retry" | "processed" if !active && key != 0 && key == receipts.uncertain => {
                receipts.uncertain = 0;
                if change == "processed" {
                    q.remove(key);
                    q.pause();
                } else {
                    q.paused = false;
                }
            }
            "edit" => {
                q.edit(key, v["text"].text().into())?;
                let files = crate::queue::expected_files(v)?;
                let revision = if files.unwrap_or(0) > 0 {
                    let new = v["file_revision"]
                        .number::<u64>()
                        .filter(|n| *n != 0)
                        .ok_or(BAD)?;
                    if q.rows()
                        .iter()
                        .any(|r| r.id == key && r.file_revision == new)
                    {
                        return Err(CONFLICT.into());
                    }
                    new
                } else {
                    0
                };
                // Only a window sends what waits here, and never while it edits.
                q.set_expected(key, files, revision)?
            }
            "remove" => {
                q.remove(key);
            }
            "up" => q.earlier(key),
            "down" => q.later(key),
            "end" => q.to_end(key),
            "handoff" | "import" => handoff::apply(&mut q, v)?,
            _ => return Err(BAD.into()),
        }
    }
    let version = random_code()?;
    let wire = receipts.encode(&identity, &version, &q, false);
    if wire.len() > MAX {
        return Err("Uzak sıra boyut sınırı aşıldı.".into());
    }
    system::atomic(&path, wire.as_bytes()).map_err(|_| IO)?;
    if receipts.claimed.is_empty() {
        Ok(wire)
    } else {
        Ok(receipts.encode(&identity, &version, &q, true))
    }
}
