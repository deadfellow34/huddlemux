//! Lines that begin with "/": what Huddlemux does itself, what the assistant
//! does, and what is only text.
use super::menu::{Choice, Sign, under};
use crate::{
    app::{App, Msg, Tab},
    preferences::DEPTH,
    seek::plain,
    suite::DialogKind,
    view::short_name,
    worker::Command,
};
use huddlemux_core::{connection::Connection, jobs::SHELL_SIGN, stream::CommandInfo};

/// A command with its name, its title and its drawing. A blank at the end of
/// the name asks for more words.
type Local = (&'static str, &'static str, &'static str);
/// Not in every chat: some assistants have a command of their own with this name.
const PLAN: &str = "/plan";
/// Not called the same in every chat.
const MODE: &str = "/mode";
/// Only Claude Code has it.
const CHROME: &str = "/chrome";
const LOCAL: &[Local] = &[
    ("/new", "Yeni sohbet", "write"),
    ("/model", "Model seç", "bolt"),
    ("/effort", "Çaba düzeyi", "think"),
    (MODE, "İzinler", "shield"),
    (PLAN, "Plan modunu aç veya kapat", "list"),
    ("/connect", "Asistan seç", "swap"),
    ("/thinking", DEPTH, "eye"),
    ("/read", "Bu sohbette ara", "search"),
    ("/history", "Tüm sohbetlerde ara", "chat"),
    ("/prompts", "Kayıtlı istemler", "quote"),
    ("/queue", "Mesaj sırası", "queue"),
    ("/diff", "Dosya farkları", "diff"),
    ("/git", "Git paneli", "branch"),
    ("/review", "Değişiklikleri incele", "eye"),
    ("/undo ", "Bir bloğu geri al", "undo"),
    ("/redo", "Geri alınanı yeniden uygula", "refresh"),
    ("/agents", "Görevler", "tasks"),
    ("/agent codex ", "Codex’e bağımsız görev ver", "agent"),
    ("/agent claude ", "Claude’a bağımsız görev ver", "agent"),
    (
        "/run ",
        "Yerel komut çalıştır, kabuk için ! ile başla",
        "shell",
    ),
    ("/worktree ", "Projenin ayrı bir kopyasını aç", "git"),
    ("/ask", "Yan soru sor", "ask"),
    ("/subagents", "Bu sohbetin alt ajanları", "agent"),
    ("/activity", "Bu turun işlemleri", "list"),
    ("/status", "Bağlam ve kota ayrıntıları", "info"),
    ("/hud", "Kota göstergelerini aç veya kapat", "pulse"),
    ("/remember ", "Bunu her sohbette hatırla", "person"),
    (
        CHROME,
        "Claude’un tarayıcını kullanmasını aç veya kapat",
        "globe",
    ),
    ("/usage", "Kullanım", "bars"),
    ("/remote", "Uzak erişim", "phone"),
    ("/doctor", "Bağlantıları denetle", "link"),
    ("/options", "Ayarlar", "settings"),
    ("/acp agy", "Antigravity ile yeni sohbet", "arc"),
    ("/acp opencode", "OpenCode ile yeni sohbet", "frame"),
    ("/acp copilot", "Copilot ile yeni sohbet", "goggles"),
    ("/load", "Asistandaki geçmişi yükle", "pull"),
    ("/resources", DialogKind::Resources.title(), "server"),
    ("/timeline", DialogKind::Timeline.title(), "clock"),
    ("/ghost", DialogKind::Ghost.title(), "branch"),
    ("/continuity", DialogKind::Continuity.title(), "server"),
    ("/xray", DialogKind::Xray.title(), "eye"),
    ("/release", DialogKind::Release.title(), "branch"),
    ("/map", DialogKind::Map.title(), "branch"),
    ("/conflicts", DialogKind::Conflicts.title(), "branch"),
    ("/inbox", DialogKind::Inbox.title(), "bell"),
    ("/historypoints", DialogKind::History.title(), "clock"),
    ("/tools", DialogKind::Hub.title(), "tools"),
    ("/team", "Ekip sohbetini aç", "person"),
    ("/sandbox", DialogKind::Intel.title(), "branch"),
    ("/rules", DialogKind::Rules.title(), "list"),
    ("/intel", DialogKind::Rules.title(), "list"),
    ("/fixes", DialogKind::Fixes.title(), "check"),
    ("/packages", DialogKind::Packages.title(), "shield"),
    ("/bench", DialogKind::Bench.title(), "pulse"),
    ("/standup", DialogKind::Standup.title(), "list"),
    ("/clipboard", DialogKind::Clipboard.title(), "copy"),
    ("/split", "Yan sohbeti göster", "aside"),
    ("/term", "Terminali aç", "shell"),
    ("/verify", DialogKind::Verify.title(), "check"),
    ("/checkpoints", DialogKind::Checkpoints.title(), "undo"),
    ("/api ", "API ile yeni sohbet", "link"),
    ("/sub ", "Abonelikle yeni sohbet", "person"),
    ("/acp ", "ACP ile yeni sohbet", "agent"),
    ("/resume", "Geçmişteki sohbeti sürdür", "chat"),
    ("/settings", "Ayarları aç", "settings"),
    ("/agent ", "Bağımsız görev başlat", "agent"),
    ("/output ", "Görev çıktısını göster", "list"),
    ("/stop ", "Görevi durdur", "tasks"),
    ("/wait ", "Görevin bitmesini bekle", "clock"),
    ("/pipeline", DialogKind::Pipeline.title(), "swap"),
    ("/sprint", DialogKind::Sprint.title(), "list"),
    ("/issues", "GitHub sorunları", "branch"),
    ("/prs", "GitHub çekme istekleri", "branch"),
    ("/ports", DialogKind::Tunnels.title(), "server"),
    ("/profile", DialogKind::Profile.title(), "person"),
    ("/mcp", DialogKind::Mcp.title(), "server"),
    ("/voice", "Sesli dikte", "mic"),
    ("/notify", DialogKind::Webhook.title(), "bell"),
    ("/decisions", DialogKind::Decisions.title(), "list"),
    ("/ci", "CI çalıştırmaları", "check"),
    ("/logs", DialogKind::Logs.title(), "list"),
    ("/hunks", "Değişiklikleri Git sayfasında göster", "diff"),
    ("/secrets", DialogKind::Secrets.title(), "shield"),
    ("/context", DialogKind::Context.title(), "eye"),
    ("/files", "Proje dosyalarını göster", "folder"),
    ("/fleet", DialogKind::Fleet.title(), "server"),
    ("/services", DialogKind::Services.title(), "server"),
    ("/db", DialogKind::Db.title(), "server"),
    ("/prune", DialogKind::Prune.title(), "branch"),
    ("/tags", DialogKind::Tags.title(), "branch"),
    ("/backup", DialogKind::Backup.title(), "pull"),
    ("/failover", "Yedek asistana geç", "swap"),
    ("/speak", "Yanıtı sesli oku", "mic"),
    ("/guide", DialogKind::Guide.title(), "info"),
    ("/health", "Sürüm ve bağlantı", "pulse"),
    ("/layout", "Pencere düzeni", "columns"),
    ("/recovery", "Yarım kalanlar", "undo"),
    ("/whatsnew", "Yenilikler", "bell"),
    ("/simple", "Sade arayüz", "eye"),
    ("/expert", "Uzman arayüzü", "tools"),
];

/// Offered before anything is typed. The others come with the first letter or a word of their
/// title, and all tools stand in the tools centre.
const EVERYDAY: [&str; 21] = [
    "/new",
    "/model",
    "/effort",
    MODE,
    PLAN,
    "/connect",
    "/read",
    "/history",
    "/prompts",
    "/queue",
    "/diff",
    "/git",
    "/review",
    "/undo ",
    "/agents",
    "/run ",
    "/ask",
    "/remember ",
    "/status",
    "/options",
    "/tools",
];
/// They open what another command opens, so they only answer to their own name.
const TWICE: [&str; 2] = ["/settings", "/intel"];

fn first(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or_default()
}
/// Whether Huddlemux does this itself. `plans`: the chat has the plan mode of Huddlemux.
fn ours(line: &str, plans: bool) -> bool {
    let word = first(line);
    let known = LOCAL.iter().any(|(name, ..)| first(name) == word);
    known && (plans || word != PLAN)
}
/// One line that begins with "!" runs in a shell. Two of them are only loud words.
pub(crate) fn shell(text: &str) -> Option<&str> {
    let line = text.trim().strip_prefix(SHELL_SIGN)?;
    let first = line.chars().next()?;
    let runs = first != SHELL_SIGN && !first.is_whitespace() && !line.contains('\n');
    runs.then_some(line)
}
/// A saved prompt cannot be called so.
pub(crate) fn taken(name: &str) -> bool {
    ours(&format!("/{name}"), true)
}
/// A message as the assistant gets it. A second "/" at its start only kept it
/// from being a command of ours.
pub(crate) fn spoken(text: String) -> String {
    let line = text.trim();
    match line.strip_prefix('/') {
        Some(rest) if rest.starts_with('/') => rest.to_owned(),
        Some(_) => line.to_owned(),
        None => text,
    }
}
/// The everyday commands for the "/" alone. Then those whose name begins with what was typed,
/// and after them those with a word in their title that does.
pub(super) fn local(typed: &str) -> Vec<Choice> {
    let all = typed.len() > 1;
    let word = plain(typed.trim_start_matches('/'));
    let row = |(name, title, sign): &Local| {
        Choice::new(name.trim_end(), Msg::Slash((*name).into()))
            .note(*title)
            .sign(Sign::Icon(sign))
    };
    let named = |(name, ..): &&Local| name.starts_with(typed) && (all || EVERYDAY.contains(name));
    let titled =
        |(_, title, _): &&Local| starts(title, &word) || starts(&crate::lang::say(title), &word);
    let first = LOCAL.iter().filter(named);
    let more = LOCAL
        .iter()
        .filter(|e| !named(e) && !TWICE.contains(&e.0) && titled(e));
    first.chain(more).map(row).collect()
}
/// The same for the commands of an assistant. Only what stands before the
/// first blank is its name; the words after it belong to the command.
fn theirs(typed: &str, commands: &[CommandInfo], hidden: impl Fn(&str) -> bool) -> Vec<Choice> {
    if typed.contains(char::is_whitespace) {
        return Vec::new();
    }
    let word = plain(typed.trim_start_matches('/'));
    let row = |info: &CommandInfo| {
        let name = info.name.trim_start_matches('/');
        // One of ours has the same name: the second slash passes it on.
        let mark = if hidden(name) { "//" } else { "/" };
        let text = format!("{mark}{name} ");
        Choice::new(format!("/{name}"), Msg::Slash(text))
            .note(info.description.lines().next().unwrap_or_default())
            .hint(&info.hint)
            .sign(Sign::Icon("command"))
    };
    let named = |c: &&CommandInfo| plain(c.name.trim_start_matches('/')).starts_with(&word);
    let told = |c: &&CommandInfo| starts(&c.name, &word) || starts(&c.description, &word);
    let first = commands.iter().filter(named);
    let more = commands.iter().filter(|c| !named(c) && told(c));
    first.chain(more).map(row).collect()
}
/// One of the words of a text begins with this. One letter says too little.
fn starts(text: &str, word: &str) -> bool {
    let text = plain(text);
    let mut words = text.split(|c: char| !c.is_alphanumeric());
    word.len() > 1 && words.any(|w| w.starts_with(word))
}

/// What becomes of a line that begins with "/".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Ours,
    /// For the assistant, as it stands.
    Message,
    Unknown,
}

