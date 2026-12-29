//! The MCP servers of a chat for a window on another computer. While an answer runs they come
//! with each poll; after it the window asks for them when somebody looks. A phone gets nothing
//! of it.
use super::*;
use crate::servers::{Order, encode};

/// In the hello of a host that tells of them, and the name of the question. With the name of a
/// server it is an order, and the answer is the list as it was just then.
pub const FEATURE: &str = "mcp-chat-v1";
/// Nobody gives more of them while one waits.
const ORDERS: usize = 8;

/// A field for a poll, for a window that also wants to see the steps.
pub(super) fn field(rows: &[crate::servers::Server], wanted: bool) -> String {
    match rows {
        [] => String::new(),
        _ if !wanted => String::new(),
        rows => format!(r#""servers":{},"#, encode(rows)),
    }
}
/// The assistant is gone, and its servers with it.
pub(super) fn asleep(sink: &Output) {
    if let Ok(mut s) = sink.progress.lock() {
        s.servers.clear();
        s.server_orders.clear()
    }
}
impl Slot {
    pub(in crate::remote::bridge) fn tell_servers(
        &self,
        v: &Value<'_>,
        write: bool,
    ) -> Result<String, String> {
        let order = Order::read(v).map_err(|()| super::super::BAD)?;
        let mut s = self.progress.lock().map_err(|_| STALE)?;
        if let Some(order) = order {
            if !write {
                return Err(super::super::READ_ONLY.into());
            }
            let known = s.servers.iter().any(|row| row.name == order.name());
            if !known || s.server_orders.len() >= ORDERS {
                return Err(STALE.into());
            }
            if !s.server_orders.contains(&order) {
                s.server_orders.push_back(order)
            }
        }
        Ok(format!(
            r#"{{"servers":{},"busy":{}}}"#,
            encode(&s.servers),
            !s.server_orders.is_empty()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        json::parse,
        servers::{Server, State as Is, decode},
    };

    #[test]
    fn a_window_sees_the_servers_and_orders_one_by_its_name() {
        let (slot, mut out) = ready(Provider::Claude);
        let ask = |fields: &str, write: bool| {
            let line = format!(r#"{{"op":"{FEATURE}"{fields}}}"#);
            slot.tell_servers(&parse(line.as_bytes()).unwrap(), write)
        };
        assert_eq!(ask("", true).unwrap(), r#"{"servers":[],"busy":false}"#);
        let depo = Server {
            name: "depo".into(),
            state: Is::Failed,
            why: "boom".into(),
            switch: true,
            ..Server::default()
        };
        out.event(Event::Servers(vec![depo.clone()]));
        let order = r#","server":"depo","again":true"#;
        assert!(ask(order, false).is_err(), "this computer may only read");
        assert!(ask(r#","server":"yok","again":true"#, true).is_err());
        assert!(ask(r#","server":"depo""#, true).is_err());
        for _ in 0..2 {
            let told = ask(order, true).unwrap();
            let told = parse(told.as_bytes()).unwrap();
            assert_eq!(decode(&told["servers"]), std::slice::from_ref(&depo));
            assert!(told["busy"].yes());
        }
        assert_eq!(out.take_server(), Some(Order::Again("depo".into())));
        assert_eq!(out.take_server(), None);
    }
    #[test]
    fn only_a_window_gets_them_with_a_poll() {
        let (mut slot, mut out) = ready(Provider::Claude);
        out.event(Event::Servers(vec![Server {
            name: "depo".into(),
            ..Server::default()
        }]));
        assert!(!slot.poll(0, None).unwrap().contains("depo"));
        let told = slot.poll(0, Some((0, Steps::Names))).unwrap();
        let told = parse(told.as_bytes()).unwrap();
        assert_eq!(decode(&told["servers"])[0].name, "depo");
    }
}
