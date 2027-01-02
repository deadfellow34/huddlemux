use super::*;
use huddlemux_core::remote::{MANIFEST, Page, WORKER, cookie};

/// The look and the parts are those of the page of the terminal program. What
/// a page may do stands in its own files, which come last.
const STYLE: &str = concat!(
    include_str!("../../../src/remote/look.css"),
    "\n",
    include_str!("../../../src/remote/feed.css"),
    "\n",
    include_str!("../../../src/remote/facts.css"),
    "\n",
    include_str!("../../../src/remote/permit.css"),
    "\n",
    include_str!("style.css"),
    "\n",
    include_str!("../../../src/remote/attachments.css")
);
const SCRIPT: &str = concat!(
    include_str!("../../../src/remote/render.js"),
    "\n",
    include_str!("../../../src/remote/parts.js"),
    "\n",
    include_str!("../../../src/remote/steps.js"),
    "\n",
    include_str!("../../../src/remote/facts.js"),
    "\n",
    include_str!("../../../src/remote/feed.js"),
    "\n",
    include_str!("../../../src/remote/permit.js"),
    "\n",
    include_str!("../../../src/remote/herald.js"),
    "\n",
    include_str!("../../../src/remote/attachments.js"),
    "\n",
    include_str!("../../../src/remote/words.js"),
    "\n",
    include_str!("../../../src/remote/speak.js"),
    "\n",
    include_str!("gates.js"),
    "\n",
    include_str!("stand.js"),
    "\n",
    include_str!("app.js")
);
fn reply(v: Value) -> Page {
    Page::Json(v.to_string(), None)
}
fn key(s: &str) -> bool {
    (16..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
fn credentials<'a>(headers: &HashMap<String, &'a str>) -> Option<(&'a str, &'a str)> {
    let header = |k: &str| headers.get(k).copied().unwrap_or_default();
    let own = cookie(header("host"));
    let token = header("cookie")
        .split(';')
        .filter_map(|v| v.trim().split_once('='))
        .find_map(|(name, token)| (name == own).then_some(token))
        .unwrap_or_default();
    // Older pages use the legacy spelling. Never accept both.
    let csrf = match (headers.get("x-huddlemux-csrf"), headers.get("x-ortak-csrf")) {
        (Some(value), None) | (None, Some(value)) => *value,
        (None, None) => "",
        _ => return None,
    };
    Some((token, csrf))
}
impl State {
    fn may_upload(&self, token: &str, csrf: &str) -> bool {
        !self.closed
            && self.deadline.is_none_or(|end| end > Instant::now())
            && self
                .devices
                .get(token)
                .is_some_and(|d| d.rights.write && d.csrf == csrf && !d.over())
    }
}
impl Web for Hub {
    fn allows_upload(&self, headers: &HashMap<String, &str>) -> bool {
        credentials(headers)
            .is_some_and(|(token, csrf)| self.0.lock().unwrap().may_upload(token, csrf))
    }
    fn deadline(&self, end: Instant) {
        self.0.lock().unwrap().deadline = Some(end);
    }
    fn revoke(&self) {
        // Dropping a pending order can delete its upload directory.
        let empty = State {
            closed: true,
            ..Default::default()
        };
        let old = std::mem::replace(&mut *self.0.lock().unwrap(), empty);
        drop(old);
    }
    fn request(&self, path: &str, headers: &HashMap<String, &str>, body: &[u8]) -> Page {
        match path {
            "GET / HTTP/1.1" => return Page::Asset("text/html", include_str!("index.html")),
            "GET /app.js HTTP/1.1" => return Page::Asset("text/javascript", SCRIPT),
            "GET /style.css HTTP/1.1" => return Page::Asset("text/css", STYLE),
            "GET /worker.js HTTP/1.1" => return Page::Asset("text/javascript", WORKER),
            "GET /manifest.json HTTP/1.1" => {
                return Page::Asset("application/manifest+json", MANIFEST);
            }
            _ => {}
        }
        let Some(req) = path.strip_suffix(" HTTP/1.1") else {
            return Page::Denied;
        };
        let Some((method, url)) = req.split_once(" /api/v1/") else {
            return Page::Denied;
        };
        let post = method == "POST";
        let parts = url.split('/').collect::<Vec<_>>();
        let message = post && matches!(parts.as_slice(), ["sessions", _, "messages"]);
        let ordinary = 104 * 1024;
        if body.len() > huddlemux_core::remote::attachments::MAX_BODY
            || body.len() > ordinary && !message
        {
            return Page::Denied;
        }
        let data: Value = if post {
            let Ok(Value::Object(obj)) = serde_json::from_slice(body) else {
                return Page::Denied;
            };
            Value::Object(obj)
        } else if method == "GET" {
            Value::Null
        } else {
            return Page::Denied;
        };
        let header = |k: &str| headers.get(k).copied().unwrap_or_default();
        let Some((token, csrf)) = credentials(headers) else {
            return Page::Denied;
        };
        let images = match data.get("images") {
            None if body.len() <= ordinary => None,
            Some(Value::Array(values))
                if message
                    && !values.is_empty()
                    && values.len() <= huddlemux_core::remote::attachments::MAX_IMAGES =>
            {
                Some(values)
            }
            _ => return Page::Denied,
        };
        // A retry must identify the exact same message, including its images.
        // Store only its digest, and do the potentially large hash outside the lock.
        let normalized = data
            .get("op")
            .map(|_| huddlemux_core::digest::sha256(format!("{url}\n{data}").as_bytes()));
        let prepared;
        let mut s = self.0.lock().unwrap();
        s.expire();
        let remaining = s
            .deadline
            .map_or(TTL, |end| end.saturating_duration_since(Instant::now()));
        if s.closed || remaining.is_zero() {
            return Page::Denied;
        }
        if post && csrf == "pair" && url == "pair" {
            if s.attempts.len() >= 8
                || s.pending.len() >= 4
                || s.devices.len() >= 6
                || s.devices.contains_key(token)
            {
                return Page::Denied;
            }
            s.attempts.push_back(Instant::now());
            let (Ok(secret), Ok(id), Ok(random)) = (secret(), random_code(), random_code()) else {
                return Page::Denied;
            };
            let code = format!(
                "{:06}",
                u32::from_str_radix(&random[..8], 16).unwrap() % 1_000_000
            );
            s.pending.insert(
                secret.clone(),
                Pending {
                    id,
                    code: code.clone(),
                    at: Instant::now(),
                    proposed: Rights::default(),
                    approved: None,
                    kind: kind(header("user-agent")),
                },
            );
            return Page::Json(json!({"code":code,"seconds":120}).to_string(), Some(secret));
        }
        if post && csrf == "pair" && url == "claim" {
            let Some(p) = s.pending.get(token) else {
                return Page::Denied;
            };
            let Some(rights) = p.approved else {
                return reply(json!({"pending":true}));
            };
            if s.devices.len() >= 6 {
                return Page::Denied;
            }
            let (Ok(session), Ok(csrf)) = (secret(), secret()) else {
                return Page::Denied;
            };
            let (id, kind) = (p.id.clone(), p.kind);
            s.pending.remove(token);
            s.devices.insert(
                session.clone(),
                Device {
                    id,
                    csrf: csrf.clone(),
                    at: Instant::now(),
                    last: Instant::now(),
                    rights,
                    kind,
                    news: None,
                },
            );
            let left = remaining.min(if rights.approve { TTL } else { IDLE });
            return Page::Json(
                json!({"csrf":csrf,"expires_ms":left.as_millis()}).to_string(),
                Some(session),
            );
        }
        let Some(d) = s.devices.get_mut(token) else {
            return Page::Denied;
        };
        if post && d.csrf != csrf {
            return Page::Denied;
        }
        let rights = d.rights;
        let device = d.id.clone();
        if post {
            d.last = Instant::now()
        }
        if (url == "state" && !post) || (url == "activity" && post) {
            let left = remaining.min(d.left());
            return reply(json!({"csrf":d.csrf,"expires_ms":left.as_millis()}));
        }
        if url == "disconnect" && post {
            s.devices.remove(token);
            return reply(json!({}));
        }
        if url == "projects" && !post {
            return reply(
                json!({"sessions":s.slots.iter().filter(|p|p.visible_to(&device)).map(|p|json!({"id":p.id,"title":p.title,"project":p.project,"provider":p.connection.label()})).collect::<Vec<_>>()}),
            );
        }
        match parts.as_slice() {
            ["news", "now"] if !post => {
                d.news = Some(Instant::now());
                return news::listen(&s, self.0.clone(), token, header("last-event-id"));
            }
            ["news", "off"] if post => {
                d.news = None;
                return reply(json!({}));
            }
            _ => {}
        }
        if let ["operations", op] = parts.as_slice() {
            // The page gives up what never came. If it is still on its way, it
            // finds its number taken and is refused.
            if post && key(op) && s.remembers() {
                let given = || Receipt {
                    slot: String::new(),
                    request: None,
                    result: json!({"op":op,"state":"void"}),
                    at: Instant::now(),
                };
                let own = s.receipts.entry((device.clone(), op.to_string()));
                own.or_insert_with(given);
            }
            return s
                .receipts
                .get(&(device, op.to_string()))
                .map_or(Page::Denied, |r| reply(r.result.clone()));
        }
        let Some(&id) = parts.get(1) else {
            return Page::Denied;
        };
        let Some(at) = s
            .slots
            .iter()
            .position(|p| p.id == id && p.visible_to(&device))
        else {
            return Page::Denied;
        };
        let p = &s.slots[at];
        if !post {
            return match parts.as_slice() {
                ["sessions", _] => reply(p.page(rights, &device, usize::MAX)),
                ["sessions", _, "before", before] => before
                    .parse()
                    .map_or(Page::Denied, |b| reply(p.page(rights, &device, b))),
                ["sessions", _, "events", start] => {
                    let Ok(mut after) = start.parse::<u64>() else {
                        return Page::Denied;
                    };
                    if let Ok(last) = header("last-event-id").parse::<u64>() {
                        after = last
                    }
                    let shared = self.0.clone();
                    let token = token.to_string();
                    let id = id.to_string();
                    Page::Events(Box::new(move || {
                        let s = shared.lock().ok()?;
                        let d = s.devices.get(&token)?;
                        if d.over() {
                            return None;
                        }
                        let p = s.slots.iter().find(|p| p.id == id && p.visible_to(&d.id))?;
                        if p.number == after {
                            return Some(String::new());
                        }
                        if after > p.number
                            || p.ring
                                .front()
                                .is_some_and(|r| r.0 > after.saturating_add(1))
                        {
                            after = p.number;
                            return Some(format!("id: {after}\ndata: {{\"kind\":\"reset\"}}\n\n"));
                        }
                        let mut frames = String::new();
                        for (n, line) in &p.ring {
                            if *n > after {
                                frames.push_str(&format!("id: {n}\ndata: {line}\n\n"));
                                after = *n;
                            }
                            if frames.len() > 32768 {
                                break;
                            }
                        }
                        Some(frames)
                    }))
                }
                _ => Page::Denied,
            };
        }
        let Some(op) = data["op"].as_str().filter(|v| key(v)) else {
            return Page::Denied;
        };
        let reserve = |s: &mut State, at: usize| -> Result<(), Page> {
            if let Some(old) = s.receipts.get(&(device.clone(), op.to_owned())) {
                return Err(if old.slot == id && old.request == normalized {
                    reply(old.result.clone())
                } else {
                    Page::Conflict
                });
            }
            let p = &s.slots[at];
            if p.held
                || data["rev"].as_u64() != Some(p.revision)
                || s.queue.len() >= 12
                || !s.remembers()
            {
                return Err(Page::Conflict);
            }
            Ok(())
        };
        if let Err(page) = reserve(&mut s, at) {
            return page;
        }
        let mut at = at;
        let p = &s.slots[at];
        let mut result = json!({"op":op,"state":"queued","turn":p.turn});
        let act = match parts.as_slice() {
            ["sessions", _, "messages"] if rights.write && p.writable() => {
                if p.busy || data["model"].as_str() != Some(p.model.as_str()) {
                    return Page::Conflict;
                }
                let Some(text) = data["text"].as_str() else {
                    return Page::Denied;
                };
                if text.trim().is_empty() && images.is_none()
                    || text.trim_start().starts_with('/')
                    || text.len() > 96 * 1024
                    || text.contains('\0')
                {
                    return Page::Denied;
                }
                result["turn"] = json!(p.turn + 1);
                let mut text = text.to_owned();
                if let Some(values) = images {
                    #[cfg(test)]
                    let home = s
                        .uploads
                        .get_or_insert_with(|| Arc::new(tempfile::tempdir().unwrap()))
                        .clone();
                    drop(s);
                    let Some(values) = values.iter().map(Value::as_str).collect::<Option<Vec<_>>>()
                    else {
                        return Page::Denied;
                    };
                    #[cfg(test)]
                    let upload = Upload::decode_in(home.path(), &values);
                    #[cfg(not(test))]
                    let upload = Upload::decode(&values);
                    let Ok(upload) = upload else {
                        return reply(json!({"state":"upload_failed"}));
                    };
                    if text.trim().is_empty() {
                        text = huddlemux_core::remote::attachments::caption(values.len()).into();
                    }
                    prepared = Some(upload);
                    s = self.0.lock().unwrap();
                    s.expire();
                    if !s.may_upload(token, csrf) || s.devices[token].id != device {
                        return Page::Denied;
                    }
                    let Some(current) = s
                        .slots
                        .iter()
                        .position(|p| p.id == id && p.visible_to(&device) && p.writable())
                    else {
                        return Page::Denied;
                    };
                    at = current;
                    if let Err(page) = reserve(&mut s, at) {
                        return page;
                    }
                    let p = &s.slots[at];
                    if p.busy || data["model"].as_str() != Some(p.model.as_str()) {
                        return Page::Conflict;
                    }
                } else {
                    prepared = None;
                }
                Act::Send(text, prepared)
            }
            ["projects", _, "sessions"]
                if rights.write && p.writable() && s.slots.len() + s.queue.len() < SLOTS =>
            {
                let Ok(new) = random_code() else {
                    return Page::Denied;
                };
                result["created"] = json!(new);
                Act::New(new)
            }
            ["sessions", _, "turns", turn, "cancel"]
                if rights.cancel && p.busy && !p.there && turn.parse::<u64>() == Ok(p.turn) =>
            {
                Act::Stop
            }
            ["sessions", _, "approvals", request]
                if (rights.decide || rights.approve) && data["turn"].as_u64() == Some(p.turn) =>
            {
                let Some(permit) = &p.permit else {
                    return Page::Conflict;
                };
                match permit.order(rights, &device, request, &data) {
                    Ok(act) => act,
                    Err(page) => return page,
                }
            }
            _ => return Page::Denied,
        };
        let rev = s.slots[at].revision;
        s.slots[at].held = true;
        s.receipts.insert(
            (device.clone(), op.into()),
            Receipt {
                slot: id.into(),
                request: normalized,
                result: result.clone(),
                at: Instant::now(),
            },
        );
        s.queue.push_back(Intent {
            device,
            op: op.into(),
            slot: id.into(),
            rev,
            act,
        });
        reply(result)
    }
}
