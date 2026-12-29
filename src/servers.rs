//! The MCP servers of a chat as its assistant knows them, not as they stand in a file: which
//! of them are connected, and why another one is not. `mcp_manage` changes the files.
use crate::json::{Value, quote};

/// Nobody has more, and each of them is a line in the window.
pub const MAX: usize = 32;
/// So long the name of one is, and the reason why it is not there.
pub(crate) const NAME: usize = 60;
pub(crate) const WHY: usize = 240;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Starting,
    /// It is connected with the next message or when it is needed.
    Later,
    Ready,
    /// It waits until the user signs in.
    Login,
    Failed,
    Off,
}
impl State {
    const ALL: [(Self, &str); 6] = [
        (Self::Starting, "starting"),
        (Self::Later, "later"),
        (Self::Ready, "ready"),
        (Self::Login, "login"),
        (Self::Failed, "failed"),
        (Self::Off, "off"),
    ];
    fn word(self) -> &'static str {
        let found = Self::ALL.iter().find(|(state, _)| *state == self);
        found.map_or("", |(_, word)| word)
    }
    fn of(word: &str) -> Option<Self> {
        let found = Self::ALL.iter().find(|(_, w)| *w == word);
        found.map(|(state, _)| *state)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Server {
    /// As it is shown. An order names the server by it.
    pub name: String,
    pub state: State,
    /// None: nobody has told.
    pub tools: Option<u32>,
    /// Why it is not there, in the words of the assistant and without secrets.
    pub why: String,
    /// The assistant can switch it off and on while the chat is open.
    pub switch: bool,
}
/// What the user wants of one of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Again(String),
    Switch(String, bool),
}
impl Order {
    pub fn name(&self) -> &str {
        match self {
            Self::Again(name) | Self::Switch(name, _) => name,
        }
    }
    /// The question to another computer, after its `op`.
    pub fn fields(&self) -> String {
        let name = quote(self.name());
        match self {
            Self::Again(_) => format!(r#""server":{name},"again":true"#),
            Self::Switch(_, on) => format!(r#""server":{name},"on":{on}"#),
        }
    }
    /// None: it only asks how they are.
    pub(crate) fn read(v: &Value<'_>) -> Result<Option<Self>, ()> {
        if !v["server"].exists() {
            return Ok(None);
        }
        let name = v["server"].text();
        if name.is_empty() || name.chars().count() > NAME + 1 {
            return Err(());
        }
        match (&v["on"], v["again"].yes()) {
            (Value::Bool(on), false) => Ok(Some(Self::Switch(name.into(), *on))),
            (on, true) if !on.exists() => Ok(Some(Self::Again(name.into()))),
            _ => Err(()),
        }
    }
}
/// Whether this notice only says that some of them are not there. A window that shows the list
/// does not need it.
pub fn told(notice: &str) -> bool {
    crate::subscription::told_of_servers(notice)
}
/// For a window on another computer.
pub(crate) fn encode(rows: &[Server]) -> String {
    let row = |s: &Server| {
        let tools = s
            .tools
            .map_or_else(String::new, |n| format!(r#","tools":{n}"#));
        let why = match s.why.as_str() {
            "" => String::new(),
            why => format!(r#","why":{}"#, quote(why)),
        };
        let switch = if s.switch { r#","switch":true"# } else { "" };
        let (name, state) = (quote(&s.name), s.state.word());
        format!(r#"{{"name":{name},"state":"{state}"{tools}{why}{switch}}}"#)
    };
    let rows: Vec<_> = rows.iter().take(MAX).map(row).collect();
    format!("[{}]", rows.join(","))
}
/// What another computer has told. A state that this version does not know is left out.
pub fn decode(v: &Value<'_>) -> Vec<Server> {
    let short = |v: &Value<'_>, most: usize| -> String {
        let words = crate::model::clean(v.text());
        words.chars().take(most + 1).collect()
    };
    let row = |v: &Value<'_>| {
        let name = short(&v["name"], NAME);
        let state = State::of(v["state"].text()).filter(|_| !name.is_empty())?;
        Some(Server {
            name,
            state,
            tools: v["tools"].number(),
            why: short(&v["why"], WHY),
            switch: v["switch"].yes(),
        })
    };
    v.items().iter().take(MAX).filter_map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn the_servers_of_a_chat_reach_another_computer_as_they_are() {
        let rows = [
            Server {
                name: "depo".into(),
                state: State::Ready,
                tools: Some(12),
                switch: true,
                ..Server::default()
            },
            Server {
                name: "posta “iş”".into(),
                state: State::Failed,
                why: "No such file".into(),
                ..Server::default()
            },
        ];
        let told = encode(&rows);
        assert_eq!(decode(&parse(told.as_bytes()).unwrap()), rows);
        for (state, word) in State::ALL {
            assert_eq!(State::of(word), Some(state));
        }
        let strange = br#"[{"name":"","state":"ready"},{"name":"a","state":"asleep"},{"name":"b\u0007\u001b[2J","state":"off","why":7}]"#;
        let known = decode(&parse(strange).unwrap());
        assert_eq!(known.len(), 1);
        assert!(known[0].name.starts_with('b') && !known[0].name.contains('\u{1b}'));
        let many = format!("[{}]", [r#"{"name":"a","state":"off"}"#; 90].join(","));
        assert_eq!(decode(&parse(many.as_bytes()).unwrap()).len(), MAX);
    }
    #[test]
    fn an_order_names_one_server_and_one_thing() {
        let read = |fields: &str| Order::read(&parse(format!("{{{fields}}}").as_bytes()).unwrap());
        for order in [
            Order::Again("depo".into()),
            Order::Switch("a \"b\"".into(), true),
            Order::Switch("depo".into(), false),
        ] {
            assert_eq!(read(&order.fields()), Ok(Some(order)));
        }
        assert_eq!(read(r#""op":"x""#), Ok(None));
        let long = format!(r#""server":"{}","again":true"#, "a".repeat(NAME + 2));
        for wrong in [
            r#""server":"""#,
            r#""server":"a""#,
            r#""server":"a","again":true,"on":true"#,
            r#""server":"a","on":"yes""#,
            &long,
        ] {
            assert_eq!(read(wrong), Err(()), "{wrong}");
        }
    }
}
