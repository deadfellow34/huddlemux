//! Local dev-server port detector and managed SSH `-L` port-forward tunnels.
use crate::system;
use std::process::{Child, Command, Stdio};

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
    pub host_label: String,
    pub local_port: u16,
    pub remote_port: u16,
    child: Child,
}

impl Tunnel {
    pub fn open(
        host_label: String,
        user: &str,
        host: &str,
        ssh_port: &str,
        local_port: u16,
        remote_port: u16,
    ) -> Result<Self, String> {
        if host.is_empty() || user.is_empty() || local_port < 1024 || remote_port == 0 {
            return Err("Geçersiz tünel bağlantısı veya port.".into());
        }
        let spec = format!("127.0.0.1:{local_port}:127.0.0.1:{remote_port}");
        let target = format!("{user}@{host}");
        let mut cmd = Command::new("ssh");
        system::background(&mut cmd)
            .args([
                "-N",
                "-T",
                "-o",
                "ExitOnForwardFailure=yes",
                "-o",
                "ServerAliveInterval=30",
                "-p",
                if ssh_port.is_empty() { "22" } else { ssh_port },
                "-L",
                &spec,
                &target,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let child = cmd
            .spawn()
            .map_err(|e| format!("SSH tüneli açılamadı: {e}"))?;
        Ok(Self {
            host_label,
            local_port,
            remote_port,
            child,
        })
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
}
