//! Workspace & productivity metadata engines (zero extra tokens, zero new crates):
//! - #2 Custom Multi-Agent Pipeline Builder storage (`~/.huddlemux/pipelines.json`)
//! - #19 Chat Tags & Workspaces (`~/.huddlemux/tags.json`)
//! - #23 Local TTS speech synthesis (`speak` / `stop`)
//! - #24 Project Event Hooks trust registry (`~/.huddlemux/trusted-hooks.json`)
//! - #25 Password-encrypted Settings Backup & Restore (pure Rust SHA-256 CTR + HMAC, excludes secrets)
use crate::{
    json::{self, Value, quote},
    model::clean,
    system,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
};

// --- #2 Custom Pipelines ---

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomStep {
    pub role: String,
    pub assistant: String,
    pub instruction: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomPipeline {
    pub name: String,
    pub steps: Vec<CustomStep>,
}

pub fn load_pipelines() -> Vec<CustomPipeline> {
    let Ok(base) = system::own() else {
        return Vec::new();
    };
    load_pipelines_in(&base)
}

pub fn load_pipelines_in(base: &Path) -> Vec<CustomPipeline> {
    let Ok(data) = fs::read(base.join("pipelines.json")) else {
        return Vec::new();
    };
    let Some(v) = json::parse(&data) else {
        return Vec::new();
    };
    v["items"]
        .items()
        .iter()
        .filter_map(|x| {
            let name = clean(x["name"].text());
            let steps: Vec<CustomStep> = x["steps"]
                .items()
                .iter()
                .map(|s| CustomStep {
                    role: clean(s["role"].text()),
                    assistant: clean(s["assistant"].text()),
                    instruction: clean(s["instruction"].text()),
                })
                .filter(|s| !s.role.is_empty() && !s.assistant.is_empty())
                .collect();
            (!name.is_empty() && !steps.is_empty()).then_some(CustomPipeline { name, steps })
        })
        .collect()
}

pub fn save_pipelines(items: &[CustomPipeline]) -> Result<(), String> {
    let base = system::own()?;
    save_pipelines_in(&base, items)
}

pub fn save_pipelines_in(base: &Path, items: &[CustomPipeline]) -> Result<(), String> {
    system::private(base).map_err(|e| e.to_string())?;
    let rows = items
        .iter()
        .map(|p| {
            let steps = p
                .steps
                .iter()
                .map(|s| {
                    format!(
                        r#"{{"role":{},"assistant":{},"instruction":{}}}"#,
                        quote(&s.role),
                        quote(&s.assistant),
                        quote(&s.instruction)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(r#"{{"name":{},"steps":[{steps}]}}"#, quote(&p.name))
        })
        .collect::<Vec<_>>()
        .join(",");
    system::atomic(
        &base.join("pipelines.json"),
        format!(r#"{{"items":[{rows}]}}"#).as_bytes(),
    )
    .map_err(|e| e.to_string())
}

// --- #19 Chat Tags & Workspaces ---

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagStore {
    /// chat_key -> tag names
    pub chat_tags: HashMap<String, Vec<String>>,
    /// workspace_name -> project/host keys
    pub workspaces: HashMap<String, Vec<String>>,
}

impl TagStore {
    pub fn load() -> Self {
        let Ok(base) = system::own() else {
            return Self::default();
        };
        Self::load_in(&base)
    }

    pub fn load_in(base: &Path) -> Self {
        let Ok(data) = fs::read(base.join("tags.json")) else {
            return Self::default();
        };
        let Some(v) = json::parse(&data) else {
            return Self::default();
        };
        let mut s = Self::default();
        if let Value::Object(entries) = &v["chat_tags"] {
            for (k, val) in entries {
                let tags: Vec<String> = val
                    .items()
                    .iter()
                    .map(|x| clean(x.text()))
                    .filter(|t| !t.is_empty())
                    .take(8)
                    .collect();
                if !tags.is_empty() {
                    s.chat_tags.insert(k.to_string(), tags);
                }
            }
        }
        if let Value::Object(entries) = &v["workspaces"] {
            for (k, val) in entries {
                let members: Vec<String> = val
                    .items()
                    .iter()
                    .map(|x| clean(x.text()))
                    .filter(|t| !t.is_empty())
                    .take(32)
                    .collect();
                s.workspaces.insert(k.to_string(), members);
            }
        }
        s
    }

    pub fn save(&self) -> Result<(), String> {
        let base = system::own()?;
        self.save_in(&base)
    }

    pub fn save_in(&self, base: &Path) -> Result<(), String> {
        system::private(base).map_err(|e| e.to_string())?;
        let encode_map = |m: &HashMap<String, Vec<String>>| {
            m.iter()
                .map(|(k, vals)| {
                    let arr = vals.iter().map(|v| quote(v)).collect::<Vec<_>>().join(",");
                    format!("{}:[{arr}]", quote(k))
                })
                .collect::<Vec<_>>()
                .join(",")
        };
        let body = format!(
            r#"{{"chat_tags":{{{}}},"workspaces":{{{}}}}}"#,
            encode_map(&self.chat_tags),
            encode_map(&self.workspaces)
        );
        system::atomic(&base.join("tags.json"), body.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn toggle_tag(&mut self, chat_key: &str, tag: &str) {
        let tag = clean(tag);
        if chat_key.is_empty() || tag.is_empty() {
            return;
        }
        let list = self.chat_tags.entry(chat_key.to_owned()).or_default();
        if let Some(pos) = list.iter().position(|t| t.eq_ignore_ascii_case(&tag)) {
            list.remove(pos);
            if list.is_empty() {
                self.chat_tags.remove(chat_key);
            }
        } else if list.len() < 8 {
            list.push(tag);
        }
    }

    pub fn all_tags(&self) -> Vec<String> {
        let mut tags = vec![
            "Acil".to_owned(),
            "Bug".to_owned(),
            "Refactor".to_owned(),
            "Üretim".to_owned(),
        ];
        for list in self.chat_tags.values() {
            for t in list {
                if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    tags.push(t.clone());
                }
            }
        }
        tags
    }
}

// --- #23 Local TTS (Zero-Token Speech Output) ---

static SPEAKER: Mutex<Option<Child>> = Mutex::new(None);

/// The voice has not come to its end.
pub fn is_speaking() -> bool {
    let Ok(mut speaker) = SPEAKER.lock() else {
        return false;
    };
    let runs = |child: &mut Child| matches!(child.try_wait(), Ok(None));
    let speaks = speaker.as_mut().is_some_and(runs);
    if !speaks {
        *speaker = None
    }
    speaks
}
pub fn stop_speaking() {
    if let Ok(mut guard) = SPEAKER.lock()
        && let Some(mut child) = guard.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub fn speak(text: &str) -> Result<(), String> {
    stop_speaking();
    let spoken: String = clean(text).chars().take(1200).collect();
    if spoken.is_empty() {
        return Err("Okunacak metin yok.".into());
    }
    if cfg!(test) {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    let child = {
        let mut c = Command::new("say");
        system::background(&mut c)
            .arg(&spoken)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c.spawn()
            .map_err(|e| format!("Sesli okuma başlatılamadı: {e}"))?
    };
    #[cfg(windows)]
    let child = {
        let safe = spoken.replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Speech; \
             (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak('{safe}')"
        );
        let mut c = Command::new("powershell");
        system::background(&mut c)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c.spawn()
            .map_err(|e| format!("Sesli okuma başlatılamadı: {e}"))?
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let child = {
        let mut c = Command::new("spd-say");
        system::background(&mut c)
            .arg(&spoken)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c.spawn()
            .map_err(|e| format!("Sesli okuma (`spd-say`) başlatılamadı: {e}"))?
    };
    if let Ok(mut guard) = SPEAKER.lock() {
        *guard = Some(child);
    }
    Ok(())
}

// --- #24 Trusted Project Event Hooks ---

/// The user has allowed the hooks of some project.
pub fn any_hook_trusted() -> bool {
    let all = system::own()
        .and_then(|base| fs::read(base.join("trusted-hooks.json")).map_err(|e| e.to_string()));
    let some = |v: json::Value| !v["trusted"].items().is_empty();
    all.is_ok_and(|bytes| json::parse(&bytes).is_some_and(some))
}

pub fn is_hook_trusted(project_key: &str) -> bool {
    let Ok(base) = system::own() else {
        return false;
    };
    fs::read(base.join("trusted-hooks.json"))
        .ok()
        .is_some_and(|bytes| {
            json::parse(&bytes)
                .is_some_and(|v| v["trusted"].items().iter().any(|k| k.text() == project_key))
        })
}

pub fn set_hook_trusted(project_key: &str, trusted: bool) -> Result<(), String> {
    let base = system::own()?;
    system::private(&base).map_err(|e| e.to_string())?;
    let path = base.join("trusted-hooks.json");
    let key = project_key.to_owned();
    let mut keys: Vec<String> = fs::read(&path)
        .ok()
        .map(|d| {
            json::parse(&d)
                .map(|v| {
                    v["trusted"]
                        .items()
                        .iter()
                        .map(|x| x.text().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default();
    keys.retain(|k| k != &key);
    if trusted {
        keys.push(key);
    }
    let arr = keys.iter().map(|k| quote(k)).collect::<Vec<_>>().join(",");
    system::atomic(&path, format!(r#"{{"trusted":[{arr}]}}"#).as_bytes()).map_err(|e| e.to_string())
}

// --- #25 Password-Encrypted Settings Backup & Restore (Pure Rust SHA-256 CTR + HMAC) ---

mod bundle;
pub use bundle::{RestorePlan, preview_bundle};

/// Exports non-secret Huddlemux settings into a password-encrypted `.huddlemux-bundle` file.
pub fn export_encrypted_bundle(password: &str, dest: &Path) -> Result<usize, String> {
    let base = system::own()?;
    export_encrypted_bundle_from(&base, password, dest)
}

pub fn export_encrypted_bundle_from(
    base: &Path,
    password: &str,
    dest: &Path,
) -> Result<usize, String> {
    export_with_report(base, password, dest).map(|(n, _)| n)
}

pub fn export_bundle_report(
    password: &str,
    dest: &Path,
) -> Result<(usize, Vec<&'static str>), String> {
    export_with_report(&system::own()?, password, dest)
}

fn export_with_report(
    base: &Path,
    password: &str,
    dest: &Path,
) -> Result<(usize, Vec<&'static str>), String> {
    if password.chars().count() < 6 {
        return Err("Yedekleme parolası en az 6 karakter olmalı.".into());
    }
    let (entries, missing) = bundle::collect(base, dest)?;
    if let Ok(m) = fs::symlink_metadata(dest) {
        use std::io::Read;
        let mut prefix = [0u8; 8];
        if !m.is_file()
            || fs::File::open(dest)
                .and_then(|mut f| f.read_exact(&mut prefix))
                .is_err()
            || &prefix != b"HMUXB001"
        {
            return Err("Hedef bir Huddlemux yedeği değil. Başka bir dosya seç.".into());
        }
    }
    let count = entries.len();
    let plain = format!(r#"{{"v":1,"files":{{{}}}}}"#, entries.join(","));
    let salt = make_salt();
    let ciphertext = seal(password.as_bytes(), &salt, plain.as_bytes());
    let mut blob = Vec::with_capacity(8 + 16 + ciphertext.len());
    blob.extend_from_slice(b"HMUXB001");
    blob.extend_from_slice(&salt);
    blob.extend_from_slice(&ciphertext);
    system::atomic(dest, &blob).map_err(|e| e.to_string())?;
    Ok((count, missing))
}

/// Decrypts and restores settings from an encrypted `.huddlemux-bundle` file.
pub fn import_encrypted_bundle(password: &str, src: &Path) -> Result<usize, String> {
    let base = system::own()?;
    import_encrypted_bundle_into(&base, password, src)
}

pub fn import_encrypted_bundle_into(
    base: &Path,
    password: &str,
    src: &Path,
) -> Result<usize, String> {
    bundle::preview_in(base, password, src)?.apply()
}

pub fn default_backup_path() -> PathBuf {
    system::own()
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("huddlemux-settings.huddlemux-bundle")
}

// Pure-Rust SHA-256 + iterated KDF + CTR + HMAC-SHA256 (zero external crypto crates)
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&sha256(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Vec::with_capacity(64 + msg.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(msg);
    let inner_hash = sha256(&inner);
    let mut outer = Vec::with_capacity(96);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

fn derive_keys(password: &[u8], salt: &[u8; 16]) -> ([u8; 32], [u8; 32]) {
    let mut state = hmac_sha256(password, salt);
    for round in 0u32..4096 {
        let mut buf = [0u8; 52];
        buf[..32].copy_from_slice(&state);
        buf[32..48].copy_from_slice(salt);
        buf[48..52].copy_from_slice(&round.to_be_bytes());
        state = sha256(&buf);
    }
    let enc = hmac_sha256(&state, b"enc");
    let mac = hmac_sha256(&state, b"mac");
    (enc, mac)
}

fn xor_stream(key: &[u8; 32], salt: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (ctr, chunk) in data.chunks(32).enumerate() {
        let mut block = [0u8; 24];
        block[..16].copy_from_slice(salt);
        block[16..24].copy_from_slice(&(ctr as u64).to_be_bytes());
        let mask = hmac_sha256(key, &block);
        for (b, m) in chunk.iter().zip(mask.iter()) {
            out.push(b ^ m);
        }
    }
    out
}

fn seal(password: &[u8], salt: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    let (enc, mac_key) = derive_keys(password, salt);
    let mut ct = xor_stream(&enc, salt, plain);
    let tag = hmac_sha256(&mac_key, &ct);
    ct.extend_from_slice(&tag);
    ct
}

fn open(password: &[u8], salt: &[u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 32 {
        return None;
    }
    let (ct, tag) = data.split_at(data.len() - 32);
    let (enc, mac_key) = derive_keys(password, salt);
    let expected = hmac_sha256(&mac_key, ct);
    let mut diff = 0u8;
    for (a, b) in tag.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return None;
    }
    Some(xor_stream(&enc, salt, ct))
}

fn make_salt() -> [u8; 16] {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let h = sha256(&format!("{now}:{}", std::process::id()).into_bytes());
    let mut out = [0u8; 16];
    out.copy_from_slice(&h[..16]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_preserves_local_drafts_and_only_moves_portable_settings() {
        let root = std::env::temp_dir().join(format!("hm-portable-{}", std::process::id()));
        let src = root.join("from");
        let dst = root.join("to");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        let file = root.join("portable.huddlemux-bundle");
        fs::write(
            src.join("desktop.json"),
            r#"{"theme":2,"keys":[],"project":"private"}"#,
        )
        .unwrap();
        fs::write(
            src.join("desktop-shelf.json"),
            r#"{"prompts":[{"name":"test","text":"demo"}],"drafts":["private"]}"#,
        )
        .unwrap();
        fs::write(
            src.join("command-rules.json"),
            r#"{"allow":[],"deny":["x"]}"#,
        )
        .unwrap();
        fs::write(dst.join("desktop-shelf.json"), r#"{"drafts":["keep"]}"#).unwrap();
        assert!(export_with_report(&src, "şşş", &file).is_err());
        let alias = src.join("nested");
        fs::create_dir_all(&alias).unwrap();
        assert!(export_with_report(&src, "sifre123", &alias.join("../tags.json")).is_err());
        assert!(!src.join("tags.json").exists());
        let (n, missing) = export_with_report(&src, "sifre123", &file).unwrap();
        assert_eq!(n, 3);
        assert_eq!(missing.len(), 3);
        let unrelated = root.join("important.txt");
        fs::write(&unrelated, "untouched").unwrap();
        assert!(export_encrypted_bundle_from(&src, "sifre123", &unrelated).is_err());
        assert_eq!(fs::read_to_string(unrelated).unwrap(), "untouched");
        assert_eq!(
            import_encrypted_bundle_into(&dst, "sifre123", &file).unwrap(),
            3
        );
        let shelf = fs::read_to_string(dst.join("desktop-shelf.json")).unwrap();
        assert!(shelf.contains("keep") && shelf.contains("demo") && !shelf.contains("private"));
        let prefs = fs::read_to_string(dst.join("desktop.json")).unwrap();
        assert!(!prefs.contains("private") && prefs.contains("theme"));
        assert!(dst.join("command-rules.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn roundtrips_encrypted_bundle_and_rejects_wrong_password() {
        let root = std::env::temp_dir().join(format!("huddlemux-bak-{}", std::process::id()));
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        let bundle = root.join("test.huddlemux-bundle");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(
            src_dir.join("command-rules.json"),
            r#"{"allow":["git status"],"deny":[]}"#,
        )
        .unwrap();
        fs::write(
            src_dir.join("notify-hook.json"),
            r#"{"bot_token":"SECRET"}"#,
        )
        .unwrap();

        let n = export_encrypted_bundle_from(&src_dir, "sifre123", &bundle).unwrap();
        assert_eq!(n, 1, "secrets like notify-hook.json must NOT be exported");
        assert!(import_encrypted_bundle_into(&dst_dir, "wrongpass", &bundle).is_err());
        let restored = import_encrypted_bundle_into(&dst_dir, "sifre123", &bundle).unwrap();
        assert_eq!(restored, 1);
        assert_eq!(
            fs::read_to_string(dst_dir.join("command-rules.json")).unwrap(),
            r#"{"allow":["git status"],"deny":[]}"#
        );
        assert!(!dst_dir.join("notify-hook.json").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn toggles_tags_and_saves_pipelines() {
        let root = std::env::temp_dir().join(format!("huddlemux-meta-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut tags = TagStore::default();
        tags.toggle_tag("c1", "Acil");
        tags.toggle_tag("c1", "Bug");
        tags.save_in(&root).unwrap();
        let loaded = TagStore::load_in(&root);
        assert_eq!(loaded.chat_tags["c1"], vec!["Acil", "Bug"]);

        let pipes = (0..31)
            .map(|i| CustomPipeline {
                name: format!("Güvenlik {i}"),
                steps: vec![
                    CustomStep {
                        role: "Tara".into(),
                        assistant: "claude".into(),
                        instruction: "Güvenlik açığı ara".into(),
                    };
                    9
                ],
            })
            .collect::<Vec<_>>();
        save_pipelines_in(&root, &pipes).unwrap();
        assert_eq!(load_pipelines_in(&root), pipes);
        let _ = fs::remove_dir_all(&root);
    }
}
