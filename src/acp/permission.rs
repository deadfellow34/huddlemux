use super::*;
use crate::{
    rules::{self, Rules, Ruling},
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
    /// The step as the agent sent it. What the rules say to it can change while the card is open.
    call: String,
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
        let yes = matches!(answer, Some(Answer::Allow | Answer::Session));
        if yes && self.bars(key, out)? {
            return Ok(());
        }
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
        } else {
            self.down = !allowed && chosen.is_some()
        }
        self.respond(&req.id, chosen.as_ref().map(|c| c.id.as_str()))
    }
    /// Full access came while cards were open: they are answered with it, but for those that only
    /// the user can answer. One that is blocked by now is refused.
    pub(super) fn let_go(&mut self, out: &mut dyn Sink) -> Result<()> {
        if !self.free {
            return Ok(());
        }
        let open = self.pending.iter();
        let open: Vec<_> = open.map(|(key, p)| (*key, p.call.clone())).collect();
        for (key, call) in open {
            let Some(call) = json::parse(call.as_bytes()) else {
                continue;
            };
            let able = self.pending.get(&key).is_some_and(|p| p.allow.is_some());
            match self.ruling(&call) {
                Ruling::Blocked => self.block(key, &call, out)?,
                Ruling::Free if able => self.answer(key, Some(Answer::Allow), out)?,
                Ruling::Free | Ruling::Unsure => {}
            }
        }
        Ok(())
    }
    /// Whether the user has blocked the command since its card came up. Then a yes is none.
    fn bars(&mut self, key: u64, out: &mut dyn Sink) -> Result<bool> {
        let call = self.pending.get(&key).map(|req| req.call.clone());
        let call = call
            .as_deref()
            .and_then(|call| json::parse(call.as_bytes()));
        let Some(call) = call.filter(|call| self.ruling(call) == Ruling::Blocked) else {
            return Ok(false);
        };
        self.block(key, &call, out)?;
        Ok(true)
    }
    /// Takes an open card away: a deny rule stands in it.
    fn block(&mut self, key: u64, call: &Value<'_>, out: &mut dyn Sink) -> Result<()> {
        let Some(req) = self.pending.remove(&key) else {
            return Ok(());
        };
        out.withdraw(key);
        self.refused(call, refusal::RULE, out);
        self.respond(&req.id, req.reject.map(|no| no.id).as_deref())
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
    /// Answers a request of the agent with a no that nobody has to read.
    pub(super) fn decline(&mut self, v: &Value<'_>) -> Result<()> {
        let id = v["id"].encode();
        if v["method"].text() == "session/request_permission" {
            return self.respond(&id, None);
        }
        self.pipe.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":-32601,"message":"Unsupported"}}}}"#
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
        self.refused(call, why, out);
        self.respond(id, None)
    }
    /// The step says why it was turned down.
    pub(super) fn refused(&mut self, call: &Value<'_>, why: refusal::Why, out: &mut dyn Sink) {
        let tool = call["toolCallId"].text();
        self.down = true;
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
    }
    /// What the deny rules of the user say about what the step would run.
    pub(super) fn ruling(&self, call: &Value<'_>) -> Ruling {
        let Ok(rules) = Rules::for_project(&self.dir) else {
            return Ruling::Unsure;
        };
        let known = self.tools.get(call["toolCallId"].text());
        ruling(&rules, known, call)
    }
    /// Full access says yes to a request of this chat with which no deny rule can have to do, also
    /// where nobody sees it. Only the access of this moment counts, and in doubt it is no yes.
    pub(super) fn waves_through(&mut self, v: &Value<'_>) -> bool {
        let p = &v["params"];
        let call = &p["toolCall"];
        let tool = call["toolCallId"].text();
        // What came before the request may be unread, so it has to say itself what it runs.
        let told = |input: &Value<'_>| matches!(input, Value::Object(all) if !all.is_empty());
        let clear = self.tools.contains_key(tool)
            || !matches!(call["kind"].text(), "execute" | "")
            || [&call["rawInput"], &call["args"]].into_iter().any(told);
        if !self.free || tool.is_empty() || !clear {
            return false;
        }
        let Some(yes) = pick(p, "allow_once").or_else(|| always(p)) else {
            return false;
        };
        let id = v["id"].encode();
        self.seen.insert(id.clone()) && self.respond(&id, Some(&yes.id)).is_ok()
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
            return self.decline(v);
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
        let ruling = self.ruling(t);
        if ruling == Ruling::Blocked {
            self.refused(t, refusal::RULE, out);
            let no = reject.map(|no| no.id);
            return self.respond(&id, no.as_deref());
        }
        // Nobody has to read what is allowed anyway.
        if self.free
            && ruling == Ruling::Free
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
            Ok(detail) if detail.len() > out.room() => {
                return self.refuse(&id, t, refusal::LONG, out);
            }
            Ok(detail) => detail,
            Err(why) => return self.refuse(&id, t, why, out),
        };
        let Some(info) = self.tools.get_mut(tool) else {
            return self.respond(&id, None);
        };
        info.status = "İzin bekliyor".into();
        out.event(Event::Tool(info.clone()));
        let kind = match info.kind.as_str() {
            "" => "other",
            kind => kind,
        };
        let ask = Ask {
            session: always.as_ref().map(lasting),
            lasting: always.is_some(),
            ..Ask::new(kind, &detail)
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
                call: t.encode(),
            },
        );
        if let Some(answer) = answer {
            self.answer(key, (!out.cancelled()).then_some(answer), out)?
        }
        Ok(())
    }
}

