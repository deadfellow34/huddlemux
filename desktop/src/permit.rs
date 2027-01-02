//! The card on which an assistant asks for permission or for an answer. A
//! permission names what will happen in plain fields; nothing of the request is
//! left out or shortened.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    diff,
    kit::{Look, field, keys, mark, more_below, press, scroll, tip},
    shortcuts::Do,
    squeeze::{ends, squeeze},
    theme::{Ink, surface, weight},
    view::{El, cut, small, to_name},
    worker::Request,
};
use huddlemux_core::{
    connection::Connection,
    stream::{Answer, Ask, visible},
};
use iced::{
    Alignment::Center,
    Length::{Fill, Shrink},
    font::Weight,
    widget::{Column, Row, column, container, row, tooltip},
};
mod local;
mod own;
mod question;
mod reply;
mod standing;
mod straight;
mod wish;
pub(crate) use local::shell_sign;
pub use reply::{Act, Key, Reply};
pub(crate) use standing::{OPEN, Standing};
pub use wish::Wish;

/// Room at the sides of the card; the scrollbar of its fields lies in it.
const SIDE: f32 = 16.;
/// Width of the field names.
const NAME: f32 = 108.;
/// What the body of a card shows at least, when the window has the room.
const LEAST: f32 = 200.;
const MOST: f32 = 560.;
/// The list in the card, for its button that scrolls on.
const BODY: &str = "card-body";

