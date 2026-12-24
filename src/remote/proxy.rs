//! Foreground-only Serve session. We never reset, replace or persist Serve config.
use super::{PORT, endpoint};
use crate::{
    json::{self, Value},
    system,
};
use std::{
    env,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
const TS_ERROR: &str =
    "Tailscale yanıt vermedi. Uygulamanın çalıştığını, giriş yaptığını ve Serve yetkisini denetle.";
const SERVE_ERROR: &str = "Tailscale Serve açılamadı. HTTPS, MagicDNS ve Serve izinlerini denetle.";
fn find(dir: &Path) -> Result<PathBuf, String> {
    let name = format!("tailscale{}", env::consts::EXE_SUFFIX);
    let project = dir.canonicalize().map_err(|e| e.to_string())?;
    let mut paths = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .map(|p| p.join(&name))
        .collect::<Vec<_>>();
    #[cfg(unix)]
    paths.extend(
        [
            "/usr/bin/tailscale",
            "/usr/local/bin/tailscale",
            "/opt/homebrew/bin/tailscale",
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        ]
        .map(PathBuf::from),
    );
    #[cfg(windows)]
    if let Some(base) = env::var_os("ProgramFiles") {
        paths.push(PathBuf::from(base).join("Tailscale/tailscale.exe"))
    }
    paths
        .into_iter()
        .find(|p| {
            system::valid(p)
                && p.canonicalize()
                    .is_ok_and(|path| project.parent().is_none() || !path.starts_with(&project))
        })
        .ok_or_else(|| "Tailscale CLI bulunamadı. Tailscale kurup giriş yap.".into())
}
fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    system::local(&mut cmd, exe.parent().expect("absolute path"));
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}
pub(super) struct Proxy(Child);
impl Drop for Proxy {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Proxy {
    pub fn alive(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}
fn status(exe: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut cmd = command(exe);
    let help = args.contains(&"--help");
    if help {
        cmd.stderr(Stdio::piped());
    }
    let mut child = Proxy(cmd.args(args).spawn().map_err(|_| TS_ERROR)?);
    let out = child.0.stdout.take().ok_or(TS_ERROR)?;
    let err = child.0.stderr.take().map(|stream| {
        let (tx, rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut b = vec![];
            let _ = stream.take(65536).read_to_end(&mut b);
            let _ = tx.send(b);
        });
        rx
    });
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut data = Vec::new();
        if out.take(4 * 1024 * 1024).read_to_end(&mut data).is_ok() {
            let _ = tx.send(data);
        }
    });
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        if let Some(result) = child.0.try_wait().map_err(|_| TS_ERROR)? {
            if !result.success() {
                break;
            }
            let mut data = rx
                .recv_timeout(Duration::from_secs(1))
                .map_err(|_| TS_ERROR)?;
            if let Some(e) = err
                && let Ok(bytes) = e.recv_timeout(Duration::from_secs(1))
            {
                data.extend(bytes)
            }
            return Ok(data);
        }
        thread::sleep(Duration::from_millis(25))
    }
    Err(TS_ERROR.into())
}
/// Only for the explicit SSH setup action. No data written, no Serve command.
pub fn ssh_devices(dir: &Path, peers: bool) -> Result<Vec<String>, String> {
    let bytes = status(&find(dir)?, &["status", "--json"])?;
    let data = json::parse(&bytes).ok_or(TS_ERROR)?;
    if data["BackendState"].text() != "Running" {
        return Err("Tailscale oturumunu aç veya cihaz adresini elle gir.".into());
    }
    let address = |item: &Value<'_>| {
        let dns = item["DNSName"].text().trim_end_matches('.');
        if !dns.is_empty()
            && dns.len() <= 253
            && !dns.starts_with('-')
            && dns
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        {
            Some(dns.to_owned())
        } else {
            item["TailscaleIPs"].items().iter().find_map(|n| {
                n.text()
                    .parse::<std::net::IpAddr>()
                    .ok()
                    .map(|v| v.to_string())
            })
        }
    };
    let mut names = Vec::new();
    if !peers {
        names.extend(address(&data["Self"]));
    } else if let Value::Object(map) = &data["Peer"] {
        names.extend(
            map.iter()
                .filter(|(_, v)| v["Online"].yes())
                .filter_map(|(_, v)| address(v))
                .take(64),
        );
    }
    names.sort();
    names.dedup();
    Ok(names)
}
fn owner(bytes: &[u8]) -> Result<(String, String), String> {
    let s = json::parse(bytes).ok_or(TS_ERROR)?;
    let me = &s["Self"];
    if s["BackendState"].text() != "Running" || !me["Online"].yes() {
        return Err("Tailscale oturumu kapalı. Giriş yapıp yeniden dene.".into());
    }
    let uid = me["UserID"].number::<u64>().ok_or(TS_ERROR)?.to_string();
    let login = s["User"][uid.as_str()]["LoginName"].text();
    if login.is_empty()
        || !login.is_ascii()
        || login.chars().any(char::is_control)
        || !me["Tags"].items().is_empty()
    {
        return Err("Etiketsiz, kişisel bir Tailscale hesabı gerekli.".into());
    }
    let host = me["DNSName"]
        .text()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let addr = format!("https://{host}:{PORT}");
    endpoint(&addr)?;
    Ok((addr, login.into()))
}
fn occupied(config: &Value<'_>) -> bool {
    used(config, PORT)
}
fn used(config: &Value<'_>, number: u16) -> bool {
    let port = number.to_string();
    if config["TCP"][&port[..]].exists() {
        return true;
    }
    for key in ["AllowFunnel", "Web"] {
        if let Value::Object(map) = &config[key]
            && map.iter().any(|(k, _)| k.ends_with(&format!(":{number}")))
        {
            return true;
        }
    }
    matches!(&config["Foreground"],Value::Object(m) if m.iter().any(|(_,c)|used(c,number)))
}
pub(super) fn open(dir: &Path, local: u16) -> Result<(Proxy, String, String), String> {
    let exe = find(dir)?;
    let (url, login) = owner(&status(&exe, &["status", "--json"])?)?;
    let bytes = status(&exe, &["serve", "status", "--json"])?;
    let config = json::parse(&bytes).ok_or(SERVE_ERROR)?;
    if !matches!(config, Value::Object(_) | Value::Null) || occupied(&config) {
        return Err("8743 için mevcut Tailscale ayarı korunuyor. Paylaşım açılmadı.".into());
    }
    spawn(exe, PORT, local, url, login)
}

