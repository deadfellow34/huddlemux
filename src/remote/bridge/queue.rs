//! Compare-and-swap queue owned by the remote OS account. Never run a queued
//! item merely because an ssh process started. Claim it before provider I/O.
use super::{BAD, Root, random_code};
use crate::{
    chat::Chat,
    json::{self, Value, quote},
    model::safe_id,
    queue::Queue,
    system,
};
use std::{fs, io::Read};
const IO: &str = "Uzak mesaj sırası kaydedilemedi. Geçmişi yeniden aç.";
const CONFLICT: &str = "Uzak sıra değişti. Yeniden bağlanıp mesajları denetle.";
const MAX: usize = 400 * 1024;

fn encode(identity: &str, version: &str, q: &Queue) -> String {
    let rows = q
        .rows()
        .iter()
        .map(|r| {
            format!(
                r#"{{"id":{},"turn":{},"text":{}}}"#,
                r.id,
                r.turn,
                quote(&r.text)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"identity":{},"version":{},"serial":{},"paused":{},"rows":[{}]}}"#,
        quote(identity),
        quote(version),
        q.serial,
        q.paused,
        rows
    )
}
pub(super) fn transact(
    root: &Root,
    chat: &Chat,
    request: Option<&Value<'_>>,
    claim: Option<&str>,
) -> Result<String, String> {
    let id = chat
        .id
        .as_deref()
        .filter(|s| safe_id(s))
        .ok_or("Önce kalıcı uzak oturum kimliğini bekle.")?;
    let identity = format!("{}:{}:{}", root.id, chat.connection.command(), id);
    let dir = system::own()?.join("ssh-queues");
    let base = dir.join(format!("{:016x}", crate::cache::hash(&identity)));
    if dir.is_symlink() {
        return Err(IO.into());
    }
    if request.is_none() && !base.with_extension("json").exists() {
        return Ok(encode(&identity, "", &Queue::default()));
    }
    system::private(&dir).map_err(|_| IO)?;
    let path = base.with_extension("json");
    let lock = base.with_extension("lock");
    if path.is_symlink() || lock.is_symlink() {
        return Err(IO.into());
    }
    let _guard = system::lock(&lock, false).map_err(|_| CONFLICT)?;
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
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err(IO.into()),
    }
    let Some(v) = request else {
        return Ok(encode(&identity, &version, &q));
    };
    if v["version"].text() != version || v["session"].text() != id {
        return Err(CONFLICT.into());
    }
    let key = v["entry"].number::<u64>().unwrap_or_default();
    if let Some(text) = claim {
        if q.paused
            || q.rows()
                .first()
                .is_none_or(|row| row.id != key || row.text != text)
        {
            return Err(CONFLICT.into());
        }
        q.remove(key)
    } else {
        match v["change"].text() {
            "add" => q.add(v["text"].text().into(), v["turn"].number().ok_or(BAD)?)?,
            "pause" => q.paused = true,
            "resume" => q.paused = false,
            "edit" => {
                q.edit(key, v["text"].text().into())?;
                q.pause()
            }
            "remove" => q.remove(key),
            "up" => q.earlier(key),
            "down" => q.later(key),
            _ => return Err(BAD.into()),
        }
    }
    let wire = encode(&identity, &random_code()?, &q);
    if wire.len() > MAX {
        return Err("Uzak sıra boyut sınırı aşıldı.".into());
    }
    system::atomic(&path, wire.as_bytes()).map_err(|_| IO)?;
    Ok(wire)
}
