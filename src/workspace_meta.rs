//! Workspace & productivity metadata engines (zero extra tokens, zero new crates):
//! - #2 Custom Multi-Agent Pipeline Builder storage (`~/.huddlemux/pipelines.json`)
//! - #19 Chat Tags & Workspaces (`~/.huddlemux/tags.json`)
//! - #23 Local TTS speech synthesis (`speak` / `stop`)
//! - #24 Project Event Hooks trust registry (`~/.huddlemux/trusted-hooks.json`)
//! - #25 Password-encrypted Settings Backup & Restore (pure Rust SHA-256 CTR + HMAC, excludes secrets)
use crate::{
    digest::sha256,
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

/// Only a missing file has none. One that cannot be read or is damaged is an error.
pub fn load_pipelines() -> Result<Vec<CustomPipeline>, String> {
    load_pipelines_in(&system::own()?)
}

pub fn load_pipelines_in(base: &Path) -> Result<Vec<CustomPipeline>, String> {
    let list = |v: &Value<'_>| matches!(v["items"], Value::Array(_));
    let data = system::record(&base.join("pipelines.json"), list)?;
    let Some(v) = data.as_deref().and_then(json::parse) else {
        return Ok(Vec::new());
    };
    let all = v["items"].items().iter().filter_map(|x| {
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
    });
    Ok(all.collect())
}

/// Changes the list in its file, whatever another window has made of it, and says what stands
/// there then. A damaged file is left alone.
pub fn change_pipelines(
    change: impl FnOnce(&mut Vec<CustomPipeline>),
) -> Result<Vec<CustomPipeline>, String> {
    change_pipelines_in(&system::own()?, change)
}

pub fn change_pipelines_in(
    base: &Path,
    change: impl FnOnce(&mut Vec<CustomPipeline>),
) -> Result<Vec<CustomPipeline>, String> {
    system::private(base).map_err(|e| e.to_string())?;
    let _lock = system::hold(base, "pipelines")?;
    let old = load_pipelines_in(base)?;
    let mut all = old.clone();
    change(&mut all);
    if all != old {
        save_pipelines_in(base, &all)?
    }
    Ok(all)
}

fn save_pipelines_in(base: &Path, items: &[CustomPipeline]) -> Result<(), String> {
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
    /// Only a missing file has none. One that cannot be read or is damaged is an error.
    pub fn load() -> Result<Self, String> {
        Self::load_in(&system::own()?)
    }

    pub fn load_in(base: &Path) -> Result<Self, String> {
        let map = |v: &Value<'_>| !v.exists() || matches!(v, Value::Object(_));
        let whole = |v: &Value<'_>| map(&v["chat_tags"]) && map(&v["workspaces"]);
        let data = system::record(&base.join("tags.json"), whole)?;
        let mut s = Self::default();
        let Some(v) = data.as_deref().and_then(json::parse) else {
            return Ok(s);
        };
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
        Ok(s)
    }

    /// Changes the tags in their file, whatever another window has made of them, and says what
    /// stands there then. A damaged file is left alone.
    pub fn change(change: impl FnOnce(&mut Self)) -> Result<Self, String> {
        Self::change_in(&system::own()?, change)
    }

    pub fn change_in(base: &Path, change: impl FnOnce(&mut Self)) -> Result<Self, String> {
        system::private(base).map_err(|e| e.to_string())?;
        let _lock = system::hold(base, "tags")?;
        let old = Self::load_in(base)?;
        let mut all = old.clone();
        change(&mut all);
        if all != old {
            all.save_in(base)?
        }
        Ok(all)
    }

    fn save_in(&self, base: &Path) -> Result<(), String> {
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

    /// Puts a tag on a chat or takes it off, also when another window has done so already.
    pub fn set_tag(&mut self, chat_key: &str, tag: &str, on: bool) {
        let name = clean(tag);
        let same = |t: &String| t.eq_ignore_ascii_case(&name);
        let has = self
            .chat_tags
            .get(chat_key)
            .is_some_and(|all| all.iter().any(same));
        if has != on {
            self.toggle_tag(chat_key, tag)
        }
    }

    /// A chat that goes on under another name keeps its tags. One that has its own keeps those.
    pub fn along(&mut self, to: &str, from: &str) {
        let of = |key: &str| self.chat_tags.get(key).filter(|own| !own.is_empty());
        if let (None, Some(own)) = (of(to), of(from).cloned()) {
            self.chat_tags.insert(to.to_owned(), own);
        }
    }

    fn toggle_tag(&mut self, chat_key: &str, tag: &str) {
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

/// The text comes from an assistant, and PowerShell knows more signs than one that end a text in
/// quotes. So the script is always the same, and it reads the text from its environment.
#[cfg(any(windows, test))]
fn windows_reader(spoken: &str) -> Command {
    const SCRIPT: &str = "Add-Type -AssemblyName System.Speech; \
        (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak($env:HUDDLEMUX_SPEAK)";
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("HUDDLEMUX_SPEAK", spoken);
    c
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
            // A text that begins with a dash is no option.
            .args(["--", &spoken])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c.spawn()
            .map_err(|e| format!("Sesli okuma başlatılamadı: {e}"))?
    };
    #[cfg(windows)]
    let child = {
        let mut c = windows_reader(&spoken);
        system::background(&mut c)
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
            // A text that begins with a dash is no option.
            .args(["--", &spoken])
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
    trust_in(&base, project_key, trusted)
}
/// A list that cannot be read is left alone. Else the hooks of all other projects would stop.
fn trust_in(base: &Path, project: &str, trusted: bool) -> Result<(), String> {
    let _lock = system::hold(base, "trusted-hooks")?;
    let path = base.join("trusted-hooks.json");
    let old = system::record(&path, |v| matches!(v["trusted"], Value::Array(_)))?;
    let old = old.unwrap_or_default();
    let mut keys: Vec<String> = json::parse(&old).map_or_else(Vec::new, |v| {
        let keys = v["trusted"].items().iter().map(|key| key.text());
        let others = keys.filter(|key| !key.is_empty() && *key != project);
        others.map(str::to_owned).collect()
    });
    if trusted {
        keys.push(project.to_owned());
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
    fn what_is_read_aloud_is_never_a_part_of_the_script() {
        // PowerShell ends a text in quotes at each of these signs.
        for quote in [
            '\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}', '"', '`', '$',
        ] {
            let spoken = format!("Claude{quote}un yanıtı{quote}); Get-Date; ({quote}son");
            let c = windows_reader(&spoken);
            let script: Vec<_> = c.get_args().map(|a| a.to_string_lossy()).collect();
            let script = script.join(" ");
            assert!(
                !script.contains("Get-Date") && !script.contains("Claude"),
                "{script}"
            );
            let mut given = c.get_envs().filter_map(|(_, value)| value);
            assert!(given.any(|value| value.to_string_lossy() == spoken));
        }
    }
    #[test]
    fn trusted_projects_stay_when_their_list_cannot_be_read() {
        let base = std::env::temp_dir().join(format!("hm-trusted-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let file = base.join("trusted-hooks.json");
        trust_in(&base, "a", true).unwrap();
        trust_in(&base, "b", true).unwrap();
        trust_in(&base, "a", false).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), r#"{"trusted":["b"]}"#);
        for damaged in [r#"{"trusted":["b""#, r#"{"trusted":"b"}"#, "[]"] {
            fs::write(&file, damaged).unwrap();
            let why = trust_in(&base, "a", true).unwrap_err();
            assert!(why.contains("trusted-hooks.json"), "{why}");
            assert_eq!(fs::read_to_string(&file).unwrap(), damaged);
        }
        fs::remove_dir_all(base).unwrap();
    }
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
        let loaded = TagStore::load_in(&root).unwrap();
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
        assert_eq!(load_pipelines_in(&root).unwrap(), pipes);
        let _ = fs::remove_dir_all(&root);
    }

    fn chain(name: &str) -> CustomPipeline {
        let step = CustomStep {
            role: "Tara".into(),
            assistant: "claude".into(),
            instruction: "Bak".into(),
        };
        CustomPipeline {
            name: name.into(),
            steps: vec![step],
        }
    }

    #[test]
    fn tags_and_chains_of_two_windows_both_stay() {
        let root = std::env::temp_dir().join(format!("huddlemux-both-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // Each window knows only what was there when it has read the file.
        let first = TagStore::change_in(&root, |all| all.set_tag("c1", "Acil", true)).unwrap();
        let second = TagStore::change_in(&root, |all| all.set_tag("c2", "Bug", true)).unwrap();
        assert_eq!((first.chat_tags.len(), second.chat_tags.len()), (1, 2));
        // Both windows put the same tag on, so it is not taken off again.
        let same = TagStore::change_in(&root, |all| all.set_tag("c1", "acil", true)).unwrap();
        assert_eq!(same, second);
        let along = TagStore::change_in(&root, |all| all.along("c3", "c1")).unwrap();
        assert_eq!(along.chat_tags["c3"], ["Acil"]);
        assert_eq!(TagStore::load_in(&root), Ok(along));

        change_pipelines_in(&root, |all| all.push(chain("bir"))).unwrap();
        let both = change_pipelines_in(&root, |all| all.push(chain("iki"))).unwrap();
        assert_eq!(both, [chain("bir"), chain("iki")]);
        assert_eq!(load_pipelines_in(&root), Ok(both));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn damaged_tags_and_chains_are_never_written_over() {
        let root = std::env::temp_dir().join(format!("huddlemux-left-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let (tags, chains) = (root.join("tags.json"), root.join("pipelines.json"));
        let broken = [
            "",
            "{",
            "[]",
            r#"{"items":{},"chat_tags":[]}"#,
            r#"{"chat_tags":{"c1":["Acil"]"#,
        ];
        for text in broken {
            fs::write(&tags, text).unwrap();
            fs::write(&chains, text).unwrap();
            assert!(TagStore::load_in(&root).is_err(), "{text}");
            assert!(load_pipelines_in(&root).is_err(), "{text}");
            let tagged = TagStore::change_in(&root, |all| all.set_tag("c2", "Bug", true));
            let chained = change_pipelines_in(&root, |all| all.push(chain("bir")));
            assert!(tagged.is_err() && chained.is_err(), "{text}");
            assert_eq!(fs::read_to_string(&tags).unwrap(), text);
            assert_eq!(fs::read_to_string(&chains).unwrap(), text);
        }
        let _ = fs::remove_dir_all(&root);
    }
}