/// What a waiting chat wants from the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Permission,
    Answer,
    Plan,
}
impl Want {
    pub fn of(ask: &Ask) -> Self {
        if ask.plan {
            Self::Plan
        } else if ask.permission() {
            Self::Permission
        } else {
            Self::Answer
        }
    }
    /// For a row of a list.
    pub fn state(self) -> &'static str {
        match self {
            Self::Permission => "İzin bekliyor",
            Self::Answer => "Sana soruyor",
            Self::Plan => "Plan onayı bekliyor",
        }
    }
    pub fn sign(self) -> &'static str {
        match self {
            Self::Permission => "shield",
            Self::Answer => "ask",
            Self::Plan => "list",
        }
    }
    /// The same behind the title of a chat.
    pub fn of_chat(self) -> &'static str {
        match self {
            Self::Permission => "izin bekliyor",
            Self::Answer => "sana soruyor",
            Self::Plan => "plan onayı bekliyor",
        }
    }
    /// For the line of a running turn, where "Yanıt bekleniyor" means the assistant.
    pub fn line(self) -> &'static str {
        match self {
            Self::Permission => "İzin bekleniyor",
            Self::Answer => "Senden yanıt bekleniyor",
            Self::Plan => "Planı onaylaman bekleniyor",
        }
    }
}
/// Characters of these names that a title has room for.
const SERVER: usize = 40;
/// How Claude Code calls Claude in Chrome.
const BROWSER: &str = "claude-in-chrome";
/// The name of another server can begin like that one.
fn browser(server: &str, tool: &str) -> bool {
    server == BROWSER && !tool.contains("__")
}
const TOOL: usize = 60;
/// Characters of a command or a path in one line of the chat.
const LINE: usize = 160;
fn fits(server: &str, tool: &str) -> bool {
    server.chars().count() <= SERVER && tool.chars().count() <= TOOL
}
/// The title of a card.
fn headline(who: &str, r: &Request) -> String {
    let action = r.ask.action.as_str();
    // One of the sub-agents that Huddlemux itself runs for the assistant.
    let who = match r.ask.by.as_str() {
        "" => who,
        by => by,
    };
    match Want::of(&r.ask) {
        Want::Answer => return format!("{who} sana soruyor"),
        Want::Plan => return format!("{who} bir plan hazırladı"),
        Want::Permission => {}
    }
    if let Some((server, tool)) = r.wish.tool().or_else(|| server_tool(action)) {
        let (server, tool) = (cut(server, SERVER), cut(tool, TOOL));
        if browser(&server, &tool) {
            return format!("{who} Chrome’u kullanmak istiyor: {tool}");
        }
        return format!("{who}, {server} sunucusunun {tool} aracını kullanmak istiyor");
    }
    let named = match action {
        "Dosya değişikliği" | "Edit" | "MultiEdit" | "edit" | "Write" | "delete" | "move" => {
            r.wish.change(action == "Write")
        }
        "Ağ erişimi" => r
            .wish
            .host()
            .map(|h| format!("{} adresine bağlanmak", cut(h, 60))),
        _ => None,
    };
    match (named, title(action)) {
        (Some(what), _) => format!("{who} {what} istiyor"),
        (None, Some(what)) => format!("{who} {what} istiyor"),
        (None, None) => format!("{who} izin istiyor: {action}"),
    }
}
/// What a request was about, for one line that stays when its card is gone.
pub(crate) fn subject(r: &Request) -> Option<String> {
    let wish = &r.wish;
    let action = r.ask.action.as_str();
    let mut lines = wish.command.lines().filter(|l| !l.trim().is_empty());
    if let Some(first) = lines.next() {
        let more = if lines.next().is_some() { " …" } else { "" };
        return Some(visible(&cut(first.trim(), LINE)) + more);
    }
    if let Some((server, tool)) = wish.tool().or_else(|| server_tool(action)) {
        let (server, tool) = (cut(server, SERVER), cut(tool, TOOL));
        if browser(&server, &tool) {
            return Some(format!("Chrome: {tool}"));
        }
        return Some(format!("{server} sunucusunun {tool} aracı"));
    }
    let named = wish
        .change(action == "Write")
        .or_else(|| wish.host().map(str::to_owned))
        .or_else(|| wish.about().map(str::to_owned));
    let named = named.map(|what| visible(&cut(&what, LINE)));
    named.or_else(|| title(action).map(str::to_owned))
}
/// Claude Code names a tool of an MCP server like this: mcp__server__tool.
fn server_tool(action: &str) -> Option<(&str, &str)> {
    let (server, tool) = action.strip_prefix("mcp__")?.split_once("__")?;
    (!server.is_empty() && !tool.is_empty()).then_some((server, tool))
}
/// What an action does, before "istiyor".
fn title(action: &str) -> Option<&'static str> {
    Some(match action {
        "Komut" | "Bash" | "Shell" | "execute" => "bir komut çalıştırmak",
        "Dosya değişikliği" | "Edit" | "MultiEdit" | "edit" => "dosya değiştirmek",
        "Write" => "bir dosya yazmak",
        "delete" => "dosya silmek",
        "move" => "dosya taşımak",
        "Read" | "read" => "bir dosya okumak",
        "Grep" | "Glob" | "search" => "dosyalarda arama yapmak",
        "WebFetch" | "fetch" => "bir web sayfasını açmak",
        "WebSearch" => "web’de arama yapmak",
        "Ağ erişimi" => "ağdaki bir sunucuya bağlanmak",
        "Ek izinler" => "bu tur için ek izin",
        "MCP aracı" => "bir MCP aracını kullanmak",
        "other" => "bir aracını kullanmak",
        _ => return None,
    })
}
/// Whether a folder lies in the project, by its name alone. A path of another
/// computer can have the form of another system.
fn inside(project: &str, folder: &str) -> bool {
    let mut parts = folder.split(['/', '\\']);
    if parts.any(|part| part == "..") {
        return false;
    }
    let windows = project.contains('\\');
    let same = |path: &str| {
        let path = path.trim_end_matches(['/', '\\']);
        if windows {
            path.replace('/', "\\").to_lowercase()
        } else {
            path.to_owned()
        }
    };
    let whole = folder.starts_with(['/', '\\']) || folder.get(1..2) == Some(":");
    let (project, folder) = (same(project), same(folder));
    let rest = folder.strip_prefix(&project);
    !whole || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}
/// Text that must be read exactly as it is.
fn code<'a>(content: &str, c: Ink) -> El<'a> {
    crate::lang::own(visible(content))
        .size(13)
        .line_height(1.5)
        .font(crate::theme::mono())
        .color(c.fg)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}
