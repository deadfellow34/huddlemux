//! Every keyboard shortcut once: what it does, what it is called, its keys.
//! The key handler, the tips, the menus and the settings page read this
//! table, so none of them can say something else.
use crate::{
    app::{App, Menu, Msg, Page, SettingsTab},
    composer::modes::PLAN_KEYS,
    find::Ask,
    palette::{Level, Move},
    panel::Tab,
    permit,
    platform::Prefs,
    preferences::Set,
    sidebar::act::Act,
    toast::Toast,
};
use huddlemux_core::stream::Answer;
use iced::{
    Task,
    keyboard::{Key, Modifiers, key::Named},
};

mod change;
mod own;
pub(crate) use change::{Change, Waiting};
#[cfg(feature = "visual-test")]
pub(crate) use own::Press;
pub(crate) use own::{Own, say};

/// The settings know a command by this name when it has keys of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Do {
    NewChat,
    CloseChat,
    NextChat,
    PreviousChat,
    Waiting,
    Rename,
    Search,
    Find,
    Model,
    Effort,
    Stop,
    Allow,
    CopyAnswer,
    Aside,
    /// A picture of the screen into the message.
    Snip,
    Palette,
    Sidebar,
    Details,
    Changes,
    OpenFile,
    Tasks,
    Terminal,
    Git,
    Open,
    Agents,
    Settings,
    Usage,
    Keys,
    Larger,
    Smaller,
    Regular,
    /// The small window, or the whole one again.
    Mini,
}
pub struct Shortcut {
    /// None for keys that an input reads itself; they are only listed.
    pub what: Option<Do>,
    pub title: &'static str,
    /// Names of the keys with spaces between them. "Mod" is Cmd on macOS and
    /// Ctrl elsewhere.
    pub combo: &'static str,
}
const fn does(what: Do, title: &'static str, combo: &'static str) -> Shortcut {
    Shortcut {
        what: Some(what),
        title,
        combo,
    }
}
const fn listed(title: &'static str, combo: &'static str) -> Shortcut {
    Shortcut {
        what: None,
        title,
        combo,
    }
}

