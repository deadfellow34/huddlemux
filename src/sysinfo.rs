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
    /// Windows processor utilization including %, otherwise 1-minute load average formatted (e.g. `"1.4"`), or empty if unavailable.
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
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut data = Vec::new();
        let _ = tx.send(stdout.read_to_end(&mut data).map(|_| data));
    });
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if std::time::Instant::now() < limit => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return None;
            }
        }
    }
    let data = rx
        .recv_timeout(limit.saturating_duration_since(std::time::Instant::now()))
        .ok()?
        .ok()?;
    Some(String::from_utf8_lossy(&data).into_owned())
}

#[cfg(windows)]
fn sample_load() -> String {
    windows::cpu().unwrap_or_default()
}
#[cfg(not(windows))]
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

pub fn sample_ram_pct() -> Option<u8> {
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
        // Installed physical memory is constant during a session. Retry on errors.
        static TOTAL: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        let total = if let Some(total) = TOTAL.get() {
            *total
        } else {
            let bytes = run_small("sysctl", &["-n", "hw.memsize"])?
                .trim()
                .parse()
                .ok()?;
            if bytes == 0 {
                return None;
            }
            *TOTAL.get_or_init(|| bytes)
        };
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
    #[cfg(windows)]
    {
        windows::ram()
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
    #[cfg(windows)]
    {
        windows::disk(dir)
    }
}

#[cfg(windows)]
mod windows;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub label: &'static str,
    pub rss_kib: u64,
    /// Processor use relative to one logical CPU.
    pub cpu: Option<String>,
}
struct Row {
    process: Process,
    parent: u32,
}
impl Row {
    fn new(pid: u32, parent: u32, name: &str, rss_kib: u64, cpu: Option<String>) -> Self {
        let lower = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let label = match lower.split('.').next().unwrap_or("") {
            "codex" => "Codex",
            "claude" => "Claude",
            "agy" | "antigravity" => "AGY",
            "node" => "Node.js",
            "ssh" => "SSH",
            "git" => "Git",
            "huddlemux" | "ortak" => "Huddlemux",
            _ => "—",
        };
        Self {
            process: Process {
                pid,
                label,
                rss_kib,
                cpu,
            },
            parent,
        }
    }
}
fn descendants(rows: Vec<Row>, root: u32) -> Vec<Process> {
    use std::collections::{HashMap, HashSet, VecDeque};
    let mut tree = HashMap::<u32, Vec<Process>>::new();
    let mut result = Vec::new();
    for mut row in rows {
        if row.process.pid == root {
            row.process.label = "Huddlemux";
            result.push(row.process);
        } else {
            tree.entry(row.parent).or_default().push(row.process);
        }
    }
    let mut seen = HashSet::from([root]);
    let mut queue = VecDeque::from([root]);
    while let Some(id) = queue.pop_front() {
        for p in tree.remove(&id).unwrap_or_default() {
            if seen.insert(p.pid) {
                queue.push_back(p.pid);
                result.push(p);
            }
        }
    }
    result
}

pub fn processes() -> Vec<Process> {
    #[cfg(windows)]
    {
        windows::sample_processes().1
    }
    #[cfg(unix)]
    {
        let fields = "pid=,ppid=,rss=,pcpu=,comm=";
        let out = run_small("/bin/ps", &["-axo", fields]).unwrap_or_default();
        let rows = out
            .lines()
            .filter_map(|line| {
                let mut f = line.split_whitespace();
                let pid = f.next()?.parse().ok()?;
                let parent = f.next()?.parse().ok()?;
                let rss = f.next()?.parse().ok()?;
                let cpu = f.next()?.replace(',', ".");
                let name = f.collect::<Vec<_>>().join(" ");
                if parent == std::process::id() && (name == "ps" || name == "/bin/ps") {
                    return None;
                }
                Some(Row::new(pid, parent, &name, rss, Some(cpu)))
            })
            .collect();
        descendants(rows, std::process::id())
    }
}
pub fn process_report(dir: &Path) -> String {
    #[cfg(windows)]
    let (health, rows) = {
        let (load, rows) = windows::sample_processes();
        let health = HostHealth {
            load: load.unwrap_or_default(),
            ram_pct: sample_ram_pct(),
            disk_free_gb: sample_disk_free_gb(dir),
        };
        (health, rows)
    };
    #[cfg(not(windows))]
    let (health, rows) = (HostHealth::sample(dir), processes());
    let mut rows = rows;
    rows.sort_by_key(|p| std::cmp::Reverse(p.rss_kib));
    let total = rows.iter().fold(0u64, |n, p| n.saturating_add(p.rss_kib));
    let mut value = health.encode();
    value.pop();
    value.push_str(&format!(r#","total_rss_kib":{total}"#));
    value.push_str(",\"processes\":[");
    for (i, p) in rows.into_iter().take(256).enumerate() {
        if i > 0 {
            value.push(',')
        }
        value.push_str(&format!(
            r#"{{"pid":{},"label":{},"rss":{},"cpu":{}}}"#,
            p.pid,
            quote(p.label),
            p.rss_kib,
            quote(p.cpu.as_deref().unwrap_or(""))
        ));
    }
    value.push_str("]}");
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_is_scoped_to_the_requested_subtree() {
        let rows = vec![
            Row::new(4, 3, "agy.exe.123", 4, None),
            Row::new(1, 0, "/private/mine", 1, None),
            Row::new(3, 1, "/secret/codex", 3, None),
            Row::new(2, 0, "claude", 2, None),
        ];
        let ours = descendants(rows, 1);
        assert_eq!(
            ours.iter().map(|p| p.label).collect::<Vec<_>>(),
            ["Huddlemux", "Codex", "AGY"]
        );
        let raw = process_report(Path::new("."));
        let report = crate::json::parse(raw.as_bytes()).unwrap();
        assert!(
            report["processes"]
                .items()
                .iter()
                .all(|p| !p["label"].text().contains('/'))
        );
    }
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
