//! The slash menu and the pickers share filtering, scrolling and key handling.
use crate::{
    catalog::{Catalog, ULTRACODE},
    chat::Chat,
    hud::count,
    model::Provider,
    paint::*,
};

pub const COMMANDS: &[(&str, &str)] = &[
    ("/model", "Model seç"),
    ("/effort", "Akıl yürütme seviyesini seç"),
    ("/context", "Bağlam boyutu · 800k · en büyük · otomatik"),
    ("/thinking", "Düşünme ve işlem ayrıntısını seç"),
    ("/options", "Özet görünümünü ayarla"),
    ("/activity", "Son yanıtın işlem özeti"),
    ("/connect", "Asistan veya API seç"),
    ("/claude", "Claude ile yeni sohbet"),
    ("/codex", "Codex ile yeni sohbet"),
    ("/resume", "Bu klasördeki konuşmalar"),
    ("/all", "Bu makinedeki tüm konuşmalar"),
    ("/ssh", "SSH kurulum sihirbazı"),
    ("/handoff", "Asistanı değiştir · Alıntıları seç"),
    ("/finding", "Görev ve paragraf numarası ile taslağa ekle"),
    ("/queue", "Mesaj sırası · Akışta Ctrl+Y"),
    ("/usage", "Kullanım ve kotalar"),
    ("/history", "Son mesajları göster"),
    ("/read", "Tam ekran geçmiş ve arama · Ctrl+O"),
    ("/new", "Aynı modelle yeni konuşma"),
    ("/status", "Oturum ayrıntıları"),
    (
        "/remember",
        "NOT · Bütün asistanlar her yeni sohbette bilsin",
    ),
    ("/chrome", "Claude’un tarayıcını kullanmasını aç veya kapat"),
    ("/hud", "Kullanım çubuklarını aç veya kapat"),
    ("/load", "ACP geçmişini yükle"),
    ("/mode", "ACP çalışma modu"),
    ("/acp", "Yerel ACP sohbeti"),
    ("/sub", "Abonelikle başla"),
    ("/api", "API ile başla · Ücretlenebilir"),
    (
        "/ask",
        "Yan soru · codex|claude [@dosya:ilk-son] soru · API",
    ),
    ("/agent", "codex veya claude · bağımsız görev"),
    (
        "/subagents",
        "Bu sohbetin alt ajanları · codex | claude | ikisi ile yapanı seç",
    ),
    ("/shells", "Asistanın arkada çalıştırdığı komutlar"),
    ("/agents", "Canlı görev paneli"),
    ("/run", "Yerel programı onayla ve çalıştır"),
    ("/stop", "Görev numarasıyla durdur"),
    ("/output", "Görev çıktısını aç"),
    ("/wait", "Görevleri bekle"),
    ("/worktree", "AD · Ayrı Git çalışma ağacı"),
    ("/git", "Durum · log · stat"),
    ("/diff", "Farkı incele · --staged · --all · --branch"),
    ("/undo", "Dosya veya blok geri al · -h N DOSYA"),
    ("/redo", "Son geri almayı yeniden uygula"),
    (
        "/review claude --turn",
        "Claude ile son turun farkını incele",
    ),
    ("/review codex --turn", "Codex ile son turun farkını incele"),
    ("/review", "Yerel kontrol · auto on · codex · claude"),
    ("/doctor", "Ayarlar ve hook’lar"),
    ("/help", "Tüm kısayollar"),
    ("/exit", "Huddlemux’tan çık"),
];
/// Whether a line is only the name of a command, which is quickly typed again. A path or what
/// stands behind `//` is a message.
pub fn bare(line: &str) -> bool {
    let name = line.trim_end().strip_prefix('/');
    name.is_some_and(|s| !s.contains(|c: char| c == '/' || c.is_whitespace()))
}
/// Whether a line is a command, also with words behind its name.
pub fn command(line: &str) -> bool {
    let name = line.split(char::is_whitespace).next();
    bare(line) || COMMANDS.iter().any(|(command, _)| Some(*command) == name)
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Commands,
    Models,
    Effort,
    Connections,
    Thinking,
    Size,
}
pub struct Entry {
    pub name: String,
    pub detail: String,
    pub value: String,
    pub active: bool,
}
pub struct Menu {
    pub kind: Kind,
    pub entries: Vec<Entry>,
}
fn level(e: &str) -> &str {
    match e {
        "auto" => "Asistanın varsayılanı",
        "none" => "Akıl yürütme kapalı",
        "minimal" => "En kısa düşünme",
        "low" => "Hızlı yanıt",
        "medium" => "Dengeli",
        "high" => "Daha ayrıntılı düşünme",
        "xhigh" => "Zor görevler",
        "max" => "En yüksek sabit seviye",
        "ultra" => "Çok yoğun akıl yürütme",
        "persistent" => "Uzun süreli akıl yürütme",
        "ultracode" => "Her seviyeyle açılır · İşi ajanlara böler, çok kota harcar",
        _ => "Model seçeneği",
    }
}
impl Menu {
    pub fn for_line(line: &str, chat: &Chat, cat: &Catalog) -> Option<Self> {
        if !line.starts_with('/')
            || line.starts_with("//")
            || line.contains('\n')
            || line.len() > 170
        {
            return None;
        }
        let (command, query) = line.split_once(' ').unwrap_or((line, ""));
        let mut entries = Vec::new();
        let mut add = |name: &str, detail: &str, value: String, active: bool| {
            entries.push(Entry {
                name: name.into(),
                detail: detail.into(),
                value,
                active,
            })
        };
        let kind = match command {
            "/model" | "/effort" | "/mode" if chat.connection.profile().is_some() => {
                let opts = match command {
                    "/model" => &cat.acp.model,
                    "/effort" => &cat.acp.effort,
                    _ => &cat.acp.mode,
                };
                if opts.items.is_empty() {
                    add(
                        "Seçenekleri yükle",
                        "Yerel bağlantı açılır",
                        command.into(),
                        false,
                    );
                }
                for (value, name) in &opts.items {
                    add(
                        name,
                        value,
                        format!("{command} {value}"),
                        *value == opts.current,
                    )
                }
                Kind::Models
            }
            "/model" => {
                let current = cat.current(chat);
                for m in cat.models(chat) {
                    let mut detail = m
                        .window
                        .map_or_else(String::new, |n| format!("{}  ", count(n)));
                    if huddlemux_core::catalog::newest(&m.id) {
                        detail.push_str("Her zaman en yenisi  ")
                    }
                    detail.push_str(&m.levels.join(" · "));
                    add(
                        &m.id,
                        &detail,
                        format!("/model {}", m.id),
                        m.id == current.id,
                    );
                }
                add("auto", "Varsayılan modele dön", "/model auto".into(), false);
                // The models of the others are one step away.
                for p in Provider::ALL {
                    if chat.connection.provider() != p {
                        let name = format!("/{}", p.bin());
                        add(&name, "Bu asistanla yeni sohbet", name.clone(), false)
                    }
                }
                Kind::Models
            }
            // The name alone shows how full the chat is.
            "/context" if line.contains(' ') => {
                for (name, detail, value, active) in crate::context_view::choices(chat, cat) {
                    add(&name, detail, value, active)
                }
                Kind::Size
            }
            "/thinking" | "/options" => {
                for (level, desc) in [
                    ("low", "Özet kapalı · Yalnızca durum ve süre"),
                    ("medium", "Kısa özet ve araç sayısı"),
                    ("high", "Geniş özet ve araç sonuçları"),
                    ("full", "Düşünceler, komutların tamamı ve çıktıları"),
                ] {
                    add(
                        level,
                        desc,
                        format!("/thinking {level}"),
                        chat.thinking.name() == level,
                    )
                }
                Kind::Thinking
            }
            "/effort" => {
                let m = cat.current(chat);
                let (now, ultra) = crate::catalog::parts(&m.default);
                for e in m.levels.iter().filter(|e| *e != ULTRACODE) {
                    add(e, level(e), format!("/effort {e}"), now == Some(e.as_str()))
                }
                add("auto", level("auto"), "/effort auto".into(), now.is_none());
                // It is no level: it is turned on and off beside the one that runs.
                if m.levels.iter().any(|e| e == ULTRACODE) {
                    let off = if ultra { " off" } else { "" };
                    let value = format!("/effort {ULTRACODE}{off}");
                    add(ULTRACODE, level(ULTRACODE), value, ultra)
                }
                Kind::Effort
            }
            "/connect" | "/sub" | "/api" | "/acp" if query.is_empty() => {
                for &c in huddlemux_core::connection::Connection::ALL {
                    if command != "/connect" && !c.command().starts_with(command) {
                        continue;
                    }
                    let detail = if c.api() {
                        if std::env::var_os(c.provider().key()).is_some_and(|v| !v.is_empty()) {
                            "API anahtarı tanımlı"
                        } else {
                            "Anahtar tanımlı değil"
                        }
                    } else {
                        c.kind()
                    };
                    add(c.label(), detail, c.command(), chat.connection == c)
                }
                Kind::Connections
            }
            _ if !line.contains(' ') => {
                for &(name, desc) in COMMANDS {
                    if name.starts_with(line) {
                        add(name, desc, name.into(), false)
                    }
                }
                Kind::Commands
            }
            _ => return None,
        };
        if !query.is_empty() {
            entries.retain(|e| e.name.contains(query.trim()))
        }
        (!entries.is_empty()).then_some(Self { kind, entries })
    }
    /// What Enter does. A value that is being typed counts as it stands, but a row that is a
    /// command of its own does what it says.
    pub fn choice(&self, row: String, typed: String, focus: bool) -> String {
        let types = self.kind != Kind::Commands && !focus && typed.contains(' ');
        if types && row.contains(' ') {
            typed
        } else {
            row
        }
    }
    pub fn initial(&self) -> usize {
        self.entries.iter().position(|e| e.active).unwrap_or(0)
    }
    pub fn lines(&self, w: usize, space: usize, at: usize) -> Vec<String> {
        let n = self.entries.len();
        let rows = space.saturating_sub(1).clamp(1, 6).min(n);
        let at = at.min(n - 1);
        let first = at.saturating_sub(rows / 2).min(n - rows);
        let title = match self.kind {
            Kind::Commands => "Komutlar",
            Kind::Models => "Model",
            Kind::Effort => "Effort",
            Kind::Thinking => "İşlem ayrıntısı",
            Kind::Connections => "Asistan",
            Kind::Size => "Bağlam boyutu",
        };
        let label = self
            .entries
            .iter()
            .map(|e| width(&e.name))
            .max()
            .unwrap_or(10)
            .min(w.saturating_sub(6).min(32));
        let mut out = vec![];
        for (i, e) in self.entries.iter().enumerate().skip(first).take(rows) {
            let prefix = if i == at { "❯" } else { " " };
            let tick = if e.active { "✓" } else { " " };
            let row = format!("{prefix} {} {tick}  {}", pad(&e.name, label), e.detail);
            if i == at {
                out.push(format!(
                    "  {}",
                    style(ACTIVE, pad(&row, w.saturating_sub(3)))
                ))
            } else {
                out.push(format!(
                    "    {} {}  {}",
                    style(if e.active { MINT } else { SKY }, pad(&e.name, label)),
                    style(MINT, tick),
                    style(DIM, &e.detail)
                ))
            }
        }
        if space > 1 {
            out.push(style(
                DIM,
                format!(
                    "  {title}  {}/{}    ↑↓ gezin   Enter seç   Tab tamamla   Esc dön",
                    at + 1,
                    n
                ),
            ))
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Provider;
    #[test]
    fn slash_filters_and_effort_depends_on_model() {
        let mut chat = Chat::new(Provider::Codex, None).unwrap();
        chat.connection = huddlemux_core::connection::Connection::OpenAI;
        let cat = Catalog::default();
        let menu = |s| Menu::for_line(s, &chat, &cat).unwrap();
        assert_eq!(menu("/mo").entries[0].value, "/model");
        assert!(menu("/").entries.len() > 10);
        assert!(!menu("/effort").entries.iter().any(|e| e.name == "max"));
        assert!(Menu::for_line("//api", &chat, &cat).is_none());
        chat.model = Some("gpt-6.3-astra".into());
        assert!(
            Menu::for_line("/effort", &chat, &cat)
                .unwrap()
                .entries
                .iter()
                .any(|e| e.name == "max")
        );
    }
    #[test]
    fn a_message_may_begin_with_the_sign_of_a_command() {
        for line in ["/", "/model", "/yok", "/agent "] {
            assert!(bare(line) && command(line), "{line}");
        }
        for line in ["/agent codex uzun görev", "/run ls -l", "/ask\nneden"] {
            assert!(!bare(line) && command(line), "{line}");
        }
        for line in [
            "",
            " /run ls",
            "//metin yaz",
            "//api",
            "/tmp/a.txt",
            "/tmp/a.txt oku",
            "/yol\noku",
        ] {
            assert!(!bare(line) && !command(line), "{line}");
        }
    }
    #[test]
    fn a_row_of_another_assistant_does_what_it_says() {
        let chat = Chat::new(Provider::Codex, None).unwrap();
        let cat = Catalog::default();
        let enter = |line: &str| {
            let menu = Menu::for_line(line, &chat, &cat).unwrap();
            let row = menu.entries[0].value.clone();
            menu.choice(row, line.into(), false)
        };
        assert_eq!(enter("/model claude"), "/claude");
        assert_eq!(enter("/model cl"), "/claude");
        // Half a name of a model counts as it was typed.
        assert_eq!(enter("/model aut"), "/model aut");
        let menu = Menu::for_line("/model aut", &chat, &cat).unwrap();
        let row = menu.entries[0].value.clone();
        assert_eq!(menu.choice(row, "/model aut".into(), true), "/model auto");
    }
    #[test]
    fn claude_code_lists_ultracode_beside_the_level() {
        let mut chat = Chat::new(Provider::Claude, None).unwrap();
        let cat = Catalog::default();
        let on = |chat: &Chat| {
            let menu = Menu::for_line("/effort", chat, &cat).unwrap();
            let ultra = menu.entries.iter().find(|e| e.name == ULTRACODE).unwrap();
            let on = menu.entries.iter().filter(|e| e.active);
            let on: Vec<_> = on.map(|e| e.name.clone()).collect();
            (on.join(" "), ultra.value.clone())
        };
        let turns = |to: &str| format!("/effort ultracode{to}");
        assert_eq!(on(&chat), ("auto".into(), turns("")));
        chat.effort = Some("high+ultracode".into());
        assert_eq!(on(&chat), ("high ultracode".into(), turns(" off")));
        assert_ne!(level(ULTRACODE), level("unknown"));
    }
}
