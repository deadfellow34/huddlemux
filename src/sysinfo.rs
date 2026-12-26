//! Lightweight host resource snapshot (CPU load, RAM usage %, free disk GB)
//! usable locally and over the SSH bridge (`"health"` op).
use crate::json::{Value, quote};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use crate::system;
use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostHealth {
    /// 1-minute load average formatted (e.g. `"1.4"`), or empty if unavailable.
    pub load: String,
    /// Approximate RAM usage percentage (0..=100), or None if unavailable.
    pub ram_pct: Option<u8>,
    /// Free disk space on the project mount in GiB, or None if unavailable.
    pub disk_free_gb: Option<u64>,
}

impl HostHealth {
    pub fn sample(dir: &Path) -> Self {
        Self {
            load: sample_load(),
            ram_pct: sample_ram_pct(),
            disk_free_gb: sample_disk_free_gb(dir),
        }
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.load.is_empty() {
            parts.push(format!("Yük {}", self.load));
        }
        if let Some(ram) = self.ram_pct {
            parts.push(format!("RAM %{ram}"));
        }
        if let Some(gb) = self.disk_free_gb {
            parts.push(format!("Disk {gb} GB boş"));
        }
        parts.join(" · ")
    }

    pub fn encode(&self) -> String {
        let ram = self.ram_pct.map_or("null".into(), |n| n.to_string());
        let disk = self.disk_free_gb.map_or("null".into(), |n| n.to_string());
        format!(
            r#"{{"load":{},"ram_pct":{ram},"disk_free_gb":{disk}}}"#,
            quote(&self.load)
        )
    }

    pub fn decode(v: &Value<'_>) -> Self {
        Self {
            load: v["load"].text().to_owned(),
            ram_pct: v["ram_pct"].number::<u64>().map(|n| n.min(100) as u8),
            disk_free_gb: v["disk_free_gb"].number::<u64>(),
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn run_small(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(program);
    system::background(&mut cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let out = cmd.output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn sample_load() -> String {
    #[cfg(target_os = "linux")]
    if let Ok(s) = std::fs::read_to_string("/proc/loadavg")
        && let Some(first) = s.split_whitespace().next()
    {
        return first.to_owned();
    }
    #[cfg(target_os = "macos")]
    if let Some(s) = run_small("sysctl", &["-n", "vm.loadavg"]) {
        // Format: "{ 1.54 1.32 1.28 }"
        if let Some(first) = s.trim().trim_matches(['{', '}']).split_whitespace().next() {
            return first.to_owned();
        }
    }
    String::new()
}

fn sample_ram_pct() -> Option<u8> {
    #[cfg(target_os = "linux")]
    {
        let s = std::fs::read_to_string("/proc/meminfo").ok()?;
        let mut total = 0u64;
        let mut avail = 0u64;
        for line in s.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total = rest.split_whitespace().next()?.parse().ok()?;
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail = rest.split_whitespace().next()?.parse().ok()?;
            }
        }
        total
            .saturating_sub(avail)
            .saturating_mul(100)
            .checked_div(total)
            .map(|n| n.min(100) as u8)
    }
    #[cfg(target_os = "macos")]
    {
        let total: u64 = run_small("sysctl", &["-n", "hw.memsize"])?
            .trim()
            .parse()
            .ok()?;
        let vm = run_small("vm_stat", &[])?;
        let page_size: u64 = vm
            .lines()
            .next()
            .and_then(|l| l.split("page size of ").nth(1))
            .and_then(|r| r.split_whitespace().next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(16384);
        let mut active = 0u64;
        let mut wired = 0u64;
        let mut compressed = 0u64;
        for line in vm.lines() {
            let val = |prefix: &str| {
                line.strip_prefix(prefix)?
                    .trim()
                    .trim_end_matches('.')
                    .parse::<u64>()
                    .ok()
            };
            if let Some(n) = val("Pages active:") {
                active = n;
            } else if let Some(n) = val("Pages wired down:") {
                wired = n;
            } else if let Some(n) = val("Pages occupied by compressor:") {
                compressed = n;
            }
        }
        let used = (active + wired + compressed).saturating_mul(page_size);
        used.saturating_mul(100)
            .checked_div(total)
            .map(|n| n.min(100) as u8)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

fn sample_disk_free_gb(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let path = dir.to_str().unwrap_or(".");
        let out = run_small("df", &["-k", path])?;
        let line = out.lines().nth(1)?;
        let cols: Vec<&str> = line.split_whitespace().collect();
        let avail_kb: u64 = cols.get(3)?.parse().ok()?;
        Some(avail_kb / (1024 * 1024))
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_samples_health() {
        let h = HostHealth {
            load: "1.25".into(),
            ram_pct: Some(58),
            disk_free_gb: Some(120),
        };
        let dec = HostHealth::decode(&crate::json::parse(h.encode().as_bytes()).unwrap());
        assert_eq!(dec, h);
        assert!(h.summary().contains("RAM %58"));
        let live = HostHealth::sample(Path::new("."));
        assert!(live.ram_pct.is_none_or(|pct| pct <= 100));
        #[cfg(unix)]
        assert!(live.disk_free_gb.is_some());
    }
}
