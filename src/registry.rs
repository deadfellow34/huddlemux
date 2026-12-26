//! Local pointers to provider-owned sessions. No transcript bodies or credentials.
use crate::{
    connection::{Profile, Source},
    json::{self, quote},
    model::{Call, Log, Provider, Tokens, safe_id, title},
    system,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
const LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Entry {
    pub profile: Profile,
    pub remote: String,
    pub dir: PathBuf,
    pub updated: i64,
    pub model: String,
    pub name: String,
    pub usage: Vec<(i64, Tokens, String)>,
}
impl Entry {
    pub fn id(&self) -> String {
        // Stable across Rust versions and CPU architectures. Real IDs are compared on merge.
        let key = self.remote.bytes().fold(0xcbf29ce484222325_u64, |n, b| {
            (n ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        format!("a{key:016x}")
    }
    pub fn log(self) -> Log {
        let mut log = Log::empty(Provider::Acp(self.profile));
        log.id = self.id();
        log.source = Source::Remote(self.remote);
        log.last = self.updated;
        log.title = self.name;
        log.cwd = self.dir;
        log.model = self.model;
        log.calls = self
            .usage
            .into_iter()
            .map(|(at, tokens, model)| Call {
                at,
                model,
                tokens,
                key: None,
            })
            .collect();
        log
    }
    fn encode(&self) -> String {
        let usage=self.usage.iter().map(|(at,t,m)|format!(r#"{{"at":{at},"model":{},"input_tokens":{},"output_tokens":{},"cached_input_tokens":{},"total_tokens":{}}}"#,quote(m),t.input,t.output,t.read,t.total)).collect::<Vec<_>>().join(",");
        format!(
            r#"{{"version":1,"profile":{},"id":{},"cwd":{},"at":{},"model":{},"name":{},"usage":[{usage}]}}"#,
            quote(self.profile.bin()),
            quote(&self.remote),
            quote(&self.dir.to_string_lossy()),
            self.updated,
            quote(&self.model),
            quote(&self.name)
        )
    }
}
pub(crate) fn path(base: &Path) -> PathBuf {
    base.join("acp-v1/registry.jsonl")
}
pub fn read(base: &Path) -> Result<Vec<Entry>, String> {
    let path = path(base);
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(Vec::new());
    }
    let err = "ACP kayıt dizini geçersiz veya çok büyük. Dosyayı denetle.";
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > LIMIT {
        return Err(err.into());
    }
    let data = fs::read(path).map_err(|e| e.to_string())?;
    let mut all = Vec::new();
    for line in data.split(|&c| c == b'\n').filter(|x| !x.is_empty()) {
        let v = json::parse(line).ok_or(err)?;
        let Provider::Acp(profile) = Provider::parse(v["profile"].text())? else {
            return Err(err.into());
        };
        if v["version"].number::<u32>() != Some(1)
            || v["id"].text().is_empty()
            || !Path::new(v["cwd"].text()).is_absolute()
        {
            return Err(err.into());
        }
        let usage = v["usage"]
            .items()
            .iter()
            .filter_map(|u| {
                Some((
                    u["at"].number()?,
                    Tokens::read(u, Provider::Codex)?,
                    title(if u["model"].exists() {
                        u["model"].text()
                    } else {
                        v["model"].text()
                    }),
                ))
            })
            .collect();
        all.push(Entry {
            profile,
            remote: v["id"].text().into(),
            dir: v["cwd"].text().into(),
            updated: v["at"].number().unwrap_or_default(),
            model: title(v["model"].text()),
            name: title(v["name"].text()),
            usage,
        })
    }
    Ok(all)
}
pub fn merge(base: &Path, entries: Vec<Entry>) -> Result<(), String> {
    let dir = base.join("acp-v1");
    system::private(&dir).map_err(|e| e.to_string())?;
    let _guard = system::lock(&dir.join(".lock"), true)?;
    let mut all = read(base)?;
    let mut ids: std::collections::HashMap<_, _> = all
        .iter()
        .enumerate()
        .map(|(i, e)| ((e.profile, e.id()), i))
        .collect();
    for mut e in entries {
        if !e.dir.is_absolute() || e.remote.is_empty() || e.remote.len() > 4096 || !safe_id(&e.id())
        {
            return Err("Geçersiz ACP oturumu.".into());
        }
        let key = (e.profile, e.id());
        if let Some(i) = ids.get(&key) {
            let old = &mut all[*i];
            if old.remote != e.remote || old.dir != e.dir {
                return Err("Oturum kimliği veya proje çakıştı.".into());
            }
            if !e.model.is_empty() {
                old.model = e.model
            }
            if !e.name.is_empty() {
                old.name = e.name
            }
            old.updated = old.updated.max(e.updated);
            old.usage.append(&mut e.usage);
        } else {
            ids.insert(key, all.len());
            all.push(e)
        }
    }
    let mut data = String::new();
    for e in all {
        data.push_str(&e.encode());
        data.push('\n');
        if data.len() as u64 > LIMIT {
            return Err("ACP kayıt sınırı aşıldı.".into());
        }
    }
    system::atomic(&path(base), data.as_bytes()).map_err(|e| e.to_string())
}

const OPTIONS_LIMIT: u64 = 512 * 1024;

fn encode_option_list(list: &crate::stream::OptionList) -> String {
    let items = list
        .items
        .iter()
        .take(128)
        .map(|(id, name)| format!("[{},{}]", quote(id), quote(name)))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"id":{},"label":{},"current":{},"method":{},"items":[{items}]}}"#,
        quote(&list.id),
        quote(&list.label),
        quote(&list.current),
        quote(&list.method)
    )
}
fn decode_option_list(v: &json::Value<'_>) -> crate::stream::OptionList {
    crate::stream::OptionList {
        id: v["id"].text().to_owned(),
        label: v["label"].text().to_owned(),
        current: v["current"].text().to_owned(),
        method: v["method"].text().to_owned(),
        items: v["items"]
            .items()
            .iter()
            .take(128)
            .filter_map(|pair| {
                let [id, name] = pair.items() else {
                    return None;
                };
                let id = id.text();
                (!id.is_empty()).then(|| (id.to_owned(), crate::model::clean(name.text())))
            })
            .collect(),
    }
}
/// Encodes ACP `Settings` (model, mode, effort) as JSON for caching and SSH `providers`.
pub fn encode_settings(s: &crate::stream::Settings) -> String {
    format!(
        r#"{{"model":{},"mode":{},"effort":{}}}"#,
        encode_option_list(&s.model),
        encode_option_list(&s.mode),
        encode_option_list(&s.effort)
    )
}
fn decode_settings(v: &json::Value<'_>) -> Option<crate::stream::Settings> {
    if !matches!(v, json::Value::Object(_)) {
        return None;
    }
    let s = crate::stream::Settings {
        model: decode_option_list(&v["model"]),
        mode: decode_option_list(&v["mode"]),
        effort: decode_option_list(&v["effort"]),
    };
    let any = !s.model.items.is_empty() || !s.mode.items.is_empty() || !s.effort.items.is_empty();
    any.then_some(s)
}
/// Reads last-known ACP options for `profile` from `<base>/acp-v1/options.json`.
pub fn load_options(base: &Path, profile: Profile) -> Option<crate::stream::Settings> {
    let path = base.join("acp-v1/options.json");
    let meta = fs::metadata(&path).ok()?;
    if meta.len() > OPTIONS_LIMIT {
        return None;
    }
    let data = fs::read(&path).ok()?;
    let v = json::parse(&data)?;
    decode_settings(&v[profile.bin()])
}
/// Persists last-known ACP options for `profile` in `<base>/acp-v1/options.json`.
pub fn save_options(
    base: &Path,
    profile: Profile,
    settings: &crate::stream::Settings,
) -> Result<(), String> {
    if settings.model.items.is_empty()
        && settings.mode.items.is_empty()
        && settings.effort.items.is_empty()
    {
        return Ok(());
    }
    let dir = base.join("acp-v1");
    system::private(&dir).map_err(|e| e.to_string())?;
    let _guard = system::lock(&dir.join(".lock"), true)?;
    let path = dir.join("options.json");
    let mut map: std::collections::BTreeMap<String, crate::stream::Settings> =
        std::collections::BTreeMap::new();
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() <= OPTIONS_LIMIT
        && let Ok(data) = fs::read(&path)
        && let Some(json::Value::Object(entries)) = json::parse(&data)
    {
        for (k, val) in entries {
            if let Some(s) = decode_settings(&val) {
                map.insert(k.into_owned(), s);
            }
        }
    }
    map.insert(profile.bin().to_owned(), settings.clone());
    let body = map
        .iter()
        .map(|(k, s)| format!("{}:{}", quote(k), encode_settings(s)))
        .collect::<Vec<_>>()
        .join(",");
    let encoded = format!("{{{body}}}");
    if encoded.len() as u64 > OPTIONS_LIMIT {
        return Err("ACP seçenek önbelleği sınırı aşıldı.".into());
    }
    system::atomic(&path, encoded.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_optional_in_the_file_and_never_lost_to_an_empty_one() {
        let base = std::env::temp_dir().join(format!("ortak-registry-{}", std::process::id()));
        let dir = std::env::temp_dir().canonicalize().unwrap();
        fs::create_dir_all(base.join("acp-v1")).unwrap();
        let cwd = quote(&dir.to_string_lossy());
        // A line of a version that knew no titles, and one of a later version.
        let old = format!(r#"{{"version":1,"profile":"agy","id":"eski","cwd":{cwd},"at":5}}"#);
        let new = format!(
            r#"{{"version":1,"profile":"agy","id":"yeni","cwd":{cwd},"at":6,"name":"Ad","later":[1]}}"#
        );
        fs::write(
            base.join("acp-v1/registry.jsonl"),
            format!("{old}\n{new}\n"),
        )
        .unwrap();
        let mut all = read(&base).unwrap();
        assert_eq!((all[0].name.as_str(), all[1].name.as_str()), ("", "Ad"));
        all[0].name = "Şema düzeni".into();
        all[1].name.clear();
        merge(&base, all).unwrap();
        let names = |base: &Path| read(base).unwrap().into_iter().map(|e| e.log().title);
        assert_eq!(names(&base).collect::<Vec<_>>(), ["Şema düzeni", "Ad"]);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn acp_options_cache_round_trips_per_profile() {
        let base = std::env::temp_dir().join(format!("ortak-acp-opts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let mut s = crate::stream::Settings::default();
        s.model.id = "model".into();
        s.model.current = "gemini-4-neon".into();
        s.model.method = "session/set_config_option".into();
        s.model.items = vec![("gemini-4-neon".into(), "Gemini Neon".into())];
        s.effort.id = "thought_level".into();
        s.effort.current = "high".into();
        s.effort.method = "session/set_config_option".into();
        s.effort.items = vec![("low".into(), "Low".into()), ("high".into(), "High".into())];
        save_options(&base, Profile::Antigravity, &s).unwrap();
        let loaded = load_options(&base, Profile::Antigravity).expect("loaded");
        assert_eq!(loaded.model.current, "gemini-4-neon");
        assert_eq!(loaded.effort.items.len(), 2);
        assert!(load_options(&base, Profile::OpenCode).is_none());
        let _ = fs::remove_dir_all(&base);
    }
}
