//! Servers of this computer that somebody may want to see. Only the usual ports of
//! developers are tried, and nothing is said to those that answer.
use super::Act;
use crate::app::{Msg, blocking};
use iced::Task;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    thread,
    time::Duration,
};

const PORTS: [u16; 14] = [
    5173, 3000, 8080, 4200, 8000, 4321, 5174, 3001, 1420, 4173, 5000, 5500, 8081, 8888,
];
/// Windows takes seconds to say that nobody listens.
const PATIENCE: Duration = Duration::from_millis(250);

fn answers(port: u16) -> bool {
    let hosts = [
        IpAddr::from(Ipv4Addr::LOCALHOST),
        Ipv6Addr::LOCALHOST.into(),
    ];
    let open = |host| TcpStream::connect_timeout(&SocketAddr::new(host, port), PATIENCE).is_ok();
    hosts.into_iter().any(open)
}
fn open(ports: &[u16]) -> Vec<u16> {
    thread::scope(|all| {
        let asked: Vec<_> = ports
            .iter()
            .map(|&port| (port, all.spawn(move || answers(port))))
            .collect();
        asked
            .into_iter()
            .filter_map(|(port, asked)| asked.join().unwrap_or(false).then_some(port))
            .collect()
    })
}
pub fn look() -> Task<Msg> {
    blocking(|| open(&PORTS), |ports| Act::Near(ports).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_server_that_listens_is_named() {
        let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = there.local_addr().unwrap().port();
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let free = gone.local_addr().unwrap().port();
        drop(gone);
        assert_eq!(open(&[free, port]), [port]);
    }
}
