//! What a chat has used, on its way to a window that asks for it. The logs are read beside
//! the requests, for the first look at long ones takes its time and a host answers nobody
//! else meanwhile. An older host does not know the question.
use crate::{
    archive::ledger::{HEAVY, Ledger, Ledgers, Turn},
    chat::Chat,
    index::Stats,
    json::{Value, quote},
    model::{Tokens, clean},
    time,
};
use std::{
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::Duration,
};

/// Stands in the features of a host, and is the name of the request.
pub const FEATURE: &str = "ledger";
/// The last turns are told. Those before them stand far up in the chat.
const TURNS: usize = 200;
/// So long a request waits for the reader, which most of the time is ready by then.
const SOON: Duration = Duration::from_millis(250);
/// So long the reader goes on for one request.
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(in crate::remote) struct Books {
    ledgers: Arc<Mutex<Ledgers>>,
}
impl Books {
    /// Without a chat, or when the reader is not ready yet, only `whole` is told: it is off
    /// when asking again helps.
    pub fn tell(&self, chat: Option<Chat>) -> String {
        const LATER: &str = r#"{"whole":false}"#;
        const NOTHING: &str = r#"{"whole":true}"#;
        let Some(chat) = chat.filter(|chat| chat.id.is_some()) else {
            return NOTHING.into();
        };
        let ledgers = self.ledgers.clone();
        // One that still reads is not joined by another.
        if ledgers.try_lock().is_err() {
            return LATER.into();
        }
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut ledgers = ledgers.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = tx.send(ledgers.look(&chat, PATIENCE));
        });
        match rx.recv_timeout(SOON) {
            Ok(Some(ledger)) => encode(&ledger),
            Ok(None) => NOTHING.into(),
            Err(_) => LATER.into(),
        }
    }
}
fn stats(s: &Stats) -> String {
    let t = s.tokens;
    let usd = if s.usd.is_finite() { s.usd } else { 0. };
    format!(
        "[{},{},{},{},{},{},{},{usd:.6},{}]",
        t.input, t.output, t.read, t.write, t.total, s.sub, s.count, s.unpriced
    )
}
pub fn encode(ledger: &Ledger) -> String {
    let tools = ledger.tools.iter();
    let tools = tools.map(|(name, count)| format!("[{},{count}]", quote(name)));
    let skip = ledger.turns.len().saturating_sub(TURNS);
    let turns = ledger.turns.iter().skip(skip);
    let turns = turns.map(|t| format!("[{},{},{}]", t.at, t.tools, stats(&t.stats)));
    let words = ledger.words.iter().take(HEAVY);
    let words = words.map(|(at, words)| format!("[{at},{}]", quote(words)));
    let (tools, turns): (Vec<_>, Vec<_>) = (tools.collect(), turns.collect());
    let words: Vec<_> = words.collect();
    format!(
        r#"{{"whole":{},"partial_coverage":{},"now":{},"stats":{},"agents":{},"seconds":{},"tools":[{}],"skipped_turns":{},"turns":[{}],"words":[{}]}}"#,
        ledger.whole,
        ledger.partial_coverage,
        time::now(),
        stats(&ledger.stats),
        ledger.agents,
        ledger.seconds,
        tools.join(","),
        ledger.skipped_turns.saturating_add(skip),
        turns.join(","),
        words.join(",")
    )
}
fn read_stats(v: &Value<'_>) -> Option<Stats> {
    let v = v.items();
    let at = |i: usize| v.get(i)?.number::<u64>();
    Some(Stats {
        tokens: Tokens {
            input: at(0)?,
            output: at(1)?,
            read: at(2)?,
            write: at(3)?,
            total: at(4)?,
            hour: 0,
        },
        sub: at(5)?,
        count: at(6)?.try_into().ok()?,
        usd: v
            .get(7)?
            .number::<f64>()
            .filter(|usd| usd.is_finite() && *usd >= 0.)?,
        unpriced: v.get(8)?.yes(),
    })
}
/// None for an answer that says only whether asking again helps.
pub fn decode(v: &Value<'_>) -> Option<Ledger> {
    let tool = |v: &Value<'_>| {
        let [name, count] = v.items() else {
            return None;
        };
        let name: String = clean(name.text()).chars().take(60).collect();
        Some((name, count.number()?)).filter(|(name, _)| !name.is_empty())
    };
    let turn = |v: &Value<'_>| {
        let [at, tools, stats] = v.items() else {
            return None;
        };
        Some(Turn {
            at: at.number()?,
            tools: tools.number()?,
            stats: read_stats(stats)?,
        })
    };
    let words = |v: &Value<'_>| {
        let [at, words] = v.items() else {
            return None;
        };
        let words: String = clean(words.text()).chars().take(90).collect();
        Some((at.number()?, words)).filter(|(_, words)| !words.is_empty())
    };
    let opened = v["words"].items().iter().take(HEAVY);
    let tools = v["tools"].items().iter().take(256);
    let turns = v["turns"].items().iter().take(TURNS);
    Some(Ledger {
        stats: read_stats(&v["stats"])?,
        tools: tools.filter_map(tool).collect(),
        agents: v["agents"].number()?,
        seconds: v["seconds"].number()?,
        skipped_turns: v["skipped_turns"].number::<usize>().unwrap_or_default(),
        turns: turns.filter_map(turn).collect(),
        words: opened.filter_map(words).collect(),
        partial_coverage: v["partial_coverage"].yes(),
        whole: v["whole"].yes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn a_ledger_survives_the_way() {
        let stats = Stats {
            tokens: Tokens {
                input: 1,
                output: 2,
                read: 3,
                write: 4,
                total: 3_861_233_714,
                hour: 0,
            },
            sub: 5,
            count: 6,
            usd: 2298.75,
            unpriced: true,
        };
        let turn = |at| Turn {
            at,
            stats,
            tools: 9,
        };
        let mut ledger = Ledger {
            stats,
            tools: vec![("Bash".into(), 16), ("\"ad\"".into(), 1)],
            agents: 3,
            seconds: 77,
            skipped_turns: 0,
            turns: (0..300).map(turn).collect(),
            words: vec![(7, "“Havuzu” kur".into())],
            partial_coverage: true,
            whole: true,
        };
        let text = encode(&ledger);
        ledger.turns.drain(..100);
        ledger.skipped_turns = 100;
        assert_eq!(decode(&json::parse(text.as_bytes()).unwrap()), Some(ledger));
        assert!(text.len() < 32 * 1024);
    }

    #[test]
    fn a_chat_that_has_not_begun_has_used_nothing() {
        let told = Books::default().tell(None);
        let told = json::parse(told.as_bytes()).unwrap();
        assert!(told["whole"].yes() && decode(&told).is_none());
        let books = Books::default();
        let _reads = books.ledgers.lock().unwrap();
        let mut chat = Chat::new(crate::model::Provider::Claude, None).unwrap();
        chat.id = Some("a1".into());
        assert_eq!(books.tell(Some(chat)), r#"{"whole":false}"#);
    }
}
