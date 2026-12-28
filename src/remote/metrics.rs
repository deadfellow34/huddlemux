//! Additive stdio/terminal fields. Never forward a raw IPC object, a tool's
//! arguments, provider credentials or the local account correlation key.
use crate::{
    agents::public,
    allowance::Card,
    hud::Hud,
    indicators::Context,
    json::{Value, quote},
    stream::Tool,
};

#[derive(Default)]
pub(super) struct Metrics {
    pub limits: Option<Vec<Card>>,
    context: Option<Context>,
    stats: Option<crate::index::Stats>,
    model: String,
    effort: String,
    summary: String,
    thinking: bool,
    phase: String,
    note: String,
    tools: Vec<Tool>,
    plan: Vec<String>,
    /// The host's provider event counter (Progress::events). Optional both
    /// ways: older hosts do not send it, older desktops ignore it.
    events: Option<u64>,
}

fn summary(s: &str) -> String {
    s.lines()
        .take(16)
        .map(public)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
pub(super) fn gauge(ctx: Context) -> String {
    let num = |n: Option<u64>| n.map_or_else(|| "null".into(), |n| n.to_string());
    format!(
        r#"{{"used":{},"size":{},"estimated":{},"at":{}}}"#,
        num(ctx.used),
        num(ctx.capacity),
        ctx.estimated,
        ctx.at.unwrap_or_default()
    )
}
/// Steps that only the window on this computer shows.
fn local(kind: &str) -> bool {
    matches!(
        kind,
        "dynamicToolCall"
            | "imageView"
            | "imageGeneration"
            | "requestUserInput"
            | "permissions"
            | "elicitation"
            // Agents travel in their own list.
            | "Agent"
            | "Task"
    )
}
impl Metrics {
    pub fn refresh(&mut self, h: &Hud) {
        self.context = Some(h.snapshot());
        if h.stats.tokens.total > 0 {
            self.stats = Some(h.stats);
        }
        self.model = public(&h.model);
        self.effort = public(&h.effort);
        self.summary = summary(&h.progress.summary);
        self.phase = public(&h.progress.phase);
        self.note = public(&h.progress.note);
        self.thinking = h.progress.thinking;
        self.events = Some(h.progress.events);
        if !h.limits.is_empty() || h.quota.is_some() {
            self.limits = Some(h.cards())
        }
    }
    /// How full the chat was when the assistant said so last.
    pub fn context(&self) -> Option<Context> {
        self.context
    }
    pub fn plan(&mut self, items: &[String]) {
        self.plan = items
            .iter()
            .take(64)
            .map(|s| public(s))
            .filter(|s| !s.is_empty())
            .collect()
    }
    pub fn tool(&mut self, t: &Tool, allow_patch: bool) {
        if t.id.is_empty()
            || t.id.len() > 256
            || t.kind.len() > 128
            || t.status.len() > 128
            || local(&t.kind)
        {
            return;
        }
        let id = public(&t.id);
        if id.is_empty() {
            return;
        }
        let tool = if let Some(old) = self.tools.iter_mut().find(|x| x.id == id) {
            old
        } else if self.tools.len() < 32 {
            self.tools.push(Tool {
                id,
                ..Default::default()
            });
            self.tools.last_mut().unwrap()
        } else {
            return;
        };
        if !t.kind.is_empty() {
            tool.kind = public(&t.kind)
        }
        if !t.detail.is_empty() {
            tool.detail = public(&t.detail)
        }
        if allow_patch && !t.patch.is_empty() && t.patch.len() <= 8192 {
            tool.patch.clone_from(&t.patch)
        }
        tool.duration = t.duration.or(tool.duration);
        // `input`, `output` and `reason` are not told here, and neither are the exit
        // codes read for the window: only Codex commands had one here. A window that
        // asks for them over SSH gets them from `bridge::story`.
        if t.kind == "commandExecution" {
            tool.exit = t.exit.or(tool.exit)
        }
        tool.status = public(&t.status)
    }
    pub fn decode(v: &Value<'_>) -> Self {
        let mut m = Self::default();
        let x = &v["context"];
        if x.exists() {
            m.context = Some(Context {
                used: x["used"].number(),
                capacity: x["size"].number(),
                at: x["at"].number(),
                estimated: x["estimated"].yes(),
            });
            m.model = public(v["model"].text());
            m.effort = public(v["effort"].text());
            m.summary = summary(v["summary"].text());
            m.thinking = v["thinking"].yes();
            m.phase = public(v["phase"].text());
            m.note = public(v["note"].text());
            m.events = v["events"].number();
        }
        let st = &v["stats"];
        if st.exists() && st["total"].number::<u64>().is_some() {
            m.stats = Some(crate::index::Stats {
                tokens: crate::model::Tokens {
                    input: st["in"].number().unwrap_or(0),
                    output: st["out"].number().unwrap_or(0),
                    read: st["read"].number().unwrap_or(0),
                    write: st["write"].number().unwrap_or(0),
                    total: st["total"].number().unwrap_or(0),
                    hour: 0,
                },
                usd: st["usd"].number::<f64>().unwrap_or(0.),
                unpriced: st["unpriced"].yes(),
                ..Default::default()
            });
        }
        if let Value::Array(cards) = &v["limits"] {
            m.limits = Some(
                cards
                    .iter()
                    .take(32)
                    .filter_map(Card::decode)
                    .filter(|c| c.provider.bin() == v["bin"].text())
                    .collect(),
            )
        }
        m.plan = v["plan"]
            .items()
            .iter()
            .take(64)
            .map(|x| public(x.text()))
            .collect();
        for t in v["tools"].items().iter().take(32) {
            m.tool(
                &Tool {
                    id: public(t["id"].text()),
                    kind: public(t["kind"].text()),
                    detail: public(t["detail"].text()),
                    status: public(t["status"].text()),
                    exit: t["exit"].number(),
                    duration: t["duration"].number(),
                    ..Default::default()
                },
                false,
            )
        }
        m
    }
    pub fn fields(&self) -> String {
        let mut fields = String::new();
        if let Some(cards) = &self.limits {
            let rows = cards
                .iter()
                .take(32)
                .filter(|c| !c.windows.is_empty())
                .map(Card::encode)
                .collect::<Vec<_>>()
                .join(",");
            fields.push_str(&format!(r#""limits":[{rows}],"#));
        }
        let Some(ctx) = self.context else {
            return fields;
        };
        let num = |n: Option<u64>| n.map_or_else(|| "null".into(), |n| n.to_string());
        let context = gauge(ctx);
        let tools=self.tools.iter().map(|t| {
            let exit=t.exit.map_or("null".into(),|x|x.to_string());
            format!(
                r#"{{"detail":{},"exit":{exit},"duration":{},"id":{},"kind":{},"status":{},"patch":{}}}"#,
                quote(&t.detail),num(t.duration),quote(&t.id),quote(&t.kind),quote(&t.status),quote(&t.patch)
            )
        }).collect::<Vec<_>>().join(",");
        let plan = self
            .plan
            .iter()
            .map(|p| quote(p))
            .collect::<Vec<_>>()
            .join(",");
        let events = self
            .events
            .map_or_else(String::new, |n| format!(r#""events":{n},"#));
        let stats = self.stats.filter(|s| s.tokens.total > 0).map_or_else(
            String::new,
            |s| {
                format!(
                    r#""stats":{{"in":{},"out":{},"read":{},"write":{},"total":{},"usd":{:.6},"unpriced":{}}},"#,
                    s.tokens.input,
                    s.tokens.output,
                    s.tokens.read,
                    s.tokens.write,
                    s.tokens.total,
                    s.usd,
                    s.unpriced
                )
            },
        );
        fields.push_str(&format!(
            r#""context":{context},{stats}"model":{},"effort":{},"summary":{},"thinking":{},"phase":{},"note":{},"tools":[{tools}],"plan":[{plan}],{events}"#,
            quote(&self.model),quote(&self.effort),quote(&self.summary),self.thinking,quote(&self.phase),quote(&self.note)
        ));
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watch_is_additive_and_never_forwards_a_raw_provider_payload() {
        let legacy = crate::json::parse(br#"{"text":"old"}"#).unwrap();
        assert_eq!(Metrics::decode(&legacy).fields(), "");
        let v=crate::json::parse(br#"{"context":{"used":0,"size":100,"extra":"PRIVATE"},"bin":"codex","summary":"public\nPRIVATE\nAuthorization: bearer PRIVATE","tools":[{"kind":"Bash","id":"a","patch":"PRIVATE","detail":"token=PRIVATE","name":"PRIVATE"}],"plan":["public","PRIVATE"],"limits":[{"provider":"claude","at":4,"windows":[{"remaining":100}]}]}"#).unwrap();
        let fields = Metrics::decode(&v).fields();
        assert!(!fields.contains("PRIVATE"));
        let body = format!(r#"{{{fields}"turn":1}}"#);
        let data = crate::json::parse(body.as_bytes()).unwrap();
        assert_eq!(data["context"]["used"].number::<u64>(), Some(0));
        assert_eq!(data["summary"].text(), "public");
        assert!(matches!(&data["limits"],Value::Array(a) if a.is_empty()));
        assert_eq!(data["tools"].items()[0]["kind"].text(), "Bash");
    }
    /// Steps as a provider fills them for the local window.
    fn detailed(kind: &str) -> Tool {
        Tool {
            id: format!("id {kind}"),
            kind: kind.into(),
            name: "ADI".into(),
            detail: "src/a.rs".into(),
            status: "Hata".into(),
            patch: "YAMA".into(),
            input: "GİRDİ".into(),
            output: "ÇIKTI".into(),
            reason: "NEDEN".into(),
            duration: Some(5),
            exit: Some(3),
        }
    }
    #[test]
    fn local_details_of_a_step_never_travel() {
        let chat = crate::chat::Chat::new(crate::model::Provider::Codex, None).unwrap();
        for patches in [true, false] {
            let mut m = Metrics::default();
            m.refresh(&Hud::new(&chat, &Default::default()));
            for kind in ["commandExecution", "fileChange", "edit", "execute", "Bash"] {
                m.tool(&detailed(kind), patches);
                // Later pieces of the same step are held to the same rule.
                m.tool(&detailed(kind), patches)
            }
            // Kinds that only the local window knows are not sent at all.
            for kind in [
                "imageView",
                "imageGeneration",
                "dynamicToolCall",
                "requestUserInput",
                "permissions",
                "elicitation",
                "Agent",
                "Task",
            ] {
                m.tool(&detailed(kind), patches)
            }
            let wire = format!("{{{}\"turn\":1}}", m.fields());
            for local in ["ADI", "GİRDİ", "ÇIKTI", "NEDEN"] {
                assert!(!wire.contains(local), "{local}: {wire}");
            }
            assert_eq!(wire.contains("YAMA"), patches);
            let v = crate::json::parse(wire.as_bytes()).unwrap();
            let tools = v["tools"].items();
            assert_eq!(tools.len(), 5);
            for t in tools {
                let Value::Object(fields) = t else {
                    panic!("{wire}")
                };
                let mut keys = fields.iter().map(|(k, _)| &**k).collect::<Vec<_>>();
                keys.sort_unstable();
                assert_eq!(
                    keys,
                    [
                        "detail", "duration", "exit", "id", "kind", "patch", "status"
                    ]
                );
                // Exit codes came from Codex only, and that stays so.
                let codex = t["kind"].text() == "commandExecution";
                assert_eq!(t["exit"].number(), codex.then_some(3));
            }
        }
    }
    #[test]
    fn event_counter_is_optional_both_ways() {
        // An older host or terminal sends no counter, and none is made up.
        let old =
            crate::json::parse(br#"{"context":{"used":1,"size":100},"phase":"Komut"}"#).unwrap();
        let fields = Metrics::decode(&old).fields();
        assert!(fields.contains(r#""phase":"Komut""#) && !fields.contains("events"));
        // A new host sends it with the progress fields; the relay keeps it.
        let chat = crate::chat::Chat::new(crate::model::Provider::Codex, None).unwrap();
        let mut hud = Hud::new(&chat, &Default::default());
        hud.progress.events = 7;
        hud.effort = "xhigh".into();
        let mut m = Metrics::default();
        m.refresh(&hud);
        let body = format!(r#"{{{}"turn":1}}"#, m.fields());
        let v = crate::json::parse(body.as_bytes()).unwrap();
        assert_eq!(v["events"].number::<u64>(), Some(7));
        assert!(Metrics::decode(&v).fields().contains(r#""effort":"xhigh""#));
        assert!(Metrics::decode(&v).fields().contains(r#""events":7,"#));
    }
}
