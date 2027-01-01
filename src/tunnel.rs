//! Local dev-server port detector and managed SSH `-L` port-forward tunnels.
use crate::system;
use std::{
    io::{BufRead, BufReader},
    net::{SocketAddr, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Scans text (assistant output or command logs) for local dev-server ports
/// (`localhost:<port>`, `127.0.0.1:<port>`, `0.0.0.0:<port>`, `[::]:<port>`).
pub fn extract_ports(text: &str) -> Vec<u16> {
    let mut found = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || "\"'`<>(){}".contains(c)) {
        let rest = raw
            .strip_prefix("http://")
            .or_else(|| raw.strip_prefix("https://"))
            .unwrap_or(raw);
        let after_host = ["localhost:", "127.0.0.1:", "0.0.0.0:", "[::1]:", "[::]:"]
            .iter()
            .find_map(|h| rest.strip_prefix(h));
        let Some(after) = after_host else { continue };
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(port) = digits.parse::<u16>()
            && (1024..=65535).contains(&port)
            && !found.contains(&port)
        {
            found.push(port);
        }
    }
    found
}

/// One active `ssh -N -L 127.0.0.1:<local>:127.0.0.1:<remote>` background tunnel.
pub struct Tunnel {
    /// The computer that it leads to.
    pub of: String,
    pub host_label: String,
    pub local_port: u16,
    pub remote_port: u16,
    child: Child,
    #[cfg(windows)]
    _tree: crate::process_tree::Tree,
}

/// How long the other computer may take for the login.
const LOGIN: Duration = Duration::from_secs(20);
/// What OpenSSH said last. Somebody has to read it: a full pipe would stop the tunnel.
type Said = Arc<Mutex<String>>;

fn listens(child: &mut Child) -> Said {
    let said = Said::default();
    if let Some(stream) = child.stderr.take() {
        let keeps = said.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
                let line = crate::model::clean(&String::from_utf8_lossy(&line));
                if let (false, Ok(mut said)) = (line.is_empty(), keeps.lock()) {
                    *said = line.chars().take(300).collect()
                }
            }
        });
    }
    said
}

impl Tunnel {
    /// Blocks until something answers on the local port. `cmd` is OpenSSH with everything that
    /// belongs to this tunnel.
    pub fn open(
        of: String,
        host_label: String,
        mut cmd: Command,
        local_port: u16,
        remote_port: u16,
    ) -> Result<Self, String> {
        if local_port < 1024 || remote_port == 0 {
            return Err("Geçersiz tünel bağlantısı veya port.".into());
        }
        let here = SocketAddr::from(([127, 0, 0, 1], local_port));
        // Whoever is on this port already would answer in place of the other computer. Windows
        // gives the port away a second time when the first one listens for all addresses.
        let answers = TcpStream::connect_timeout(&here, Duration::from_millis(200)).is_ok();
        if answers || TcpListener::bind(here).is_err() {
            return Err(format!(
                "Bu bilgisayarda {local_port} portu kullanılıyor. Başka bir yerel port seç."
            ));
        }
        system::background(&mut cmd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("SSH tüneli açılamadı: {e}"))?;
        #[cfg(windows)]
        let Some(tree) = crate::process_tree::Tree::tunnel(&child) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(
                "Windows tüneli uygulamayla birlikte kapatamadığı için bağlantı açılmadı.".into(),
            );
        };
        let said = listens(&mut child);
        // Dropping it ends the login.
        let mut tunnel = Self {
            of,
            host_label,
            local_port,
            remote_port,
            child,
            #[cfg(windows)]
            _tree: tree,
        };
        let begun = Instant::now();
        while tunnel.alive() {
            if TcpStream::connect_timeout(&here, Duration::from_millis(200)).is_ok() {
                return Ok(tunnel);
            }
            if begun.elapsed() > LOGIN {
                return Err("SSH tüneli açılamadı: karşı bilgisayar yanıt vermedi.".into());
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        // Its last words may still be on their way.
        std::thread::sleep(Duration::from_millis(100));
        let why = said.lock().map(|said| said.clone()).unwrap_or_default();
        Err(format!("SSH tüneli açılamadı: {why}"))
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.local_port)
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_unique_dev_server_ports() {
        let log = "Vite ready at http://localhost:5173/ and http://127.0.0.1:3000 and http://[::]:8080 (also http://0.0.0.0:5173, ignore :80 and rust::2000)";
        assert_eq!(extract_ports(log), vec![5173, 3000, 8080]);
    }

    #[cfg(unix)]
    #[test]
    fn a_tunnel_is_open_only_when_its_port_answers() {
        let shell = |line: &str| {
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", line]);
            cmd
        };
        let open =
            |line: &str, port| Tunnel::open("a@b:22".into(), "Ofis".into(), shell(line), port, 80);
        let free = || {
            let port = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            port.local_addr().unwrap().port()
        };
        let why = open("echo 'Permission denied' >&2; exit 255", free())
            .err()
            .unwrap();
        assert!(why.contains("Permission denied"), "{why}");
        let used = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = used.local_addr().unwrap().port();
        assert!(
            open("sleep 5", port)
                .err()
                .unwrap()
                .contains("kullanılıyor")
        );
        // One that listens for all addresses is found as well.
        let all = TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = all.local_addr().unwrap().port();
        assert!(open("sleep 5", port).is_err());
        // The login takes a moment, and then somebody listens.
        let port = free();
        let far = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let far = TcpListener::bind(("127.0.0.1", port)).unwrap();
            far.accept().unwrap()
        });
        let mut tunnel = open("sleep 5", port).unwrap();
        assert!(tunnel.alive() && far.join().is_ok());
        tunnel.stop();
        assert!(!tunnel.alive());
    }
}