pub const GROUPS: [(&str, &[Shortcut]); 3] = [
    (
        "Mesaj",
        &[
            listed("Gönder, yanıt sürerken sıraya ekle", "Enter"),
            listed("Yanıta ilet", "Mod Enter"),
            listed("Yeni satır", "Shift Enter"),
            listed("Projeden dosya veya eski sohbet ekle", "@"),
            listed("Komut seç", "/"),
            listed("Boş kutuda önceki mesajı getir", "↑"),
            does(Do::Stop, "Yanıtı durdur", "Mod ."),
            does(Do::Allow, "İsteğe bir kez izin ver", "Mod Shift Y"),
            listed("Boş kutuda sorunun seçeneğini işaretle", "1–9"),
            listed("Kapat, vazgeç veya isteği reddet", "Esc"),
            does(Do::Model, "Model seç", "Mod P"),
            does(Do::Effort, "Çaba düzeyi seç", "Mod G"),
            listed("Mesaj kutusunda plan modu", PLAN_KEYS),
            does(Do::CopyAnswer, "Son yanıtı kopyala", "Mod Shift C"),
            does(Do::Aside, "Taslağı kenara koy veya geri getir", "Mod S"),
            does(Do::Snip, "Mesaja ekran görüntüsü ekle", "Mod Shift S"),
            listed("Seçili yazıyı mesaja alıntıla", "Mod Shift E"),
            listed("Metni olduğu gibi kutuya yapıştır", "Mod Shift V"),
            listed("Farkta seçili satırlara not yaz", "N"),
        ],
    ),
    (
        "Sohbet",
        &[
            does(Do::NewChat, "Yeni sohbet", "Mod N"),
            does(Do::CloseChat, "Sohbeti kapat", "Mod W"),
            listed("Listedeki sohbete geç", "Mod 1–9"),
            does(Do::NextChat, "Sonraki açık sohbet", "Ctrl Tab"),
            does(Do::PreviousChat, "Önceki açık sohbet", "Ctrl Shift Tab"),
            does(Do::Waiting, "Bekleyen veya biten sohbete geç", "Mod D"),
            does(Do::Rename, "Yeniden adlandır", "F2"),
            does(Do::Find, "Bu sohbette ara", "Mod F"),
            listed("Önceki veya sonraki mesajına git", "Alt ↑↓"),
            listed("Boş kutuda sohbeti sayfa sayfa kaydır", "PgUp/PgDn"),
            listed("Boş kutuda sohbetin başına veya sonuna git", "Home/End"),
            does(Do::Search, "Tüm sohbetlerde ara", "Mod Shift F"),
        ],
    ),
    (
        "Pencere",
        &[
            does(Do::Palette, "Komutlar", "Mod K"),
            does(Do::Sidebar, "Sohbet listesini aç veya kapat", "Mod B"),
            does(Do::Details, "Ayrıntıları aç veya kapat", "Mod Shift B"),
            does(
                Do::Changes,
                "Değişiklikleri sohbetin yanında aç veya kapat",
                "Mod Shift D",
            ),
            does(Do::OpenFile, "Projeden dosya aç", "Mod E"),
            does(Do::Tasks, "Görevleri aç veya kapat", "Mod J"),
            does(Do::Terminal, crate::console::ORDER, "Mod Shift T"),
            does(Do::Git, "Git değişiklikleri", "Mod Shift G"),
            does(Do::Open, "Projeyi düzenleyicide aç", "Mod O"),
            does(Do::Agents, "Alt ajanlar", "Mod Shift A"),
            does(Do::Usage, "Kullanım", "Mod Shift U"),
            does(Do::Settings, "Ayarlar", "Mod ,"),
            does(Do::Keys, "Klavye kısayolları", "Mod /"),
            does(Do::Mini, crate::mini::TITLE, "Mod Shift M"),
            does(Do::Larger, "Mesaj yazısını büyüt", "Mod +"),
            does(Do::Smaller, "Mesaj yazısını küçült", "Mod -"),
            does(Do::Regular, "Mesaj yazısını sıfırla", "Mod 0"),
        ],
    ),
];
fn all() -> impl Iterator<Item = &'static Shortcut> {
    GROUPS.iter().flat_map(|(_, list)| list.iter())
}
/// The names of the keys on this platform.
pub fn caps(combo: &str) -> impl Iterator<Item = &str> {
    combo.split(' ').map(|key| match key {
        "Mod" if cfg!(target_os = "macos") => "Cmd",
        "Mod" => "Ctrl",
        "-" => "−",
        other => other,
    })
}
/// "Ctrl+Shift+F", for a tip or a sentence.
pub fn spelled(combo: &str) -> String {
    caps(combo).collect::<Vec<_>>().join("+")
}
impl Do {
    fn entry(self) -> &'static Shortcut {
        all()
            .find(|s| s.what == Some(self))
            .expect("a shortcut in the table")
    }
    pub fn title(self) -> &'static str {
        self.entry().title
    }
    /// Its keys now; the user may have changed them.
    pub fn combo(self) -> &'static str {
        own::said(self)
    }
    /// The keys it comes with.
    pub fn usual(self) -> &'static str {
        self.entry().combo
    }
    /// `words` with the keys behind them.
    pub fn hint(self, words: &str) -> String {
        format!("{words} ({})", spelled(self.combo()))
    }
}

/// The sign of a dead key that was followed by a key without a letter. Windows hands it over
/// with the text of that key: "~" with Space, "^\r" with Enter.
pub(crate) fn waited<'a>(key: &Key, text: Option<&'a str>, held: Modifiers) -> Option<&'a str> {
    let ends = matches!(key, Key::Named(Named::Space | Named::Enter | Named::Tab));
    // Ctrl and Alt together are AltGr, which may still be down.
    if !ends || held.control() != held.alt() || held.logo() {
        return None;
    }
    let sign = text?.trim_end_matches(char::is_control);
    let plain = !sign.trim().is_empty() && !sign.contains(char::is_control);
    plain.then_some(sign)
}

