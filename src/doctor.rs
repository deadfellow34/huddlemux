//! Inspect known configuration sources without starting a provider or evaluating hooks.
//! Resolution, plugin loading, matching and trust are always left to the provider.
use crate::{
    index::Index,
    json,
    model::{Provider, clean},
};
use std::{
    collections::HashSet,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};
mod rules;
mod shown;
pub(crate) mod toml;
pub mod tools;

fn settings(path: &Path, lines: &mut Vec<String>) {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let read = || {
        let file = fs::File::open(path).ok()?;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= LIMIT).then_some(bytes)
    };
    let data = read();
    let Some(v @ json::Value::Object(_)) = data.as_deref().and_then(json::parse) else {
        lines.push("    Okunamadı, JSON geçersiz veya dosya 2 MiB sınırını aşıyor.".into());
        return;
    };
    if v["disableAllHooks"].yes() {
        lines.push("    disableAllHooks = true".into())
    }
    if let json::Value::Object(registry) = &v["hooks"] {
        let mut events = Vec::new();
        for (event, groups) in registry {
            if event.len() > 48 || !event.bytes().all(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            let n: usize = groups
                .items()
                .iter()
                .map(|g| g["hooks"].items().len())
                .sum();
            if n > 0 {
                events.push(format!("{event} ×{n}"));
            }
        }
        events.sort();
        for group in events.chunks(3) {
            lines.push(format!("    Hook   {}", group.join("  ·  ")));
        }
    }
    if let json::Value::Object(plugins) = &v["enabledPlugins"] {
        let n = plugins.iter().filter(|(_, flag)| flag.yes()).count();
        lines.push(format!("    Etkin işaretli eklenti   {n}"));
    }
    if v["statusLine"].exists() {
        lines.push("    statusLine tanımlı".into());
    }
}

#[derive(Default)]
struct Sources {
    paths: HashSet<PathBuf>,
    lines: Vec<String>,
}
impl Sources {
    fn inspect(&mut self, base: &Path, files: &[&str]) {
        for file in files {
            let path = base.join(file);
            let Ok(real) = path.canonicalize() else {
                continue;
            };
            if !self.paths.insert(real) {
                continue;
            }
            if path.is_file() {
                self.lines
                    .push(format!("  {}", clean(&path.to_string_lossy())));
                if matches!(
                    *file,
                    "hooks.json" | "settings.json" | "settings.local.json"
                ) {
                    settings(&path, &mut self.lines)
                }
            } else if path.is_dir() {
                self.lines
                    .push(format!("  {}/", clean(&path.to_string_lossy())));
            }
        }
    }
}

pub fn report(index: &Index, cwd: &Path, filter: Option<Provider>, api: bool) -> Vec<String> {
    let mut out = vec![format!("Proje   {}", clean(&cwd.to_string_lossy()))];
    if api {
        out.push(
            "Doğrudan API · Metin sohbeti. Hook, araç, MCP veya proje talimatı yüklenmez.".into(),
        );
        for p in Provider::ALL {
            if filter.is_none_or(|q| q == p) {
                out.push(key_status(p));
            }
        }
        return out;
    }
    out.push("Yerel ayarlar · Etkin hook kontrolü asistanın kendi /hooks ekranındadır.".into());
    let mut ancestors = Vec::new();
    if cwd.is_absolute() && cwd.is_dir() {
        for dir in cwd.ancestors() {
            ancestors.push(dir);
            if dir.join(".git").exists() {
                break;
            }
        }
    } else {
        out.push("Proje dizinine ulaşılamıyor.".into())
    }
    for p in crate::connection::Connection::providers() {
        if filter.is_some_and(|q| q != p) {
            continue;
        }
        let bin = crate::system::resolve(p, cwd).map_or_else(
            |e| format!("PATH içinde bulunamadı · {e}"),
            |s| clean(&s.to_string_lossy()),
        );
        out.push(format!("{p}   ·   {bin}"));
        let root = index.home(p);
        let mut sources = Sources::default();
        match p {
            Provider::Acp(_) => continue,
            Provider::Codex => {
                sources.inspect(Path::new("/etc/codex"), &["config.toml", "hooks.json"]);
                sources.inspect(
                    root,
                    &[
                        "config.toml",
                        "hooks.json",
                        "AGENTS.md",
                        "AGENTS.override.md",
                        "agents",
                        "skills",
                    ],
                );
                if let Some(home) = crate::model::home() {
                    sources.inspect(&PathBuf::from(home).join(".agents"), &["skills"]);
                }
            }
            Provider::Claude => sources.inspect(
                root,
                &["settings.json", "CLAUDE.md", "rules", "skills", "agents"],
            ),
        }
        for base in ancestors.iter().rev() {
            match p {
                Provider::Acp(_) => continue,
                Provider::Codex => {
                    sources.inspect(base, &["AGENTS.md", "AGENTS.override.md", ".agents/skills"]);
                    sources.inspect(
                        &base.join(".codex"),
                        &["config.toml", "hooks.json", "agents", "rules"],
                    );
                }
                Provider::Claude => {
                    sources.inspect(base, &["CLAUDE.md", "CLAUDE.local.md", ".mcp.json"]);
                    sources.inspect(
                        &base.join(".claude"),
                        &[
                            "settings.json",
                            "settings.local.json",
                            "CLAUDE.md",
                            "rules",
                            "skills",
                            "agents",
                        ],
                    );
                }
            }
        }
        if sources.lines.is_empty() {
            out.push("  Bilinen konumlarda ayar dosyası bulunamadı.".into())
        }
        out.extend(sources.lines);
    }
    out.push("TOML, eklenti ve yönetilen politikaların içeriği burada çözümlenmez.".into());
    out
}

pub fn key_status(p: Provider) -> String {
    let state = if env::var_os(p.key()).is_some_and(|k| !k.is_empty()) {
        "tanımlı (sınanmadı)"
    } else {
        "tanımlı değil"
    };
    format!("{} · {} {state}", p.api_name(), p.key())
}
