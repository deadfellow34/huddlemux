//! Direct provider APIs. No provider processes, stored OAuth tokens or CLI history.
use crate::{
    http,
    journal::Journal,
    json::{self, quote},
    model::{Provider, Tokens},
    picture::{self, Picture},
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
    pictures: &[Picture],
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
    let (field, flags) = match p {
        Provider::Acp(_) => return Err("ACP için API kullanılamaz.".into()),
        Provider::Codex => ("input", r#""store":false"#.to_owned()),
        Provider::Claude => ("messages", format!(r#""max_tokens":{}"#, room(effort))),
    };
    let mut body = format!(r#"{{"model":{name},"{field}":["#);
    for pair in messages {
        body.push_str(&pair);
        body.push(',');
    }
    body.push_str(r#"{"role":"user","content":"#);
    body.push_str(&picture::api_content(prompt, pictures, p)?);
    body.push_str(&format!(r#"}}],{flags},"stream":true{option}}}"#));
    Ok(body)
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
    /// What the provider said about it.
    words: String,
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
                    self.words = crate::failure::words(error);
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
                    let delta = &event["delta"];
                    match delta["stop_reason"].text() {
                        "max_tokens" => {
                            self.failure =
                                Some(crate::failure::Failure::of(crate::failure::Kind::Length));
                            return Err("Çıktı sınırına ulaşıldı. Kısmi yanıt kaydedilmedi.".into());
                        }
                        "refusal" => {
                            let category = delta["stop_details"]["category"].text();
                            self.failure = Some(crate::failure::Failure::refused(category));
                            return Err("İstek reddedildi. Kısmi yanıt kaydedilmedi.".into());
                        }
                        _ => {}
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
        self.send_with(model, cwd, prompt, &[], reply)
    }
    pub(crate) fn send_with(
        &mut self,
        model: &str,
        cwd: &Path,
        prompt: &str,
        pictures: &[Picture],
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
            pictures,
            self.journal.effort.as_deref(),
            reply.state().progress.level != Detail::Low,
        )?;
        let mut s = Events::default();
        let mut decoding = Ok(());
        // Building the request can read and encode several pictures. A stop
        // during that work must take effect before the transport sees the body.
        if reply.cancelled() {
            return Err("İstek durduruldu.".into());
        }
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
            // Provider validation errors may quote some of the submitted image.
            let words = if pictures.is_empty() {
                &s.words[..]
            } else {
                ""
            };
            crate::failure::tell(f, words, reply)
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
    const PHOTO: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";

    struct PhotoWire;
    impl http::Transport for PhotoWire {
        fn post(
            &mut self,
            url: &std::ffi::CStr,
            _: &[String],
            body: &str,
            receive: &mut dyn FnMut(&[u8]) -> bool,
        ) -> Result<(), String> {
            let data = json::parse(body.as_bytes()).unwrap();
            let openai = url == c"https://api.openai.com/v1/responses";
            if !openai {
                assert_eq!(url, c"https://api.anthropic.com/v1/messages");
            }
            let messages = data[if openai { "input" } else { "messages" }].items();
            assert_eq!(messages[0]["role"].text(), "user");
            match messages.len() {
                1 => check_images(&messages[0]["content"], openai),
                3 => {
                    assert!(!body.contains(PHOTO));
                    assert_eq!(messages[0]["content"].text(), "photo");
                    assert_eq!(messages[1]["content"].text(), "ok");
                    assert_eq!(messages[2]["content"].text(), "next");
                }
                5 => {
                    let error =
                        format!(r#"data: {{"type":"error","error":{{"message":"{PHOTO}"}}}}"#);
                    receive(format!("{error}\n").as_bytes());
                    return Ok(());
                }
                _ => panic!("unexpected API history"),
            }
            let reply = if openai {
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\ndata: {\"type\":\"response.completed\"}\n"
            } else {
                "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\ndata: {\"type\":\"message_stop\"}\n"
            };
            assert!(receive(reply.as_bytes()));
            Ok(())
        }
    }
    fn check_images(content: &json::Value<'_>, openai: bool) {
        let blocks = content.items();
        assert_eq!(blocks.len(), 3);
        if openai {
            assert_eq!(blocks[0]["type"].text(), "input_text");
            assert_eq!(blocks[0]["text"].text(), "photo");
            for image in &blocks[1..] {
                assert_eq!(image["type"].text(), "input_image");
                assert_eq!(
                    image["image_url"].text(),
                    format!("data:image/png;base64,{PHOTO}")
                );
            }
        } else {
            for image in &blocks[..2] {
                assert_eq!(image["type"].text(), "image");
                assert_eq!(image["source"]["type"].text(), "base64");
                assert_eq!(image["source"]["media_type"].text(), "image/png");
                assert_eq!(image["source"]["data"].text(), PHOTO);
            }
            assert_eq!(blocks[2]["type"].text(), "text");
            assert_eq!(blocks[2]["text"].text(), "photo");
        }
    }

    struct Screen(crate::hud::Hud, String);
    impl Sink for Screen {
        fn state(&mut self) -> &mut crate::hud::Hud {
            &mut self.0
        }
        fn push(&mut self, text: &str) {
            self.1.push_str(text);
        }
        fn event(&mut self, event: crate::stream::Event) {
            if let crate::stream::Event::Reason(reason) = event {
                panic!("unexpected provider text: {} bytes", reason.len());
            }
        }
    }

    #[test]
    fn only_the_current_phone_turn_includes_images_on_both_api_transports() {
        use crate::{
            chat::Chat, connection::Connection, engine::Engine, remote::attachments::Upload,
        };
        use std::{fs, process, thread};
        const CHILD: &str = "HUDDLEMUX_TEST_PHONE_INLINE";
        if env::var_os(CHILD).is_none() {
            let home = env::temp_dir().join(format!(
                "hmux-api-{}",
                crate::remote::random_code().unwrap()
            ));
            fs::create_dir(&home).unwrap();
            let mut child = process::Command::new(env::current_exe().unwrap());
            child
                .args(["--exact", thread::current().name().unwrap()])
                .env(CHILD, "1")
                .env("HOME", &home)
                .env("HUDDLEMUX_HOME", &home)
                .current_dir(&home);
            for p in Provider::ALL {
                child.env(p.key(), process::id().to_string());
            }
            let done = child.status().unwrap();
            fs::remove_dir_all(home).unwrap();
            assert!(done.success());
            return;
        }
        let home = env::current_dir().unwrap();
        for connection in [Connection::OpenAI, Connection::Anthropic] {
            let mut engine = Engine::default();
            engine.transport = Some(|| Box::new(PhotoWire));
            let mut chat = Chat::at(connection, home.clone(), None).unwrap();
            let mut screen = Screen(
                crate::hud::Hud::new(&chat, &Default::default()),
                String::new(),
            );
            let upload = Upload::decode(&[PHOTO, PHOTO]).unwrap();
            let pictures = upload.pictures();
            // PhotoWire would see this cancelled message in place of the first real one.
            let mut cancelled = crate::subscription::window::Window::new();
            cancelled.stopped = true;
            let stopped = engine
                .send_with(&mut chat, &home, "cancelled", pictures, &mut cancelled)
                .unwrap_err();
            assert_eq!(stopped, "İstek durduruldu.");
            assert!(chat.id.is_none());
            engine
                .send_with(&mut chat, &home, "photo", pictures, &mut screen)
                .unwrap();
            engine.send(&mut chat, &home, "next", &mut screen).unwrap();
            let err = engine
                .send_with(&mut chat, &home, "third", pictures, &mut screen)
                .unwrap_err();
            assert!(!err.contains(PHOTO));
            assert_eq!(screen.1, "okok");
            drop(engine);
            let saved = fs::read_to_string(chat.source.unwrap()).unwrap();
            assert_eq!(saved.lines().count(), 2);
            assert!(!saved.contains(PHOTO) && !saved.contains("phone-files"));
        }
    }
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
    /// The safety check can stop an answer in the middle. The status of the request is 200.
    #[test]
    fn a_refused_answer_is_no_finished_one_and_says_why() {
        for (details, code) in [
            (r#","stop_details":{"category":"cyber"}"#, "refused_cyber"),
            ("", "refused_safety"),
        ] {
            let stream = format!(
                r#"data: {{"type":"content_block_delta","delta":{{"type":"text_delta","text":"yarım"}}}}
data: {{"type":"message_delta","delta":{{"stop_reason":"refusal"{details}}}}}
data: {{"type":"message_stop"}}
"#
            );
            let mut s = Events::default();
            let end = s.push(Provider::Claude, stream.as_bytes(), &mut |_| {});
            // Only what came to a good end goes into the journal.
            assert!(end.is_err());
            assert_eq!(s.failure.map(|f| f.code), Some(code));
        }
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
            let body = request(p, model, &[], "hello", &[], level, show).unwrap();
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
            let body = request(Provider::Claude, "m", &[], "hello", &[], effort, true).unwrap();
            json::parse(body.as_bytes()).unwrap()["max_tokens"].number::<u64>()
        };
        for effort in [None, Some("low"), Some("medium"), Some("high")] {
            assert_eq!(room(effort), Some(32_000), "{effort:?}");
        }
        for effort in [Some("xhigh"), Some("max")] {
            assert_eq!(room(effort), Some(64_000), "{effort:?}");
        }
        let body = request(Provider::Codex, "m", &[], "hello", &[], Some("max"), true).unwrap();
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
                &[],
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