/// `key` is the key without modifiers, `typed` what it means with Shift.
fn hits(combo: &str, key: &Key, typed: &Key, m: Modifiers) -> bool {
    let (mut command, mut control, mut shift) = (false, false, false);
    let mut name = "";
    for part in combo.split(' ') {
        match part {
            "Mod" => command = true,
            "Ctrl" => control = true,
            "Shift" => shift = true,
            other => name = other,
        }
    }
    let small = |s: &str| s.to_lowercase();
    let is = |key: &Key, name: &str| match key.as_ref() {
        Key::Character(s) => small(s) == small(name),
        Key::Named(Named::Tab) => name == "Tab",
        Key::Named(key) => own::ROW.contains(&name) && format!("{key:?}") == name,
        _ => false,
    };
    // A sign may need Shift, and on another key in every layout.
    let sign = name.len() == 1 && name.as_bytes()[0].is_ascii_punctuation();
    let same = is(key, name) || sign && is(typed, name) || name == "+" && is(key, "=");
    let held = if cfg!(target_os = "macos") {
        command == m.command() && control == m.control()
    } else if control {
        m.control()
    } else {
        command == m.command()
    };
    same && held && (sign || shift == m.shift())
}
/// What a key press asks for.
pub fn pressed(own: &Own, key: &Key, typed: &Key, m: Modifiers) -> Option<Msg> {
    match key.as_ref() {
        Key::Named(Named::Escape) => return Some(Msg::Escape),
        Key::Named(Named::Tab) if !m.control() => return Some(Msg::NextFocus(m.shift())),
        // Windows reports AltGr as Ctrl and Alt; it types a character.
        _ if m.alt() => return None,
        _ => {}
    }
    let acts = all().filter_map(|s| s.what);
    let acts = acts.filter(|what| hits(own.combo(*what), key, typed, m));
    // One key can have two signs. The one that is typed goes first.
    if let Some(what) = acts.min_by_key(|what| !own::says(own.combo(*what), typed)) {
        return Some(Msg::Do(what));
    }
    match key.as_ref() {
        Key::Character(s)
            if m.command() && !m.shift() && !(cfg!(target_os = "macos") && m.control()) =>
        {
            match s.parse() {
                Ok(n @ 1..=9) => Some(Msg::Nth(n - 1)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The numbers beside the chats. They appear when Cmd or Ctrl is held for a
/// moment, so a quick Cmd+C does not flash them.
#[derive(Default)]
pub struct Numbers {
    press: u64,
    pub shown: bool,
}
impl Numbers {
    const AFTER: std::time::Duration = std::time::Duration::from_millis(400);
    pub fn hold(&mut self, on: bool) -> Task<Msg> {
        self.press += 1;
        self.shown = false;
        if !on {
            return Task::none();
        }
        let press = self.press;
        let wait = async { tokio::time::sleep(Self::AFTER).await };
        Task::perform(wait, move |()| Msg::Numbers(press))
    }
    pub fn show(&mut self, press: u64) {
        self.shown = press == self.press
    }
}

/// Whether a key pressed with these modifiers types a character.
pub fn types(m: Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        !m.logo() && !m.control()
    } else {
        // Windows reports AltGr as Ctrl and Alt.
        !m.logo() && m.control() == m.alt()
    }
}

impl App {
    /// Whether a shortcut acts now: a dialog in front keeps the page behind
    /// it as it is.
    pub(crate) fn heeds(&self, msg: &Msg) -> bool {
        let sheet = self.sheet();
        let t = self.current();
        // The question before a command or a copy stands over the page as well.
        let asks = t.approval.is_some() && t.pending.is_empty();
        let dialog = self.settings_open() || sheet || asks;
        let list = self.popup.is_some() || self.projects;
        // There is no chat yet that they could be about.
        if self.arriving() {
            let size = |what: &Do| matches!(what, Do::Larger | Do::Smaller | Do::Regular);
            return match msg {
                Msg::Do(what) => size(what),
                msg => matches!(msg, Msg::Escape | Msg::NextFocus(_)),
            };
        }
        match msg {
            // The page in the preview walks through its own fields.
            Msg::NextFocus(_) if self.extra.preview.typing() => false,
            Msg::Escape | Msg::NextFocus(_) => true,
            Msg::Do(Do::Stop) => !dialog && !list || self.page == Page::Remote,
            Msg::Do(Do::Settings | Do::Usage | Do::Keys) => !sheet,
            Msg::Do(Do::Larger | Do::Smaller | Do::Regular | Do::Mini) => true,
            // The same keys close the palette, or change what it lists.
            Msg::Do(Do::Palette | Do::Search) => !dialog && (!list || self.palette_open()),
            // The settings have a search of their own.
            Msg::Do(Do::Find) if self.settings_open() => !sheet,
            Msg::Do(Do::Model | Do::Effort | Do::Find) => !dialog && !list,
            _ => !dialog && !list && self.menu.is_none(),
        }
    }
    pub(crate) fn perform(&mut self, what: Do) -> Task<Msg> {
        let t = self.current();
        let msg = match what {
            Do::Mini => crate::mini::Act::Turn.into(),
            Do::NewChat => Msg::Slash("/new".into()),
            Do::CloseChat => Msg::Close(0),
            Do::NextChat => Msg::Cycle(false),
            Do::PreviousChat => Msg::Cycle(true),
            Do::Waiting => return self.go_to_call(),
            Do::Rename => Act::NameThis.into(),
            Do::Search => Move::Open(Level::Chats, String::new()).into(),
            Do::Find if self.settings_open() => crate::preferences::SoughtAct::Open.into(),
            Do::Find => Ask::Open.into(),
            Do::Model => Msg::Menu(Menu::Model),
            Do::Effort => Msg::Menu(Menu::Effort),
            Do::Palette => Move::Open(Level::All, String::new()).into(),
            Do::Stop => Msg::Cancel,
            Do::Allow => match t.pending.first() {
                // A yes means nothing to a question.
                Some(r) if r.ask.questions.is_empty() => {
                    Msg::Permit((t.id, r.turn, r.key), permit::Act::Give(Answer::Allow))
                }
                _ => return Task::none(),
            },
            Do::CopyAnswer => {
                let answers = |d: &crate::app::Doc| !d.user && d.answered();
                match t.docs.iter().rposition(answers) {
                    Some(i) => Msg::Copy(i),
                    None => return Task::none(),
                }
            }
            // Only where the message box is in view.
            Do::Snip => return self.snip(),
            Do::Aside if self.page != Page::Chat || self.tasks_whole() || self.panel_whole() => {
                return Task::none();
            }
            Do::Aside => crate::shelf::Act::Aside.into(),
            Do::Sidebar => Msg::ToggleLeft,
            Do::Details => crate::panel::Act::Toggle(Tab::Details).into(),
            Do::Changes => crate::panel::Act::Toggle(Tab::Changes).into(),
            Do::OpenFile => match self.no_reader() {
                Some(why) => Msg::Say(Toast::error(format!("{why}."))),
                None => Move::Open(Level::Files, String::new()).into(),
            },
            Do::Tasks => Msg::Tasks,
            Do::Terminal => crate::panel::Act::Show(Tab::Console).into(),
            Do::Git if self.page == Page::Git => Msg::Page(Page::Chat),
            Do::Git if t.free() => Msg::Say(Toast::error(format!("{}.", crate::free::NO_GIT))),
            Do::Git => Msg::Page(Page::Git),
            Do::Open => crate::open::Open::Project.into(),
            Do::Agents => Msg::AgentList(0),
            Do::Settings if self.page == Page::Settings => Msg::SettingsDone,
            Do::Settings => Msg::Page(Page::Settings),
            Do::Usage => Msg::Page(Page::Usage),
            Do::Keys => Msg::Preferences(SettingsTab::Keys),
            Do::Larger => Set::Font(self.prefs.font + 1).into(),
            Do::Smaller => Set::Font(self.prefs.font - 1).into(),
            Do::Regular => Set::Font(Prefs::default().font).into(),
        };
        self.update(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(key: &Key, typed: &Key, m: Modifiers) -> Option<Msg> {
        super::pressed(&Own::default(), key, typed, m)
    }
    fn char(s: &str) -> Key {
        Key::Character(s.into())
    }
    fn what(key: &str, typed: &str, m: Modifiers) -> Option<Do> {
        match pressed(&char(key), &char(typed), m) {
            Some(Msg::Do(what)) => Some(what),
            None => None,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn no_two_shortcuts_share_their_keys() {
        let mut combos: Vec<_> = all().map(|s| s.combo).collect();
        let count = combos.len();
        combos.sort_unstable();
        combos.dedup();
        assert_eq!(combos.len(), count);
        // Every entry that acts is reachable through its own keys.
        for s in all().filter(|s| s.what.is_some()) {
            let name = s.combo.rsplit(' ').next().unwrap();
            let key = match name {
                "Tab" => Key::Named(Named::Tab),
                "F2" => Key::Named(Named::F2),
                other => char(&other.to_lowercase()),
            };
            let mut m = Modifiers::default();
            if s.combo.contains("Mod") {
                m |= Modifiers::COMMAND
            }
            if s.combo.contains("Ctrl") {
                m |= Modifiers::CTRL
            }
            if s.combo.contains("Shift") {
                m |= Modifiers::SHIFT
            }
            let msg = pressed(&key, &key, m);
            assert!(
                matches!(msg, Some(Msg::Do(w)) if Some(w) == s.what),
                "{} gives {msg:?}",
                s.combo
            );
        }
    }

    #[test]
    fn letters_need_the_right_shift_and_signs_do_not() {
        let command = Modifiers::COMMAND;
        let both = command | Modifiers::SHIFT;
        assert_eq!(what("0", ")", both), None);
        #[cfg(target_os = "macos")]
        assert_eq!(what("w", "w", command | Modifiers::CTRL), None);
        assert_eq!(what("f", "f", command), Some(Do::Find));
        assert_eq!(what("f", "F", both), Some(Do::Search));
        assert_eq!(what("n", "N", both), None);
        assert_eq!(what("n", "n", Modifiers::default()), None);
        // Turkish Q types "/" with Shift+7 and "+" with Shift+4.
        assert_eq!(what("7", "/", both), Some(Do::Keys));
        assert_eq!(what("4", "+", both), Some(Do::Larger));
        // American keyboards have "+" on the key of "=".
        assert_eq!(what("=", "=", command), Some(Do::Larger));
        assert_eq!(what("=", "+", both), Some(Do::Larger));
        assert_eq!(what(",", ",", command), Some(Do::Settings));
    }

    #[test]
    fn digits_open_chats_and_altgr_types() {
        let command = Modifiers::COMMAND;
        let nth = pressed(&char("3"), &char("3"), command);
        assert!(matches!(nth, Some(Msg::Nth(2))));
        assert!(pressed(&char("3"), &char("#"), command | Modifiers::ALT).is_none());
        let altgr = Modifiers::CTRL | Modifiers::ALT;
        assert!(pressed(&char("."), &char("."), altgr).is_none());
    }

    fn press(a: &mut App, what: Do) {
        let _ = a.update(Msg::Shortcut(Box::new(Msg::Do(what))));
    }
    #[test]
    fn a_dialog_keeps_shortcuts_from_the_page_behind_it() {
        let (mut a, _) = App::new();
        let plan = huddlemux_core::jobs::Plan::new(&std::env::temp_dir(), "git status").unwrap();
        let ask = crate::work::Approval {
            title: String::new(),
            detail: plan.detail.clone(),
            action: crate::work::Action::Run(plan),
        };
        a.tab().approval = Some((1, ask));
        for what in [Do::Palette, Do::CloseChat, Do::NewChat] {
            press(&mut a, what);
            assert!(!a.palette_open() && a.tabs.len() == 1);
            assert!(a.current().approval.is_some(), "{what:?}");
        }
        let _ = a.update(Msg::Escape);
        assert!(a.current().approval.is_none());
        press(&mut a, Do::Settings);
        assert!(a.page == Page::Settings);
        let chats = a.tabs.len();
        press(&mut a, Do::NewChat);
        press(&mut a, Do::Tasks);
        assert!(a.tabs.len() == chats && !a.tasks);
        press(&mut a, Do::Keys);
        assert!(a.preferences == SettingsTab::Keys);
        let size = a.prefs.font;
        press(&mut a, Do::Larger);
        assert_eq!(a.prefs.font, size + 1);
        press(&mut a, Do::Regular);
        assert_eq!(a.prefs.font, Prefs::default().font);
        // The same key closes the settings.
        press(&mut a, Do::Settings);
        assert!(a.page == Page::Chat);
        press(&mut a, Do::Tasks);
        assert!(a.tasks);
    }

    #[test]
    fn a_new_request_is_not_answered_by_accident() {
        use crate::worker::Request;
        let (mut a, _) = App::new();
        let id = a.current().id;
        let ask = Request::new(id, 0, 4, "Bash".into(), r#"{"command":"ls"}"#.into());
        a.tab().worker = Some(crate::worker::Handle::idle().0);
        a.tab().busy = true;
        a.tab().pending.push(ask);
        press(&mut a, Do::Allow);
        assert_eq!(a.current().pending.len(), 1);
        a.tab().reply.rest();
        press(&mut a, Do::Allow);
        assert!(a.current().pending.is_empty());
    }

    #[test]
    fn stop_says_nothing_when_nothing_runs() {
        let (mut a, _) = App::new();
        a.tab().worker = Some(crate::worker::Handle::idle().0);
        press(&mut a, Do::Stop);
        assert!(a.current().notice.is_empty() && !a.current().cancelled);
    }

    #[test]
    fn the_guide_lists_every_shortcut() {
        let readme = include_str!("../../GUIDE.md");
        for s in all() {
            let combo = s.combo.replace("Mod", "Ctrl/Cmd").replace(' ', "+");
            let row = format!("| {combo} | {} |", s.title);
            assert!(readme.contains(&row), "missing: {row}");
        }
    }

    #[test]
    fn tips_name_the_keys_of_this_platform() {
        let want = if cfg!(target_os = "macos") {
            "Durdur (Cmd+.)"
        } else {
            "Durdur (Ctrl+.)"
        };
        assert_eq!(Do::Stop.hint("Durdur"), want);
        assert_eq!(spelled("Ctrl Shift Tab"), "Ctrl+Shift+Tab");
    }
}