#[derive(Clone)]
pub struct Plan {
    pub url: String,
    pub login: String,
    pub local: u16,
    pub(super) listener: std::sync::Arc<std::net::TcpListener>,
    pub(super) dir: PathBuf,
    exe: PathBuf,
    port: u16,
}
fn compatible(c: &Value<'_>) -> bool {
    match c {
        Value::Null => true,
        Value::Object(o) => o.iter().all(|(k, v)| match &**k {
            "TCP" | "Web" | "AllowFunnel" => matches!(v, Value::Object(_) | Value::Null),
            "Foreground" => {
                matches!(v, Value::Null)
                    || matches!(v,Value::Object(o) if o.iter().all(|(_,v)|compatible(v)))
            }
            _ => false,
        }),
        _ => false,
    }
}
pub fn prepare(dir: PathBuf) -> Result<Plan, String> {
    let exe = find(&dir)?;
    let (url, login) = owner(&status(&exe, &["status", "--json"])?)?;
    let help = status(&exe, &["serve", "--help"])?;
    if !String::from_utf8_lossy(&help).contains("--https") {
        return Err("Bu Tailscale sürümünde HTTPS Serve doğrulanamadı.".into());
    }
    let bytes = status(&exe, &["serve", "status", "--json"])?;
    let cfg = json::parse(&bytes)
        .filter(compatible)
        .ok_or("Bilinmeyen Serve yapılandırması. Önce Tailscale ayarlarını denetle.")?;
    let port = (PORT..=PORT + 8)
        .find(|&p| !used(&cfg, p))
        .ok_or("Port kullanımda. Mevcut Serve ayarları korundu.")?;
    let url = format!("{}:{port}", url.rsplit_once(':').unwrap().0);
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
        .map_err(|_| "Yerel dinleyici hazırlanamadı.")?;
    let local = listener.local_addr().map_err(|_| TS_ERROR)?.port();
    Ok(Plan {
        url,
        login,
        exe,
        dir,
        local,
        port,
        listener: listener.into(),
    })
}
fn matches_target(c: &Value<'_>, host: &str, target: &str) -> bool {
    c["Web"][host]["Handlers"]["/"]["Proxy"]
        .text()
        .trim_end_matches('/')
        == target
        || matches!(&c["Foreground"], Value::Object(m) if m.iter().any(|(_,v)|matches_target(v,host,target)))
}
fn funnel(c: &Value<'_>, host: &str) -> bool {
    c["AllowFunnel"][host].yes()
        || matches!(&c["Foreground"],Value::Object(m) if m.iter().any(|(_,v)|funnel(v,host)))
}
impl Plan {
    pub(super) fn verify(&self, active: bool) -> bool {
        let Ok(b) = status(&self.exe, &["serve", "status", "--json"]) else {
            return false;
        };
        let Some(c) = json::parse(&b).filter(compatible) else {
            return false;
        };
        let host = &self.url[8..];
        let own = matches_target(&c, host, &format!("http://127.0.0.1:{}", self.local));
        if active {
            own && !funnel(&c, host)
        } else {
            !own
        }
    }
    pub(super) fn launch(&self) -> Result<Proxy, String> {
        if self.exe != find(&self.dir)? {
            return Err(TS_ERROR.into());
        }
        let (addr, user) = owner(&status(&self.exe, &["status", "--json"])?)?;
        let b = status(&self.exe, &["serve", "status", "--json"])?;
        if user != self.login
            || self.url.rsplit_once(':').unwrap().0 != addr.rsplit_once(':').unwrap().0
            || !json::parse(&b)
                .filter(compatible)
                .is_some_and(|v| !used(&v, self.port))
        {
            return Err("Hesap, adres veya port değişti. Yeniden denetle.".into());
        }
        let (child, _, _) = spawn(
            self.exe.clone(),
            self.port,
            self.local,
            self.url.clone(),
            self.login.clone(),
        )?;
        if !self.verify(true) {
            return Err("Serve HTTPS hedefi doğrulanamadı. Paylaşım kapatıldı.".into());
        }
        Ok(child)
    }
}
fn spawn(
    exe: PathBuf,
    port: u16,
    local: u16,
    url: String,
    login: String,
) -> Result<(Proxy, String, String), String> {
    let mut child = Proxy(
        command(&exe)
            .arg("serve")
            .arg(format!("--https={port}"))
            .arg(format!("http://127.0.0.1:{local}"))
            .spawn()
            .map_err(|_| SERVE_ERROR)?,
    );
    let mut out = child.0.stdout.take().ok_or(SERVE_ERROR)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let expected = url.clone();
    thread::spawn(move || {
        let mut text = Vec::new();
        let mut buf = [0u8; 1024];
        while let Ok(n) = out.read(&mut buf) {
            if n == 0 {
                break;
            }
            if text.len() < 32 * 1024 {
                text.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&text).contains(&expected) {
                    let _ = tx.try_send(());
                }
            }
        }
    });
    if rx.recv_timeout(Duration::from_secs(10)).is_err() || !child.alive() {
        return Err(SERVE_ERROR.into());
    }
    Ok((child, url, login))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_foreground_target_no_funnel_and_refuse_unknown_config() {
        let cfg=json::parse(br#"{"Foreground":{"x":{"TCP":{"8743":{}},"Web":{"pc:8743":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:123"}}}}}}}"#).unwrap();
        assert!(compatible(&cfg) && used(&cfg, 8743) && !used(&cfg, 8744));
        assert!(matches_target(&cfg, "pc:8743", "http://127.0.0.1:123"));
        assert!(!matches_target(&cfg, "pc:8743", "http://127.0.0.1:12"));
        assert!(!compatible(&json::parse(br#"{"Unknown":true}"#).unwrap()));
        assert!(funnel(
            &json::parse(br#"{"AllowFunnel":{"pc:8743":true}}"#).unwrap(),
            "pc:8743"
        ));
    }
    #[test]
    fn checks_owner_and_nested_serve_conflicts() {
        let s=br#"{"BackendState":"Running","Self":{"Online":true,"DNSName":"pc.team.ts.net.","UserID":9},"User":{"9":{"LoginName":"me@team.org"}}}"#;
        assert_eq!(
            owner(s).unwrap(),
            ("https://pc.team.ts.net:8743".into(), "me@team.org".into())
        );
        assert!(owner(br#"{"BackendState":"Running","Self":{"Online":true}}"#).is_err());
        assert!(occupied(
            &json::parse(br#"{"Foreground":{"ab":{"TCP":{"8743":{}}}}}"#).unwrap()
        ));
        assert!(occupied(
            &json::parse(br#"{"AllowFunnel":{"pc.team.ts.net:8743":true}}"#).unwrap()
        ));
        assert!(!occupied(&json::parse(br#"{"TCP":{"443":{}}}"#).unwrap()));
    }
}