impl App {
    pub(crate) fn judge(&self, text: &str) -> Line {
        let line = text.trim_start();
        let name = first(line).trim_start_matches('/');
        let known = |c: &CommandInfo| c.name.trim_start_matches('/') == name;
        if shell(text).is_some() {
            return Line::Ours;
        }
        if !line.starts_with('/') || line.starts_with("//") {
            Line::Message
        } else if ours(line, self.current().plans()) || self.prompt(name).is_some() {
            Line::Ours
        } else if huddlemux_core::queue::path_message(line)
            || self.their_commands().iter().any(known)
        {
            Line::Message
        } else {
            Line::Unknown
        }
    }
    /// An assistant only runs a command at the very beginning of a message. So quotes cannot
    /// stand before it.
    pub(crate) fn goes_alone(&self, order: &Command) -> bool {
        let Command::Send(message) = order else {
            return false;
        };
        let name = first(message.text.trim_start());
        if huddlemux_core::queue::path_message(name) {
            return false;
        }
        let name = name.strip_prefix('/').filter(|name| !name.starts_with('/'));
        let known = self.their_commands();
        // Until the assistant has told its commands every such name may be one.
        let has = |name| known.iter().any(|c| c.name.trim_start_matches('/') == name);
        name.is_some_and(|name| known.is_empty() || has(name))
    }
    /// The same for what stands in the message box.
    pub(crate) fn drafted(&self) -> Line {
        let draft = &self.current().draft;
        let mut lines = draft.lines().map(|l| l.text);
        let line = lines.find(|text| !text.trim().is_empty());
        // A command for the shell is all of the message.
        let line = line.filter(|text| shell(text).is_none() || lines.next().is_none());
        line.map_or(Line::Message, |text| self.judge(&text))
    }
    /// The whole text is one command that needs nothing more.
    pub(super) fn whole(&self, typed: &str) -> bool {
        let typed = typed.trim_end();
        let theirs = |c: &CommandInfo| typed.strip_prefix('/') == Some(&c.name);
        LOCAL.iter().any(|(name, ..)| name.trim_end() == typed)
            || self.their_commands().iter().any(theirs)
            || crate::size::complete(typed)
    }
    /// The commands the assistant of this chat reported. Until it has, those
    /// it reported in another chat stand in.
    pub(crate) fn their_commands(&self) -> &[CommandInfo] {
        let t = self.current();
        let space = |u: &Tab| u.ssh.as_ref().map(|s| s.space.clone());
        let here = space(t);
        let same = |u: &&Tab| u.chat.connection == t.chat.connection && space(u) == here;
        let others = self.tabs.iter().rev().filter(same).map(|u| &u.commands);
        let mut lists = std::iter::once(&t.commands).chain(others);
        lists.find(|c| !c.is_empty()).map_or(&[], Vec::as_slice)
    }
    pub(super) fn commands(&self, typed: &str) -> Vec<Choice> {
        if let Some(words) = typed.strip_prefix("/context ") {
            return self.size_rows(words);
        }
        let t = self.current();
        let plans = t.plans();
        let mut rows = local(typed);
        let loads = t.chat.connection.profile().is_some();
        rows.retain(|row| plans || row.title != PLAN);
        rows.retain(|row| loads || row.title != "/load");
        let claude = t.chat.connection == Connection::Claude;
        rows.retain(|row| claude || row.title != CHROME);
        if let Some(mode) = rows.iter_mut().find(|row| row.title == MODE) {
            mode.note = t.mode_name().into()
        }
        let hidden = |name: &str| ours(&format!("/{name}"), plans) || self.prompt(name).is_some();
        let theirs = theirs(typed, self.their_commands(), hidden);
        let saved = self.prompt_rows(typed);
        if saved.is_empty() && theirs.is_empty() {
            return rows;
        }
        let name = match t.chat.connection {
            Connection::Codex => "Codex komutları ve becerileri".into(),
            conn => format!("{} komutları", short_name(conn)),
        };
        // What the user has saved comes first.
        let mut all = under("Kayıtlı istemler", saved);
        all.extend(under("Huddlemux", rows));
        all.extend(under(name, theirs));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor;

    fn titles(rows: &[Choice]) -> Vec<&str> {
        rows.iter().map(|r| r.title.as_str()).collect()
    }
    fn info(name: &str, description: &str) -> CommandInfo {
        CommandInfo {
            name: name.into(),
            description: description.into(),
            hint: String::new(),
        }
    }

    #[test]
    fn the_slash_alone_offers_only_what_is_used_every_day() {
        let rows = local("/");
        let offered = titles(&rows);
        assert_eq!(offered.len(), EVERYDAY.len());
        assert!(
            EVERYDAY
                .iter()
                .all(|name| offered.contains(&name.trim_end()))
        );
        assert!(LOCAL.len() > 3 * EVERYDAY.len());
    }

    #[test]
    fn a_tool_is_found_by_its_name_and_by_its_title() {
        for (name, ..) in LOCAL {
            let name = name.trim_end();
            assert!(titles(&local(name)).contains(&name), "{name}");
            assert!(ours(name, true), "{name}");
        }
        assert!(titles(&local("/zincir")).contains(&"/pipeline"));
        assert!(titles(&local("/kar")).contains(&"/ghost"));
    }

    #[test]
    fn two_commands_for_one_page_are_not_offered_together() {
        let rows = local("/ayarlar");
        let offered = titles(&rows);
        assert!(offered.contains(&"/options") && !offered.contains(&"/settings"));
        assert_eq!(titles(&local("/settings")), ["/settings"]);
        assert!(!titles(&local("/deneme")).contains(&"/intel"));
    }

    #[test]
    fn commands_are_found_by_name_and_by_turkish_title() {
        assert_eq!(
            titles(&local("/mod")),
            ["/model", "/mode", "/plan"],
            "by name, then by title, and not twice"
        );
        assert_eq!(titles(&local("/çaba")), ["/effort"]);
        assert_eq!(titles(&local("/caba")), ["/effort"]);
        assert!(titles(&local("/geri")).contains(&"/undo"));
        // One letter is only the start of a name.
        assert!(local("/n").iter().all(|r| r.title.starts_with("/n")));
        assert!(local("/agent codex düzelt").is_empty());
        assert!(local("/yok").is_empty());
    }

    #[test]
    fn commands_of_the_assistant_stand_under_its_name() {
        let (mut a, _) = App::new();
        // Only an ACP assistant keeps chats that have to be fetched.
        let turn = a.current().turn;
        let _ = a.slash("/load");
        assert!(a.commands("/load").is_empty() && a.current().turn == turn);
        assert!(!a.current().busy && !a.current().error.is_empty());
        a.tab().error.clear();
        assert!(a.commands("/").iter().all(|r| r.head.is_empty()));
        a.tab().commands = vec![
            info("compact", "Özetle ve yer aç"),
            info("review", "Review a pull request"),
        ];
        let rows = a.commands("/");
        let head = |r: &&Choice| !r.head.is_empty();
        let heads: Vec<_> = rows.iter().filter(head).map(|r| r.head.as_str()).collect();
        assert_eq!(heads, ["Huddlemux", "Codex komutları ve becerileri"]);
        // Its text is only written; Enter sends it.
        let text = |name: &str| {
            let row = rows.iter().rfind(|r| r.title == name).unwrap();
            match &row.msg {
                Msg::Slash(text) => text.clone(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(text("/compact"), "/compact ");
        assert_eq!(text("/review"), "//review ", "ours has the same name");
        assert_eq!(titles(&a.commands("/yer")), ["/run", "/compact"]);
        assert!(a.commands("/compact kısa tut").is_empty());
    }

    #[test]
    fn the_browser_is_offered_in_a_chat_with_claude_code_alone() {
        let (mut a, _) = App::new();
        for (conn, offered) in [(Connection::Claude, true), (Connection::Codex, false)] {
            a.tab().chat.connection = conn;
            assert_eq!(titles(&a.commands("/chr")).contains(&CHROME), offered);
        }
    }

    #[test]
    fn a_new_chat_offers_what_the_assistant_told_in_another() {
        let (mut a, _) = App::new();
        a.tab().chat.id = Some("bir".into());
        a.tab().commands = vec![info("compact", "")];
        let same = a.current().chat.connection;
        let _ = a.update(Msg::New(same));
        assert!(a.current().commands.is_empty());
        assert_eq!(a.their_commands().len(), 1);
        let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
        assert!(a.their_commands().is_empty());
    }

    #[test]
    fn a_line_is_ours_the_assistants_or_text() {
        let (mut a, _) = App::new();
        a.tab().commands = vec![info("compact", ""), info("model", "")];
        let of = |line: &str| a.judge(line);
        assert_eq!(of("/model"), Line::Ours);
        assert_eq!(of("/agent codex düzelt"), Line::Ours);
        assert_eq!(of("/compact"), Line::Message);
        assert_eq!(of("//compact"), Line::Message);
        assert_eq!(of("/Users/ali/not.md dosyasını oku"), Line::Message);
        assert_eq!(of("/etc nerede"), Line::Unknown);
        assert_eq!(of("/yok"), Line::Unknown);
        assert_eq!(of("Merhaba"), Line::Message);
        assert_eq!(spoken("//compact ".into()), "/compact");
        assert_eq!(spoken("/compact ".into()), "/compact");
        assert_eq!(spoken(" Merhaba ".into()), " Merhaba ");
    }

    #[test]
    fn suite_shortcuts_reach_the_expected_page_through_send() {
        for (cmd, page) in [
            ("/standup", DialogKind::Standup),
            ("/sandbox", DialogKind::Intel),
            ("/intel", DialogKind::Rules),
        ] {
            let mut a = App::new().0;
            a.tab().draft = text_editor::Content::with_text(cmd);
            assert_eq!(a.judge(cmd), Line::Ours);
            let _ = a.update(Msg::Send);
            assert!(matches!(a.extra.card, Some(crate::extra::Card::Suite(kind)) if kind == page));
            assert!(!a.current().busy);
        }
        assert_eq!(App::new().0.judge("/team"), Line::Ours);
    }

    #[test]
    fn an_unknown_command_leaves_the_text_in_the_box() {
        let (mut a, _) = App::new();
        a.tab().chat.cwd = "/proje".into();
        for (text, name) in [("/yok bunu", "/yok"), ("/remot", "/remot")] {
            a.tab().draft = text_editor::Content::with_text(text);
            a.hushed = true;
            let _ = a.update(Msg::Send);
            assert_eq!(a.current().draft.text(), text);
            assert!(a.current().error.starts_with(name));
        }
    }

    #[test]
    fn a_command_typed_in_full_is_sent_with_one_enter() {
        let (mut a, _) = App::new();
        a.tab().commands = vec![info("compact", "")];
        a.tab().draft = text_editor::Content::with_text("/compact");
        assert!(a.picker().is_some() && a.chosen().is_none());
        // A row that was reached with the arrows is taken.
        let _ = a.update(Msg::Navigate(true));
        assert!(a.chosen().is_some());
        a.tab().draft = text_editor::Content::with_text("/comp");
        a.cursor = None;
        assert!(a.chosen().is_some());
    }

    #[test]
    fn messages_that_begin_with_a_slash_wait_like_others() {
        let (mut a, _) = App::new();
        a.tab().chat.cwd = "/proje".into();
        a.tab().commands = vec![info("compact", "")];
        a.tab().busy = true;
        a.tab().begin_attempt("Başla".into(), None);
        for text in ["/compact kısa tut", "//review", "/tmp/a.txt oku"] {
            a.tab().draft = text_editor::Content::with_text(text);
            let _ = a.update(Msg::Send);
            assert_eq!(a.current().error, "");
            assert!(a.current().draft.is_empty(), "{text}");
        }
        let rows = a.current().followups.queue.rows();
        let texts: Vec<_> = rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["/compact kısa tut", "/review", "/tmp/a.txt oku"]);
    }

    #[test]
    fn every_name_of_ours_does_something() {
        let names = LOCAL.iter().map(|(name, ..)| *name);
        for name in names {
            let (mut a, _) = App::new();
            let _ = a.slash(name.trim_end());
            let said = &a.current().error;
            assert!(!said.contains("diye bir komut yok"), "{name}: {said}");
        }
    }

    #[test]
    fn one_line_with_a_sign_is_for_the_shell() {
        assert_eq!(shell(" !npm test | head "), Some("npm test | head"));
        for text in ["!", "!!", "!!! acil", "! dikkat", "a !b", "!a\nb", "/run a"] {
            assert_eq!(shell(text), None, "{text:?}");
        }
        let (a, _) = App::new();
        assert_eq!(a.judge("!ls | wc"), Line::Ours);
        assert_eq!(a.judge("!!! acil"), Line::Message);
    }
}