/// Some agents name the command only in the title of the step, or only when it begins. What is
/// kept of that is cut, so it counts only where the request itself names no command.
pub(crate) fn ruling(rules: &Rules, known: Option<&Tool>, call: &Value<'_>) -> Ruling {
    let inputs = [&call["rawInput"], &call["args"]];
    let own = inputs.map(|input| rules.ruling_of_input(input));
    let own = own.into_iter().max().unwrap_or_default();
    if inputs.into_iter().any(rules::names_command) {
        return own;
    }
    let (kind, lines) = match known {
        Some(t) => (&*t.kind, vec![&*t.name, &*t.input]),
        // Too many steps are open to follow this one.
        None => (call["kind"].text(), vec![call["title"].text()]),
    };
    match kind {
        "execute" | "" => own.max(rules.ruling(lines)),
        _ => own,
    }
}

#[test]
fn a_forbidden_command_is_found_wherever_the_agent_names_it() {
    let rules = Rules {
        deny: vec!["rm -rf".into()],
        ..Default::default()
    };
    let step = |kind: &str, name: &str, input: &str| Tool {
        kind: kind.into(),
        name: name.into(),
        input: input.into(),
        ..Default::default()
    };
    let test = |known: Option<Tool>, call: &str| {
        let call = crate::json::parse(call.as_bytes()).unwrap();
        ruling(&rules, known.as_ref(), &call) == Ruling::Blocked
    };
    let bare = r#"{"toolCallId":"a"}"#;
    assert!(test(Some(step("execute", "rm -r -f x", "")), bare));
    assert!(test(Some(step("execute", "Temizle", "rm -rf x")), bare));
    assert!(test(Some(step("", "rm -rf x", "")), bare));
    assert!(!test(Some(step("read", "rm -rf.md", "")), bare));
    let unknown = r#"{"toolCallId":"b","kind":"execute","title":"rm -rf x"}"#;
    assert!(test(None, unknown));
    assert!(!test(None, r#"{"kind":"read","title":"rm -rf.md"}"#));
    let raw = r#"{"kind":"execute","rawInput":{"executable":"rm","args":["-rf","x"]}}"#;
    assert!(test(None, raw));
    assert!(test(
        None,
        r#"{"kind":"other","args":{"command":"rm -rf x"}}"#
    ));
}
/// What the rules say when agy asks for this command, after it has told about its step.
#[cfg(test)]
pub(crate) fn asked(rules: &Rules, command: &str) -> Ruling {
    let input = format!(r#"{{"CommandLine":{},"Cwd":"/x"}}"#, quote(command));
    let name = quote(command);
    let call = format!(r#"{{"kind":"execute","title":{name},"rawInput":{input}}}"#);
    let call = crate::json::parse(call.as_bytes()).unwrap();
    let mut step = Tool {
        kind: "execute".into(),
        name: title(command),
        ..Default::default()
    };
    detail::fill(&mut step, &call);
    ruling(rules, Some(&step), &call)
}
/// Only the begin of a long command is kept, without the end of the text in it.
#[test]
fn a_long_text_in_a_command_is_not_cut_for_the_rules() {
    let rules = Rules {
        deny: vec!["touch -ac".into()],
        ..Default::default()
    };
    let prose = "Do not run it:\n\ntouch -c -a m\n\nIt is only a word here.\n".repeat(120);
    let command = format!("cat > a.md <<'EOF'\n{prose}EOF");
    assert_eq!(asked(&rules, &command), Ruling::Free);
    let command = format!("{command}\ntouch -a -c m");
    assert_eq!(asked(&rules, &command), Ruling::Blocked);
    // The words after a program that nobody names say too little by themselves.
    let call = r#"{"rawInput":{"args":["-c","-a","m"]}}"#;
    let call = crate::json::parse(call.as_bytes()).unwrap();
    let step = Tool {
        kind: "execute".into(),
        name: "touch -c -a m".into(),
        ..Default::default()
    };
    assert_eq!(ruling(&rules, Some(&step), &call), Ruling::Blocked);
}
