use super::*;
use crate::{
    refusal,
    stream::{Answer, Ask, visible},
};
/// Characters in the name of a lasting yes. Nobody would read more of them.
const NAME: usize = 240;
pub(super) struct Pending {
    id: String,
    at: Instant,
    tool: String,
    ask: Ask,
    allow: Option<Choice>,
    always: Option<Choice>,
    reject: Option<Choice>,
}
impl Pending {
    /// Whether the front end has given up on an answer.
    pub(super) fn late(&self, out: &dyn Sink) -> bool {
        out.patience()
            .is_some_and(|limit| self.at.elapsed() >= limit)
    }
}
/// An option of the agent, offered once and with an id of its own.
struct Choice {
    id: String,
    name: String,
}
fn pick(v: &Value<'_>, kind: &str) -> Option<Choice> {
    let opts = v["options"].items();
    let mut matches = opts.iter().filter(|o| o["kind"].text() == kind);
    let option = matches.next()?;
    let id = option["optionId"].text();
    (!id.is_empty()
        && matches.next().is_none()
        && opts.iter().filter(|o| o["optionId"].text() == id).count() == 1)
        .then(|| Choice {
            id: quote(id),
            name: visible(&clean(option["name"].text())),
        })
}
/// A yes that lasts. Its name is all that tells the user what it covers, so it
/// is never cut short.
fn always(v: &Value<'_>) -> Option<Choice> {
    let fits = |c: &Choice| (1..=NAME).contains(&c.name.chars().count());
    pick(v, "allow_always").filter(fits)
}
/// The protocol does not say what a lasting yes covers, only the agent knows.
fn lasting(always: &Choice) -> String {
    format!(
        "Asistanın “{}” seçeneği kullanılır. Neler için yeniden sorulmayacağına o karar verir. Bu izin sohbet kapandıktan sonra da geçerli kalabilir.",
        always.name
    )
}
impl Client {
    pub(super) fn answer(
        &mut self,
        key: u64,
        answer: Option<Answer>,
        out: &mut dyn Sink,
    ) -> Result<()> {
        let Some(req) = self.pending.remove(&key) else {
            return Ok(());
        };
        out.withdraw(key);
        let answer = answer.filter(|_| !out.cancelled() && !req.late(out));
        let answer = answer.map(|answer| req.ask.settle(answer));
        let (chosen, allowed) = match &answer {
            Some(Answer::Allow) => (req.allow, true),
            Some(Answer::Session) => (req.always, true),
            Some(_) => (req.reject, false),
            None => (None, false),
        };
        if let Some(t) = self.tools.get_mut(&req.tool) {
            t.status = if chosen.is_none() {
                "Durduruldu"
            } else if allowed {
                "İzin verildi"
            } else {
                "Reddedildi"
            }
            .into();
            out.event(Event::Tool(t.clone()))
        }
        if matches!(answer, Some(Answer::DenyWith(_))) {
            out.event(Event::Notice(refusal::UNSENT.into()))
        }
        self.respond(&req.id, chosen.as_ref().map(|c| c.id.as_str()))
    }
    /// Full access came while cards were open: they are answered with it.
    pub(super) fn let_go(&mut self, out: &mut dyn Sink) -> Result<()> {
        if !self.free {
            return Ok(());
        }
        let able = self.pending.iter().filter(|(_, p)| p.allow.is_some());
        let keys: Vec<u64> = able.map(|(key, _)| *key).collect();
        for key in keys {
            self.answer(key, Some(Answer::Allow), out)?
        }
        Ok(())
    }
    fn respond(&mut self, id: &str, selected: Option<&str>) -> Result<()> {
        let outcome = selected.map_or_else(
            || r#"{"outcome":"cancelled"}"#.into(),
            |o| format!(r#"{{"outcome":"selected","optionId":{o}}}"#),
        );
        self.pipe.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"result":{{"outcome":{outcome}}}}}"#
        ))
    }
    /// Declines without a card and tells the window why.
    fn refuse(
        &mut self,
        id: &str,
        call: &Value<'_>,
        why: refusal::Why,
        out: &mut dyn Sink,
    ) -> Result<()> {
        let tool = call["toolCallId"].text();
        if let Some(t) = self.tools.get_mut(tool) {
            t.status = "Reddedildi".into();
            t.reason = why.into();
            out.event(Event::Tool(t.clone()))
        } else {
            // Not followed, but a refusal must not go unseen.
            let mut step = Tool {
                id: tool.into(),
                kind: clean(call["kind"].text()),
                name: title(call["title"].text()),
                status: "Reddedildi".into(),
                reason: why.into(),
                ..Default::default()
            };
            detail::fill(&mut step, call);
            out.event(Event::Tool(step))
        }
        self.respond(id, None)
    }
    pub(super) fn request(
        &mut self,
        v: &Value<'_>,
        active: bool,
        out: &mut dyn Sink,
    ) -> Result<()> {
        let id = v["id"].encode();
        let p = &v["params"];
        if v["method"].text() != "session/request_permission" {
            return self.pipe.send(&format!(
                r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":-32601,"message":"Unsupported"}}}}"#
            ));
        }
        let t = &p["toolCall"];
        let tool = t["toolCallId"].text();
        let ours = active && p["sessionId"].text() == self.remote && !tool.is_empty();
        if ours && self.pending.len() >= 8 {
            return self.refuse(&id, t, refusal::MANY, out);
        }
        if !ours || !self.seen.insert(id.clone()) {
            return self.respond(&id, None);
        }
        self.caps.permission = true;
        let allow = pick(p, "allow_once");
        let always = always(p);
        let reject = pick(p, "reject_once");
        self.tool(t, out);
        // Nobody has to read what is allowed anyway.
        if self.free
            && let Some(yes) = allow.as_ref().or(always.as_ref())
        {
            if let Some(info) = self.tools.get_mut(tool) {
                info.status = "İzin verildi".into();
                out.event(Event::Tool(info.clone()))
            }
            let yes = yes.id.clone();
            return self.respond(&id, Some(&yes));
        }
        let card = match self.tools.get(tool) {
            Some(info) => refusal::acp(info, t, allow.is_some()),
            None => Err(refusal::FULL),
        };
        let detail = match card {
            Ok(detail) => detail,
            Err(why) => return self.refuse(&id, t, why, out),
        };
        let Some(info) = self.tools.get_mut(tool) else {
            return self.respond(&id, None);
        };
        info.status = "İzin bekliyor".into();
        out.event(Event::Tool(info.clone()));
        let ask = Ask {
            session: always.as_ref().map(lasting),
            lasting: always.is_some(),
            ..Ask::new(&info.kind, &detail)
        };
        self.next += 1;
        let key = self.next;
        let answer = out.request(key, &ask);
        self.pending.insert(
            key,
            Pending {
                id,
                tool: tool.into(),
                // A prompt that has waited for its answer cannot be late with it.
                at: Instant::now(),
                ask,
                allow,
                always,
                reject,
            },
        );
        if let Some(answer) = answer {
            self.answer(key, (!out.cancelled()).then_some(answer), out)?
        }
        Ok(())
    }
}
