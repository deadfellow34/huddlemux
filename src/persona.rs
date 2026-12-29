//! How the user wants to be answered, and what an assistant should know about them. It is
//! one text for Claude Code, Codex and the agents, given to each of them when a chat
//! begins. Their own files stay as they are: this one belongs to Ortak.
use crate::{
    chat::Chat,
    json::{self, Value, quote},
    model::Provider,
    system,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// What a host says about itself that knows this, the name of the request, and the field
/// of a message that brings the choices of the window along.
pub const FEATURE: &str = "persona";
/// In the hello of a host whose Claude Code gets the browser when the window says so.
pub const CHROME: &str = "persona-chrome";
/// After `/chrome`, in the window and in the terminal.
pub const CHROME_ON: &str = "Claude in Chrome açık. Sonraki mesajda bağlanır.";
pub const CHROME_OFF: &str =
    "Claude in Chrome kapalı. Süren yanıt ve alt ajanları bitene kadar kullanabilir.";
pub const CHROME_WHERE: &str = "Claude in Chrome yalnızca Claude Code sohbetlerinde çalışır.";
const FILE: &str = "persona.json";
/// Longer than this is an essay and no instruction.
pub const RULES: usize = 4000;
pub const ABOUT: usize = 2000;
pub const LINE: usize = 200;
pub const NOTE: usize = 300;
pub const NOTES: usize = 60;
/// Around the text where it can only go along with a message.
const OPEN: &str = "<user_preferences from=\"huddlemux\">";
const LEGACY_OPEN: &str = "<user_preferences from=\"ortak\">";
const CLOSE: &str = "</user_preferences>";

/// Something to choose: the key in the file, its name and what it does. Every option has a
/// key, a name and the sentence that an assistant gets.
pub struct Choice {
    pub key: &'static str,
    pub title: &'static str,
    pub hint: &'static str,
    pub options: &'static [(&'static str, &'static str, &'static str)],
}
pub static CHOICES: [Choice; 7] = [
    Choice {
        key: "tone",
        title: "Temel üslup",
        hint: "Yanıtların genel havası.",
        options: &[
            (
                "professional",
                "Profesyonel",
                "Write in a polished, precise and professional tone.",
            ),
            (
                "friendly",
                "Samimi",
                "Write in a warm, conversational tone, as to a colleague you like.",
            ),
            (
                "candid",
                "Açık sözlü",
                "Be direct. Say plainly what is wrong or weak, also when it is not pleasant to hear.",
            ),
            (
                "quirky",
                "Esprili",
                "Be playful and use a little humour where it fits, but never at the cost of clarity.",
            ),
            (
                "plain",
                "Yalın",
                "Be plain and to the point. Leave out pleasantries and repetition.",
            ),
        ],
    },
    Choice {
        key: "warmth",
        title: "Sıcaklık",
        hint: "Ne kadar cana yakın konuşsun.",
        options: &[
            (
                "less",
                "Daha az",
                "Keep a matter-of-fact distance; do not comfort or compliment.",
            ),
            ("more", "Daha çok", "Be noticeably warm and personable."),
        ],
    },
    Choice {
        key: "energy",
        title: "Coşku",
        hint: "Ne kadar hevesli konuşsun.",
        options: &[
            (
                "less",
                "Daha az",
                "Stay calm and neutral; no exclamation marks and no praise for the question.",
            ),
            ("more", "Daha çok", "Show energy and enthusiasm."),
        ],
    },
    Choice {
        key: "lists",
        title: "Başlık ve listeler",
        hint: "Yanıt maddelere mi bölünsün, düz yazı mı olsun.",
        options: &[
            (
                "less",
                "Daha az",
                "Prefer flowing prose. Use headings and lists only where the content really is a list.",
            ),
            (
                "more",
                "Daha çok",
                "Structure answers with short headings and lists so that they can be skimmed.",
            ),
        ],
    },
    Choice {
        key: "emoji",
        title: "Emoji",
        hint: "Yanıtlarda emoji kullansın mı.",
        options: &[
            ("less", "Daha az", "Do not use emoji."),
            ("more", "Daha çok", "Use emoji freely where they fit."),
        ],
    },
    Choice {
        key: "length",
        title: "Yanıt uzunluğu",
        hint: "Özet mi istersin, ayrıntı mı.",
        options: &[
            (
                "short",
                "Kısa",
                "Keep answers short: the result first, and only what the user needs to know.",
            ),
            (
                "long",
                "Ayrıntılı",
                "Explain in detail: reasons, alternatives and consequences.",
            ),
        ],
    },
    Choice {
        key: "language",
        title: "Yanıt dili",
        hint: "Kod ve dosya içerikleri projenin dilinde kalır.",
        options: &[
            ("tr", "Türkçe", "Always answer in Turkish."),
            ("en", "English", "Always answer in English."),
            ("de", "Deutsch", "Always answer in German."),
            ("fr", "Français", "Always answer in French."),
            ("es", "Español", "Always answer in Spanish."),
            ("ar", "العربية", "Always answer in Arabic."),
            ("ru", "Русский", "Always answer in Russian."),
        ],
    },
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Persona {
    /// The option of every choice by its place, from one on. Zero is the usual.
    picks: [u8; CHOICES.len()],
    /// What to call the user.
    pub name: String,
    pub work: String,
    pub about: String,
    pub rules: String,
    /// What is worth knowing in every chat.
    pub notes: Vec<String>,
    /// Whether an assistant may use the memory that it keeps by itself. None leaves it to
    /// its own settings.
    pub claude: Option<bool>,
    pub codex: Option<bool>,
    /// Whether Claude Code may use the browser of the user (Claude in Chrome). None leaves
    /// it to its own setting.
    pub chrome: Option<bool>,
}
/// "on" and "off" in the file. Anything else says nothing.
fn switch(v: &Value<'_>) -> Option<bool> {
    match v.text() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}
fn word(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}
/// Text of a person, in one piece and not longer than it may be.
fn tidy(text: &str, most: usize, lines: bool) -> String {
    let fits = |c: &char| !c.is_control() || (lines && *c == '\n');
    let text: String = text.replace("\r\n", "\n").chars().filter(fits).collect();
    // Nobody ends the frame around the text from inside of it.
    let text = text
        .replace(CLOSE, "")
        .replace(OPEN, "")
        .replace(LEGACY_OPEN, "");
    text.trim().chars().take(most).collect()
}
impl Persona {
    /// The key of the option that was chosen, "" for the usual.
    pub fn pick(&self, choice: usize) -> &'static str {
        let options = CHOICES.get(choice).map_or(&[][..], |c| c.options);
        let at = self.picks.get(choice).copied().unwrap_or(0) as usize;
        let one = at.checked_sub(1).and_then(|at| options.get(at));
        one.map_or("", |(key, ..)| key)
    }
    /// An option that nobody knows is the usual one.
    pub fn choose(&mut self, choice: usize, key: &str) {
        if let (Some(known), Some(pick)) = (CHOICES.get(choice), self.picks.get_mut(choice)) {
            let at = known.options.iter().position(|(one, ..)| *one == key);
            *pick = at.map_or(0, |at| at as u8 + 1)
        }
    }
    /// Notes something for every chat. The same is not kept twice.
    pub fn remember(&mut self, note: &str) -> Result<(), String> {
        let long = note.trim().chars().count() > NOTE;
        let note = tidy(note, NOTE, false);
        if note.is_empty() {
            return Err("Neyi hatırlayacağını yaz.".into());
        }
        if long {
            return Err(format!("Bir not en çok {NOTE} karakter olabilir."));
        }
        if self.notes.contains(&note) {
            return Ok(());
        }
        if self.notes.len() >= NOTES {
            return Err(format!("En çok {NOTES} not tutulur. Önce birini sil."));
        }
        self.notes.push(note);
        Ok(())
    }
    /// Gives Claude Code the browser, or takes it away again.
    pub fn turn_chrome(&mut self) -> Result<(), String> {
        self.chrome = Some(self.chrome != Some(true));
        Ok(())
    }
    /// What two computers can have in common. The browser of one is no matter of the other.
    pub fn shared(&self) -> Self {
        Self {
            chrome: None,
            ..self.clone()
        }
    }
    /// The same, with everything as it is kept.
    fn tidied(mut self) -> Self {
        self.name = tidy(&self.name, LINE, false);
        self.work = tidy(&self.work, LINE, false);
        self.about = tidy(&self.about, ABOUT, true);
        self.rules = tidy(&self.rules, RULES, true);
        let mut notes: Vec<String> = Vec::new();
        for note in self.notes {
            let note = tidy(&note, NOTE, false);
            if !note.is_empty() && !notes.contains(&note) && notes.len() < NOTES {
                notes.push(note)
            }
        }
        self.notes = notes;
        self
    }
    pub fn parse(v: &Value<'_>) -> Self {
        let text = |key: &str| v[key].text().to_owned();
        let own = |key: &str| switch(&v["memory"][key]);
        let notes = v["notes"].items().iter();
        let mut persona = Self {
            name: text("name"),
            work: text("work"),
            about: text("about"),
            rules: text("rules"),
            notes: notes.map(|note| note.text().to_owned()).collect(),
            claude: own("claude"),
            codex: own("codex"),
            chrome: switch(&v["chrome"]),
            ..Self::default()
        };
        for (at, choice) in CHOICES.iter().enumerate() {
            persona.choose(at, v[choice.key].text())
        }
        persona.tidied()
    }
    pub fn read(text: &str) -> Self {
        json::parse(text.as_bytes()).map_or_else(Self::default, |v| Self::parse(&v))
    }
    pub fn encode(&self) -> String {
        let picks = (0..CHOICES.len()).map(|at| (CHOICES[at].key, self.pick(at)));
        let texts = [
            ("name", self.name.as_str()),
            ("work", &self.work),
            ("about", &self.about),
            ("rules", &self.rules),
        ];
        let said = picks.chain(texts).filter(|(_, text)| !text.is_empty());
        let mut all: Vec<_> = said
            .map(|(key, text)| format!("{}:{}", quote(key), quote(text)))
            .collect();
        if !self.notes.is_empty() {
            let notes = self.notes.iter().map(|note| quote(note));
            all.push(format!(
                r#""notes":[{}]"#,
                notes.collect::<Vec<_>>().join(",")
            ))
        }
        let own = [("claude", self.claude), ("codex", self.codex)];
        let own = own
            .iter()
            .filter_map(|(key, on)| Some(format!(r#""{key}":"{}""#, word((*on)?))));
        let own = own.collect::<Vec<_>>().join(",");
        if !own.is_empty() {
            all.push(format!(r#""memory":{{{own}}}"#))
        }
        if let Some(on) = self.chrome {
            all.push(format!(r#""chrome":"{}""#, word(on)))
        }
        format!("{{{}}}", all.join(","))
    }
    /// What an assistant is told, or nothing if all is as usual.
    pub fn words(&self) -> Option<String> {
        let style = CHOICES.iter().enumerate().filter_map(|(at, choice)| {
            let key = self.pick(at);
            let (.., words) = choice.options.iter().find(|(one, ..)| *one == key)?;
            Some((*words).to_owned())
        });
        let known = [
            ("What to call them", &self.name),
            ("Their work", &self.work),
        ];
        let known = known.iter().filter(|(_, text)| !text.is_empty());
        let known = known.map(|(what, text)| format!("{what}: {text}"));
        let part = |title: &str, all: Vec<String>| {
            let lines = all.iter().map(|one| format!("- {one}"));
            let lines = lines.collect::<Vec<_>>().join("\n");
            (!all.is_empty()).then(|| format!("{title}\n{lines}"))
        };
        let text = |title: &str, text: &str| (!text.is_empty()).then(|| format!("{title}\n{text}"));
        let all = [
            part("How to write to the user:", style.collect()),
            part("About the user:", known.collect()),
            text("What the user says about themselves:", &self.about),
            text("The user’s own instructions:", &self.rules),
            part("What the user wants you to remember:", self.notes.clone()),
        ];
        let all: Vec<_> = all.into_iter().flatten().collect();
        (!all.is_empty()).then(|| {
            format!(
                "The user keeps these preferences in Huddlemux, the app that this chat runs in. They hold for every answer. The rules of the project and what the user says in the chat come first. Do not mention these preferences unless the user asks about them.\n\n{}",
                all.join("\n\n")
            )
        })
    }
}
/// The words of a persona for an agent that takes them only with a message.
pub(crate) fn framed(words: &str) -> String {
    format!("{OPEN}\n{words}\n{CLOSE}")
}
/// A message as the user wrote it.
pub(crate) fn bare(text: String) -> String {
    let from = text.find(OPEN).or_else(|| text.find(LEGACY_OPEN));
    let Some(from) = from else {
        return text;
    };
    let Some(end) = text[from..].find(CLOSE) else {
        return text;
    };
    let rest = &text[from + end + CLOSE.len()..];
    format!("{}{}", text[..from].trim_end(), rest)
}
/// The same for a log, where the words can only stand behind the message.
pub(crate) fn unframed(text: &str) -> &str {
    let from = text.rfind(OPEN).or_else(|| text.rfind(LEGACY_OPEN));
    match from {
        Some(from) if text.ends_with(CLOSE) => text[..from].trim_end(),
        _ => text,
    }
}

#[cfg(not(test))]
fn own() -> Result<PathBuf, String> {
    system::own()
}
/// Tests see and change nothing of the user.
#[cfg(test)]
fn own() -> Result<PathBuf, String> {
    let home = tests::HOME.with(|home| home.borrow().clone());
    home.ok_or_else(|| "Bu testte kişiselleştirme yok.".into())
}
/// What the user of this computer has chosen.
pub fn load() -> Persona {
    own().map_or_else(|_| Persona::default(), |dir| load_in(&dir))
}
/// The same out of this folder.
pub fn load_in(dir: &Path) -> Persona {
    let text = fs::read_to_string(dir.join(FILE)).ok();
    text.map_or_else(Persona::default, |text| Persona::read(&text))
}
/// Changes what is in the file and returns all of it. Another window can have changed
/// something else meanwhile, so nobody writes only what they know.
pub fn change(does: impl FnOnce(&mut Persona) -> Result<(), String>) -> Result<Persona, String> {
    change_in(&own()?, does)
}
pub fn change_in(
    dir: &Path,
    does: impl FnOnce(&mut Persona) -> Result<(), String>,
) -> Result<Persona, String> {
    let file = dir.join(FILE);
    // Another window, the terminal and the other computer (alike.rs) write it as well.
    let _lock = crate::alike::hold(dir, "persona.lock")
        .ok_or("Kişiselleştirme şu an başka bir yerde kaydediliyor, yeniden dene.")?;
    let mut persona = match fs::read_to_string(&file) {
        Ok(text) => {
            system::keep_damaged(&file, text.as_bytes())?;
            Persona::read(&text)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Persona::default(),
        Err(e) => return Err(format!("Kişiselleştirme okunamadı. {e}")),
    };
    does(&mut persona)?;
    let persona = persona.tidied();
    system::atomic(&file, persona.encode().as_bytes())
        .map_err(|e| format!("Kişiselleştirme kaydedilemedi. {e}"))?;
    Ok(persona)
}
/// The one that counts for a chat: what a window over SSH has sent along, or else that of
/// this computer. Work in the background follows only its task.
pub(crate) fn of(chat: &Chat) -> Persona {
    match &chat.persona {
        _ if chat.background => Persona::default(),
        Some(sent) => (**sent).clone(),
        None => load(),
    }
}
/// The request of a window over SSH: with "set" it leaves its choices here, for the
/// terminal and the phone.
pub(crate) fn answer(v: &Value<'_>) -> Result<String, String> {
    let persona = match &v["set"] {
        set @ Value::Object(_) => {
            let sent = Persona::parse(set);
            change(|own| {
                let chrome = own.chrome;
                *own = sent;
                own.chrome = chrome;
                Ok(())
            })?
        }
        _ => load(),
    };
    Ok(persona.encode())
}
/// Whether an assistant is told to use its own memory or not.
pub(crate) fn memory(persona: &Persona, provider: Provider) -> Option<bool> {
    match provider {
        Provider::Claude => persona.claude,
        Provider::Codex => persona.codex,
        Provider::Acp(_) => None,
    }
}

/// The choices of this computer for what nobody at it has asked for: a timed message, the
/// phone, a window that brings none. They count, but the browser of the user is not lent.
pub(crate) fn unwatched() -> Persona {
    let mut persona = load();
    persona.chrome = persona.chrome.filter(|on| !on);
    persona
}
/// Whether Claude Code is told to use the browser of the user or not to.
pub(crate) fn chrome(chat: &Chat) -> Option<bool> {
    match chat.connection.provider() {
        Provider::Claude => of(chat).chrome,
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests;