fn boxed<'a>(content: &str, c: Ink) -> El<'a> {
    container(code(content, c))
        .width(Fill)
        .padding([10, 12])
        .style(move |_| surface(c.sunken, c.edge, 8.))
        .into()
}
impl Wish {
    /// All of it but the first folder when `placed`: that stands above it already.
    fn view<'a>(&self, placed: bool, room: f32, c: Ink) -> El<'a> {
        let mut body = Column::new().spacing(10).width(Fill);
        if !self.command.is_empty() {
            body = body.push(boxed(&self.command, c))
        }
        let folder = self.folder().filter(|_| placed);
        // The title names both, unless they are too long for it.
        let tool = placed && self.tool().is_some_and(|(s, t)| fits(s, t));
        let mut fields = self
            .fields
            .iter()
            .filter(|(name, value)| match name.as_str() {
                "Klasör" => Some(value.as_str()) != folder,
                "Sunucu" | "Araç" => !tool,
                _ => true,
            })
            .peekable();
        if fields.peek().is_some() {
            let mut table = Column::new().spacing(6);
            for (name, value) in fields {
                let value = crate::lang::own(visible(value))
                    .size(13)
                    .color(c.fg)
                    .width(Fill)
                    .wrapping(text::Wrapping::WordOrGlyph);
                let name = container(small(name, c.muted)).width(NAME);
                table = table.push(row![name, value].spacing(10))
            }
            body = body.push(table)
        }
        if !self.input.is_empty() {
            let input = column![small("Girdi", c.muted), boxed(&self.input, c)];
            body = body.push(input.spacing(6))
        }
        if !self.files.is_empty() {
            body = body.push(diff::cards(&self.files, room, u32::MAX, false, c))
        }
        if !self.raw.is_empty() {
            body = body.push(boxed(&self.raw, c))
        }
        body.into()
    }
}

