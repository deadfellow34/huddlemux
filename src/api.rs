//! Direct provider APIs. No provider processes, stored OAuth tokens or CLI history.
use crate::{
    http,
    journal::Journal,
    json::{self, quote},
    model::{Provider, Tokens},
    progress::Detail,
    stream::Sink,
};
use std::{env, path::Path};

pub fn default_model(p: Provider) -> &'static str {
    match p {
        Provider::Acp(_) => "",
        Provider::Codex => "gpt-5.4-mini",
        Provider::Claude => "claude-haiku-5-5",
    }
}
/// The name of such a chat for `takeover`.
pub(crate) fn key(provider: Provider, id: &str) -> u64 {
    crate::cache::hash(("api", provider, id))
}

pub struct Api {
    client: Box<dyn http::Transport>,
    pub journal: Journal,
}

/// The most a Claude model may write in one answer. The API wants a number, and
/// what the model thinks counts too. An answer that meets it is lost, so there
/// is room for thinking at every effort.
fn room(effort: Option<&str>) -> u32 {
    match effort {
        Some("xhigh" | "max") => 64_000,
        _ => 32_000,
    }
}

fn request(
    p: Provider,
    model: &str,
    history: &[(String, String)],
    prompt: &str,
    effort: Option<&str>,
    summaries: bool,
) -> Result<String, String> {
    let mut messages = Vec::new();
    let mut bytes = prompt.len();
    for (user, assistant) in history.iter().rev().take(32) {
        bytes += user.len() + assistant.len();
        if bytes > 96 * 1024 {
            break;
        }
        messages.push(format!(
            r#"{{"role":"user","content":{}}},{{"role":"assistant","content":{}}}"#,
            quote(user),
            quote(assistant)
        ));
    }
    if bytes > 96 * 1024 && messages.is_empty() && !history.is_empty() {
        return Err("Son tur bağlam sınırına sığmıyor. Yeni bir API sohbeti aç.".into());
    }
    messages.reverse();
    messages.push(format!(r#"{{"role":"user","content":{}}}"#, quote(prompt)));
    let messages = messages.join(",");
    let name = quote(model);
    let mut fields = Vec::new();
    if let Some(effort) = effort {
        fields.push(format!(r#""effort":{}"#, quote(effort)))
    }
    if summaries
        && p == Provider::Codex
        && effort != Some("none")
        && (model.starts_with("gpt-5")
            || model.starts_with("gpt-6")
            || model.starts_with("o3")
            || model.starts_with("o4-"))
    {
        fields.push(r#""summary":"auto""#.into());
    }
    let option = if fields.is_empty() {
        String::new()
    } else {
        let field = match p {
            Provider::Acp(_) => return Err("ACP için API kullanılamaz.".into()),
            Provider::Codex => "reasoning",
            Provider::Claude => "output_config",
        };
        format!(r#","{field}":{{{}}}"#, fields.join(","))
    };
    Ok(match p {
        Provider::Acp(_) => return Err("ACP için API kullanılamaz.".into()),
        Provider::Codex => {
            format!(
                r#"{{"model":{name},"input":[{messages}],"store":false,"stream":true{option}}}"#
            )
        }
        Provider::Claude => {
            let room = room(effort);
            format!(
                r#"{{"model":{name},"messages":[{messages}],"max_tokens":{room},"stream":true{option}}}"#
            )
        }
    })
}

enum Update<'a> {
    Answer(&'a str),
    Summary {
        item: &'a str,
        part: u64,
        text: &'a str,
        done: bool,
    },
    Claude(&'a json::Value<'a>),
    Preparing,
}
#[derive(Default)]
struct Events {
    failure: Option<crate::failure::Failure>,
    pending: Vec<u8>,
    answer: String,
    tokens: Option<Tokens>,
    complete: bool,
}
impl Events {
    fn push(
        &mut self,
        p: Provider,
        bytes: &[u8],
        emit: &mut impl FnMut(Update<'_>),
    ) -> Result<(), String> {
        for part in bytes.split_inclusive(|c| *c == b'\n') {
            self.pending.extend_from_slice(part);
            if self.pending.len() > 8 * 1024 * 1024 {
                return Err("API olayı çok büyük.".into());
            }
            if !part.ends_with(b"\n") {
                continue;
            }
            let line = std::mem::take(&mut self.pending);
            let Some(data) = line.strip_prefix(b"data:") else {
                continue;
            };
            if data.trim_ascii() == b"[DONE]" {
                continue;
            }
            let event = json::parse(data).ok_or("Geçersiz API akış verisi.")?;
            let kind = event["type"].text();
            if p == Provider::Claude
                && (matches!(
                    kind,
                    "message_start" | "content_block_start" | "content_block_stop" | "message_stop"
                ) || kind == "content_block_delta"
                    && event["delta"]["type"].text() == "thinking_delta")
            {
                emit(Update::Claude(&event));
            }
            let mut delta = "";
            match (p, kind) {
                (_, "error" | "response.failed" | "response.incomplete") => {
                    let r = &event["response"];
                    let error = if r["error"].exists() {
                        &r["error"]
                    } else if event["error"].exists() {
                        &event["error"]
                    } else if r["incomplete_details"].exists() {
                        &r["incomplete_details"]
                    } else {
                        &event
                    };
                    self.failure = Some(crate::failure::Failure::provider(error));
                    return Err("Model yanıtı tamamlanamadı. Kısmi yanıt kaydedilmedi.".into());
                }
                (
                    Provider::Codex,
                    "response.reasoning_summary_text.delta"
                    | "response.reasoning_summary_text.done",
                ) => {
                    let done = kind.ends_with(".done");
                    emit(Update::Summary {
                        item: event["item_id"].text(),
                        part: event["summary_index"].number().unwrap_or(0),
                        text: event[if done { "text" } else { "delta" }].text(),
                        done,
                    })
                }
                (Provider::Codex, "response.in_progress") => emit(Update::Preparing),
                (Provider::Codex, "response.output_text.delta" | "response.refusal.delta") => {
                    delta = event["delta"].text()
                }
                (Provider::Codex, "response.completed") => {
                    self.complete = true;
                    let usage = &event["response"]["usage"];
                    self.tokens = Tokens::read(usage, p);
                    if let Some(t) = &mut self.tokens {
                        t.read = usage["input_tokens_details"]["cached_tokens"]
                            .number()
                            .unwrap_or(0)
                    }
                }
                (Provider::Claude, "message_start") => {
                    emit(Update::Preparing);
                    self.tokens = Tokens::read(&event["message"]["usage"], p)
                }
                (Provider::Claude, "content_block_delta")
                    if event["delta"]["type"].text() == "text_delta" =>
                {
                    delta = event["delta"]["text"].text()
                }
                (Provider::Claude, "message_delta") => {
                    if let Some(output) = event["usage"]["output_tokens"].number() {
                        let t = self.tokens.get_or_insert_default();
                        t.output = output;
                        t.total = t.input.saturating_add(t.output);
                    }
                    if event["delta"]["stop_reason"].text() == "max_tokens" {
                        self.failure =
                            Some(crate::failure::Failure::of(crate::failure::Kind::Length));
                        return Err("Çıktı sınırına ulaşıldı. Kısmi yanıt kaydedilmedi.".into());
                    }
                }
                (Provider::Claude, "message_stop") => self.complete = true,
                _ => {}
            }
            if !delta.is_empty() {
                if self.answer.len() + delta.len() > 4 * 1024 * 1024 {
                    return Err("Model yanıtı çok uzun.".into());
                }
                self.answer.push_str(delta);
                emit(Update::Answer(delta));
            }
        }
        Ok(())
    }
    fn finish(&self) -> Result<(), String> {
        if !self.complete || self.answer.is_empty() {
            return Err("Eksik API yanıtı. Konuşmaya eklenmedi.".into());
        }
        Ok(())
    }
}
impl Update<'_> {
    fn show(self, reply: &mut (dyn Sink + '_)) {
        match self {
            Self::Answer(text) => {
                reply.state().progress.phase = "Yanıt yazılıyor".into();
                reply.push(text)
            }
            Self::Claude(event) => reply.state().progress.claude_event(event),
            Self::Summary {
                item,
                part,
                text,
                done,
            } => {
                let p = &mut reply.state().progress;
                p.thinking();
                if done {
                    p.part_done(item, part, text)
                } else {
                    p.part_delta(item, part, text)
                }
            }
            Self::Preparing => reply.state().progress.phase = "Yanıt hazırlanıyor".into(),
        }
    }
}
impl Api {
    pub fn open(base: &Path, id: Option<&str>, provider: Provider) -> Result<Self, String> {
        Self::with_transport(base, id, provider, Box::new(http::Client::new()?))
    }
    /// The chat that this keeps for itself.
    pub(crate) fn key(&self) -> u64 {
        key(self.journal.provider, self.journal.id())
    }
    pub fn with_transport(
        base: &Path,
        id: Option<&str>,
        provider: Provider,
        client: Box<dyn http::Transport>,
    ) -> Result<Self, String> {
        Ok(Self {
            client,
            journal: Journal::open(base, id, provider)?,
        })
    }
    pub fn send(
        &mut self,
        model: &str,
        cwd: &Path,
        prompt: &str,
        reply: &mut (dyn Sink + '_),
    ) -> Result<Option<Tokens>, String> {
        self.journal.verify(cwd)?;
        let p = self.journal.provider;
        let key = env::var(p.key())
            .ok()
            .filter(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or_else(|| {
                format!(
                    "{} tanımlı değil veya geçersiz. Abonelik için /sub kullan.",
                    p.key()
                )
            })?;
        let mut headers = vec![
            "Content-Type: application/json".into(),
            "Accept: text/event-stream".into(),
        ];
        let url = match p {
            Provider::Acp(_) => return Err("ACP için API kullanılamaz.".into()),
            Provider::Codex => {
                headers.push(format!("Authorization: Bearer {key}"));
                c"https://api.openai.com/v1/responses"
            }
            Provider::Claude => {
                headers.push(format!("x-api-key: {key}"));
                headers.push("anthropic-version: 2023-06-01".into());
                c"https://api.anthropic.com/v1/messages"
            }
        };
        let body = request(
            p,
            model,
            &self.journal.history,
            prompt,
            self.journal.effort.as_deref(),
            reply.state().progress.level != Detail::Low,
        )?;
        let mut s = Events::default();
        let mut decoding = Ok(());
        reply.state().progress.phase = "Yanıt bekleniyor".into();
        let transfer = self.client.post(url, &headers, &body, &mut |b| {
            if decoding.is_err() || reply.cancelled() {
                return false;
            }
            if !b.is_empty() {
                decoding = s.push(p, b, &mut |e| e.show(reply))
            }
            reply.refresh();
            decoding.is_ok() && !reply.cancelled()
        });
        if reply.cancelled() {
            return Err("İstek durduruldu.".into());
        }
        let end = decoding
            .and(transfer)
            .and_then(|_| s.push(p, b"\n", &mut |e| e.show(reply)));
        if s.failure.is_none()
            && let Err(e) = &end
        {
            s.failure = crate::http::failure(e)
        }
        if let Some(f) = s.failure.take() {
            reply.event(crate::stream::Event::Failure(f))
        }
        end?;
        s.finish()?;
        self.journal.save(cwd, model, prompt, &s.answer, s.tokens)?;
        Ok(s.tokens)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbitrary_boundaries_and_cached_tokens() {
        let stream = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"İşte ☀\"}\r\n\r\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":10,\"output_tokens\":2,\"input_tokens_details\":{\"cached_tokens\":4}}}}\n\n";
        let mut s = Events::default();
        let mut output = String::new();
        for b in stream.as_bytes() {
            s.push(Provider::Codex, &[*b], &mut |e| {
                if let Update::Answer(text) = e {
                    output.push_str(text)
                }
            })
            .unwrap()
        }
        s.finish().unwrap();
        let t = s.tokens.unwrap();
        assert_eq!((t.total, t.read), (12, 4));
        assert_eq!(output, "İşte ☀");
    }
    #[test]
    fn claude_counts_cumulative_output_once() {
        let stream=br#"data: {"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":7,"output_tokens":1}}}
data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"ok"}}
data: {"type":"message_delta","usage":{"output_tokens":8}}
"#;
        let mut s = Events::default();
        s.push(Provider::Claude, stream, &mut |_| {}).unwrap();
        assert!(s.finish().is_err());
        s.push(
            Provider::Claude,
            b"data: {\"type\":\"message_stop\"}\n",
            &mut |_| {},
        )
        .unwrap();
        s.finish().unwrap();
        assert_eq!(s.tokens.unwrap().total, 25);
    }
    #[test]
    fn summaries_are_opt_in_and_not_saved_as_assistant_text() {
        for (p, model, level, show, expected) in [
            (Provider::Codex, "gpt-5.4-mini", Some("medium"), true, true),
            (Provider::Codex, "gpt-5.4-mini", None, true, true),
            (Provider::Codex, "gpt-5.4-mini", Some("none"), true, false),
            (Provider::Codex, "gpt-5.4-mini", Some("high"), false, false),
            (Provider::Codex, "custom", None, true, false),
            (Provider::Claude, "sonnet", Some("high"), true, false),
        ] {
            let body = request(p, model, &[], "hello", level, show).unwrap();
            let parsed = json::parse(body.as_bytes()).unwrap();
            assert_eq!(parsed["reasoning"]["summary"].text() == "auto", expected);
            assert!(!parsed["output_config"]["summary"].exists());
        }
        let stream = br#"data: {"type":"response.reasoning_text.delta","delta":"RAW"}
data: {"type":"response.reasoning_summary_text.delta","delta":"Summary"}
data: {"type":"response.output_text.delta","delta":"Answer"}
data: {"type":"response.completed"}
"#;
        let mut s = Events::default();
        let mut output = String::new();
        for chunk in stream.chunks(3) {
            s.push(Provider::Codex, chunk, &mut |e| match e {
                Update::Summary { text: m, .. } | Update::Answer(m) => output.push_str(m),
                Update::Preparing | Update::Claude(_) => {}
            })
            .unwrap();
        }
        s.finish().unwrap();
        assert_eq!(output, "SummaryAnswer");
        assert_eq!(s.answer, "Answer");
    }
    #[test]
    fn claude_summary_stream_never_reaches_the_journal() {
        let data = r#"data: {"type":"message_start","message":{"model":"claude-opus-4-7"}}
data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}
data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Özet"}}
data: {"type":"content_block_stop","index":0}
data: {"type":"content_block_start","index":1,"content_block":{"type":"redacted_thinking","data":"PRIVATE"}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"thinking_delta","thinking":"PRIVATE"}}
data: {"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"Yanıt"}}
data: {"type":"message_stop"}
"#;
        let mut s = Events::default();
        let mut p = crate::progress::Progress::new(Detail::Medium);
        for chunk in data.as_bytes().chunks(2) {
            s.push(Provider::Claude, chunk, &mut |e| {
                if let Update::Claude(event) = e {
                    p.claude_event(event)
                }
            })
            .unwrap()
        }
        s.finish().unwrap();
        assert_eq!(p.summary, "Özet");
        assert_eq!(s.answer, "Yanıt");
    }
    /// Thinking counts as output, and an answer that meets the limit is lost.
    #[test]
    fn claude_has_room_to_think_before_it_answers() {
        let room = |effort| {
            let body = request(Provider::Claude, "m", &[], "hello", effort, true).unwrap();
            json::parse(body.as_bytes()).unwrap()["max_tokens"].number::<u64>()
        };
        for effort in [None, Some("low"), Some("medium"), Some("high")] {
            assert_eq!(room(effort), Some(32_000), "{effort:?}");
        }
        for effort in [Some("xhigh"), Some("max")] {
            assert_eq!(room(effort), Some(64_000), "{effort:?}");
        }
        let body = request(Provider::Codex, "m", &[], "hello", Some("max"), true).unwrap();
        let body = json::parse(body.as_bytes()).unwrap();
        assert!(!body["max_tokens"].exists() && !body["max_output_tokens"].exists());
    }
    #[test]
    fn context_order_and_escaping() {
        for p in Provider::ALL {
            let body = request(
                p,
                "model",
                &[("a\nb".into(), "\"".into())],
                "\\test",
                Some("high"),
                true,
            )
            .unwrap();
            let v = json::parse(body.as_bytes()).unwrap();
            let field = if p == Provider::Codex {
                "reasoning"
            } else {
                "output_config"
            };
            assert_eq!(v[field]["effort"].text(), "high");
            let items = v[if p == Provider::Claude {
                "messages"
            } else {
                "input"
            }]
            .items();
            assert_eq!(items.len(), 3);
            assert_eq!(items[0]["content"].text(), "a\nb");
            assert_eq!(items[1]["role"].text(), "assistant");
            assert_eq!(items[2]["content"].text(), "\\test");
        }
    }
}
