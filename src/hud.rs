//! Conversation counters and estimates. Context is a snapshot, not a running total.
use crate::{
    catalog::Catalog,
    chat::Chat,
    index::Stats,
    json::Value,
    model::{Tokens, clean},
    quota::Quota,
};

// Standard USD / million tokens: uncached, read, five-minute write, output. A write that is
// kept for an hour costs twice as much as uncached input.
pub fn estimate(model: &str, t: Tokens) -> Option<f64> {
    if t.read.saturating_add(t.write) > t.input || t.input.saturating_add(t.output) != t.total {
        return None;
    }
    let long = t.input > 272_000;
    let (i, r, w, o) = match model {
        "gpt-6.3-astra" | "gpt-6.2-astra" if long => (16., 0.8, 20., 60.),
        "gpt-6.3-astra" | "gpt-6.2-astra" => (8., 0.4, 10., 40.),
        "gpt-6.2-sol" | "gpt-6.1-sol" if long => (4., 0.2, 5., 15.),
        "gpt-6.2-sol" | "gpt-6.1-sol" => (2., 0.1, 2.5, 10.),
        "gpt-6.1-terra" if long => (2., 0.1, 2.5, 7.5),
        "gpt-6.1-terra" => (1., 0.05, 1.25, 5.),
        "gpt-6-luna" if long => (0.2, 0.02, 0.25, 0.75),
        "gpt-6-luna" => (0.1, 0.01, 0.125, 0.5),
        "gpt-5.4-mini" if t.write == 0 => (0.75, 0.075, 0., 4.5),
        "claude-fable-5-2" => (8., 0.20, 10., 40.),
        "claude-opus-5-6" | "claude-opus-5-5" => (4., 0.20, 5., 20.),
        "claude-sonnet-5-6" | "claude-sonnet-5-5" => (2., 0.10, 2.5, 10.),
        "claude-haiku-5-5" if t.input > 100_000 => (0.5, 0.05, 0.625, 2.5),
        "claude-haiku-5-5" => (0.1, 0.01, 0.125, 0.5),
        _ => return None,
    };
    let hour = t.hour.min(t.write);
    Some(
        ((t.input - t.read - t.write) as f64 * i
            + t.read as f64 * r
            + (t.write - hour) as f64 * w
            + hour as f64 * i * 2.
            + t.output as f64 * o)
            / 1e6,
    )
}
pub fn count(n: u64) -> String {
    match n {
        0..=9999 => amount(n),
        10000..=999999 => format!("{:.1}K", n as f64 / 1000.),
        1000000..=999999999 => format!("{:.2}M", n as f64 / 1e6),
        _ => format!("{:.2}B", n as f64 / 1e9),
    }
}
fn breakdown(t: &Value<'_>) -> Option<Tokens> {
    Some(Tokens {
        input: t["inputTokens"].number().unwrap_or(0),
        read: t["cachedInputTokens"].number().unwrap_or(0),
        write: t["cacheWriteInputTokens"].number().unwrap_or(0),
        output: t["outputTokens"].number().unwrap_or(0),
        total: t["totalTokens"].number()?,
        hour: 0,
    })
}
pub struct Hud {
    pub stats: Stats,
    pub model: String,
    pub effort: String,
    pub context: Option<u64>,
    pub measured: Option<i64>,
    pub estimated: bool,
    pub capacity: Option<u64>,
    /// The sum of all tokens that Codex told last.
    counted: Option<u64>,
    pub quota: Option<Quota>,
    pub limits: Vec<crate::allowance::Card>,
    pub visible: bool,
    pub connection: crate::connection::Connection,
    /// The account of the assistant that the chat uses.
    pub account: crate::accounts::Account,
    pub project: String,
    pub notice: String,
    pub progress: crate::progress::Progress,
    /// The commands that run on, for the terminal. The window has a list of its own.
    pub left: crate::chores::Shown,
}
impl Hud {
    pub fn new(chat: &Chat, catalog: &Catalog) -> Self {
        let m = catalog.current(chat);
        Self {
            stats: chat.stats,
            model: m.id,
            effort: m.default,
            context: chat.context,
            measured: None,
            estimated: chat.connection.provider() == crate::model::Provider::Claude,
            capacity: chat.capacity.or(m.window),
            counted: None,
            quota: chat.quota.clone(),
            limits: vec![],
            visible: true,
            connection: chat.connection,
            account: chat.account,
            project: clean(&chat.cwd.file_name().unwrap_or_default().to_string_lossy()),
            notice: String::new(),
            progress: crate::progress::Progress::new(chat.thinking),
            left: Default::default(),
        }
    }
    pub fn snapshot(&self) -> crate::indicators::Context {
        crate::indicators::Context {
            used: self.context,
            capacity: self.capacity,
            at: self.measured,
            estimated: self.estimated,
        }
    }
    pub fn invalidate(&mut self) {
        self.context = None;
        self.measured = None;
        self.estimated = false;
    }
    pub fn model_changed(&mut self, model: String) {
        if !crate::catalog::means(&self.model, &model) {
            self.invalidate();
            self.capacity = None;
        }
        self.model = model;
    }
    /// Whose quota the chat uses.
    pub fn owner(&self) -> crate::allowance::Owner {
        (self.connection.provider(), self.account)
    }
    /// The chat goes on in another account. The numbers of the one before are not its own.
    pub fn moved(&mut self, account: crate::accounts::Account) {
        if std::mem::replace(&mut self.account, account) != account {
            self.quota = None
        }
    }
    pub fn cards(&self) -> Vec<crate::allowance::Card> {
        if self.connection.api() {
            return vec![];
        }
        crate::allowance::combined_of(self.owner(), self.quota.as_ref(), &[&self.limits])
    }
    pub fn record(&mut self, t: Tokens) {
        self.measured = Some(crate::time::now());
        self.context = Some(t.total);
        self.stats.record(&self.model, t)
    }
    pub fn codex_usage(&mut self, v: &Value<'_>) {
        let total = breakdown(&v["total"]);
        let window = v["modelContextWindow"].number::<u64>().filter(|n| *n > 0);
        // When the context was too full for an answer, Codex sets its sum to the size of the
        // window, with nothing in it, and counts on from there.
        let full = total.is_some_and(|t| t.input == 0 && Some(t.total) == window);
        // Only its own sums say what is late: that of a chat from the list has the
        // sub-agents in it as well, which Codex counts elsewhere.
        let sum = total.map(|t| t.total);
        if !full
            && sum
                .zip(self.counted)
                .is_some_and(|(now, before)| now < before)
        {
            return;
        }
        self.counted = sum.or(self.counted);
        self.capacity = window.or(self.capacity);
        let Some(last) = breakdown(&v["last"]) else {
            return;
        };
        self.measured = Some(crate::time::now());
        self.context = if full { window } else { Some(last.total) };
        if let Some(total) = total {
            if total.total <= self.stats.tokens.total {
                return;
            }
            let d = total.delta(self.stats.tokens);
            self.stats.record(&self.model, d);
            self.stats.tokens = total;
        } else {
            self.stats.record(&self.model, last)
        }
    }
}
pub fn amount(v: u64) -> String {
    let raw = v.to_string();
    let mut out = String::new();
    for (i, digit) in raw.chars().enumerate() {
        if i != 0 && (raw.len() - i).is_multiple_of(3) {
            out.push('.')
        }
        out.push(digit);
    }
    out
}