/// A card above the message box.
struct Card<'a> {
    head: El<'a>,
    /// Stands under the title.
    under: Option<El<'a>>,
    body: El<'a>,
    /// What has to be read before an answer.
    lines: Option<Column<'a, Msg>>,
    /// The ways to say no.
    left: El<'a>,
    /// The ways to say yes.
    right: El<'a>,
    /// Most room the body may take before it scrolls.
    height: f32,
}
impl<'a> Card<'a> {
    fn view(self, c: Ink) -> El<'a> {
        let body = scroll(container(self.body).padding([0., SIDE])).height(Shrink);
        let body = more_below(body, BODY, SIDE, c.layer, c);
        let foot = column![self.lines, ends(self.left, self.right, 10.)].spacing(12);
        let parts = [
            container(column![self.head, self.under].spacing(4)).padding([0., SIDE]),
            container(body).max_height(self.height).clip(true),
            container(foot).padding([0., SIDE]),
        ];
        let card = squeeze(parts.map(Into::into), 1, 12.);
        container(card)
            .padding([14, 0])
            .width(Fill)
            .style(move |_| surface(c.layer, c.gold.scale_alpha(0.6), 16.))
            .into()
    }
}
fn head<'a>(sign: El<'a>, title: String, c: Ink) -> Row<'a, Msg> {
    let title = text(title)
        .size(14)
        .font(weight(Weight::Semibold))
        .color(c.fg)
        .width(Fill);
    row![sign, title].spacing(9).align_y(Center)
}
impl App {
    /// The first request of the open chat, above the composer.
    pub(crate) fn permit(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let r = t.front()?;
        let who = crate::view::short_name(t.chat.connection);
        let head = head(
            mark(t.chat.connection.provider(), 17., c),
            visible(&headline(who, r)),
            c,
        );
        // The size of a change that has more than one card below.
        let files = &r.wish.files;
        let sum = |count: fn(&diff::File) -> u32| files.iter().map(count).sum();
        let head = match files.len() {
            0 | 1 => head,
            _ => head.push(diff::counts(sum(|f| f.added), sum(|f| f.removed), c)),
        };
        let more = t.pending.len().saturating_sub(1);
        let head = match more {
            0 => head,
            _ => head.push(small(format!("{more} istek daha bekliyor"), c.gold)),
        };
        Some(if Want::of(&r.ask) == Want::Answer {
            self.question_card(r, head, c)
        } else {
            self.permission_card(r, head, c)
        })
    }
    fn permission_card<'a>(&'a self, r: &'a Request, head: Row<'a, Msg>, c: Ink) -> El<'a> {
        let t = self.current();
        let link = self.ssh_link();
        let project = link.map_or_else(|| t.chat.cwd.display().to_string(), |l| l.place());
        // Where it takes effect decides more than what it is.
        let folder = r.wish.folder().map(huddlemux_core::editors::plain);
        let folder = folder.as_deref().unwrap_or(&project);
        let place = match link {
            Some(l) => format!("{} bilgisayarında, {}", l.profile.name, visible(folder)),
            None => visible(&crate::platform::tilde(std::path::Path::new(folder))),
        };
        let outside = r.outside.unwrap_or_else(|| !inside(&project, folder));
        let (place, tone) = if !outside {
            (place, c.muted)
        } else {
            (format!("{place}, bu projenin dışında"), c.gold)
        };
        let place = crate::view::small_style(text(place))
            .color(tone)
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph);
        let key = (t.id, r.turn, r.key);
        let ready = t.reply.ready();
        let give = |answer| ready.then(|| Msg::Permit(key, Act::Give(answer)));
        let mut lines = Vec::new();
        let (left, right) = if let Some(note) = &t.reply.note {
            let words = note.trim();
            let send = give(Answer::DenyWith(words.to_owned())).filter(|_| !words.is_empty());
            let hint = format!("{} ne yapmasını istediğini yaz", to_name(t.chat.connection));
            let input = field(&hint, note)
                .id(reply::NOTE)
                .on_input(move |s| Msg::Permit(key, Act::Note(Some(s))))
                .on_submit_maybe(send.clone());
            lines.push(input.into());
            let back = Some(Msg::Permit(key, Act::Note(None)));
            (
                row![press("Vazgeç", Look::Outline, back), keys("Esc", c)].spacing(6),
                row![press("Reddet ve ilet", Look::Primary, send)],
            )
        } else {
            if r.ask.unsure && r.ask.permission() {
                lines.push(small(
                    "Komut kuralları doğrulanamadı. Bu işlem için onayın gerekiyor.",
                    c.gold,
                ));
            }
            if let Some(text) = &r.ask.session {
                lines.push(session(text, r.ask.lasting, c))
            }
            let words = self.takes_words().then(|| {
                let msg = Some(Msg::Permit(key, Act::Note(Some(String::new()))));
                press("Nedeniyle reddet", Look::Outline, msg)
            });
            let once = "Bir kez izin ver";
            let allow = press(once, Look::Primary, give(Answer::Allow));
            let allow = tip(allow, Do::Allow.hint(once), tooltip::Position::Top);
            let always = r.ask.session.is_some().then(|| {
                let title = lasts(r.ask.lasting);
                press(title, Look::Outline, give(Answer::Session))
            });
            let deny = press("Reddet", Look::Outline, give(Answer::Deny));
            let deny = row![deny, keys("Esc", c)].spacing(6).align_y(Center);
            (row![deny, words].spacing(16), row![always, allow])
        };
        // The last half minute is counted down; before that it only distracts.
        if let Some(left) = r.short() {
            let words = format!("{left} sn içinde yanıtlamazsan reddedilir");
            lines.push(small(words, c.gold))
        } else if r.ask.permission() && r.limit.is_some() && r.left() > 30 {
            let minutes = r.left().div_ceil(60);
            lines.push(small(
                format!("İzin için kalan süre yaklaşık {minutes} dk"),
                c.muted,
            ));
        }
        Card {
            head: head.into(),
            under: Some(place.into()),
            body: r.wish.view(true, self.chat_width() - 2. * SIDE, c),
            lines: stacked(lines),
            left: left.align_y(Center).into(),
            right: right.spacing(10).align_y(Center).wrap().into(),
            // A change has to be read before it is agreed to.
            height: self.room(if t.reply.reviewing {
                0.72
            } else if r.wish.files.is_empty() {
                0.36
            } else {
                0.5
            }),
        }
        .view(c)
    }
    /// Most room the body of a card may take: a share of the window. The rest shows
    /// what it is about. It gives way when even that is too much.
    fn room(&self, share: f32) -> f32 {
        (self.height * share).clamp(LEAST, MOST)
    }
    /// Words beside a no reach only Claude Code, and over SSH only a host that
    /// knows about them.
    fn takes_words(&self) -> bool {
        self.current().chat.connection == Connection::Claude
            && self.ssh_link().is_none_or(|l| l.asks)
    }
}
/// Nothing at all when there is nothing to say: an empty column would still get
/// the space between two parts.
fn stacked(lines: Vec<El<'_>>) -> Option<Column<'_, Msg>> {
    (!lines.is_empty()).then(|| Column::with_children(lines).spacing(8).width(Fill))
}
/// The button for a yes that is remembered. One can outlive the chat.
fn lasts(lasting: bool) -> &'static str {
    if lasting {
        "Her zaman izin ver"
    } else {
        "Bu sohbette izin ver"
    }
}
/// All of what such a yes covers. A long text scrolls, it is not cut.
fn session<'a>(what: &str, lasting: bool, c: Ink) -> El<'a> {
    const LINES: f32 = 3.;
    let words = text(format!("{}: {}", lasts(lasting), visible(what)))
        .size(13)
        .line_height(iced::Pixels(18.))
        .color(if lasting { c.gold } else { c.muted })
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph);
    container(scroll(words).height(Shrink))
        .max_height(LINES * 18.)
        .into()
}
