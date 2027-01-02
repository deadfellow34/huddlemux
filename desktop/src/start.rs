//! The page of a chat that has not begun: who works, in which project, and some
//! ways to begin. A way only writes into the message box; nothing is sent.
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab},
    fit::{fit, measure},
    free,
    header::HEADER_H,
    kit::{Look, mark, press, tip},
    layer::focusable,
    palette::{Level, Move, Sign},
    sidebar::order::{above, folder_name, when},
    ssh::places::{self, Anchor},
    theme::{Ink, RADIUS, control, weight},
    view::{El, glyph, short_name},
};
use huddlemux_core::{chat::Chat, connection::Connection, time};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::{Fill, FillPortion},
    Padding, Task,
    font::Weight,
    widget::{Column, Row, button, column, container, row, tooltip},
};
use std::path::PathBuf;

/// Letters of the question, also in a small window.
const LARGE: f32 = 26.;
const SMALL: f32 = 21.;
const LINE: f32 = 40.;
/// Height of an assistant and of a row below the message box.
const PILL: f32 = 32.;
const GROUP_PAD: f32 = 3.;
const ROW: f32 = 36.;
const WAY_GAP: f32 = 4.;
/// Between the parts, and to the edges of the page.
const GAP: f32 = 12.;
/// What stands over and under the message box begins with its words.
const INSET: f32 = 14.;
/// Room inside a pill. Its sign stands on the edge of the question.
const INNER: f32 = 10.;
/// The message box with one line of words, and the line below it.
const BOX: f32 = 126.;
/// Rows below the box: ways to begin, or projects.
const WAYS: usize = 3;
const PLACES: usize = 4;
/// Room a name needs beside the question before it gets a line of its own.
const NAME: f32 = 130.;
/// The question behind the name of a project, and the arrow between them.
const REST: &str = "projesinde ne yapalım?";
/// The same without a project.
const FREE: &str = "sohbette ne yapalım?";
const TITLE_GAP: f32 = 10.;
const ARROW: f32 = 18. + 6. + 2. * 8. + TITLE_GAP;
const PROJECT_ICON: f32 = 18. + 6.;

/// A row below the message box.
#[derive(Clone, Debug)]
pub(crate) struct Way {
    pub sign: Sign,
    pub title: String,
    pub note: String,
    /// The note tells of something that waits for the user.
    pub tone: Option<Color>,
    pub go: Msg,
}
impl Way {
    fn new(sign: Sign, title: impl Into<String>, go: Msg) -> Self {
        Self {
            sign,
            title: title.into(),
            note: String::new(),
            tone: None,
            go,
        }
    }
    /// Words for the message box.
    fn say(sign: &'static str, title: impl Into<String>, words: impl Into<String>) -> Self {
        Self::new(
            Sign::Icon(sign),
            title,
            Msg::Write(crate::lang::say(&words.into()).into()),
        )
    }
    fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
}
/// The command that runs the tests, among those of a project.
fn tests<'a>(mut commands: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let word = |w: &str| matches!(w, "test" | "tests" | "pytest");
    commands.find(|line| line.split(|c: char| !c.is_alphanumeric()).any(word))
}

impl Tab {
    /// No folder was chosen for this chat.
    pub(crate) fn homeless(&self) -> bool {
        self.ssh.is_none() && self.chat.cwd.as_os_str().is_empty()
    }
}
impl App {
    /// The chat in view has not begun, and its page is shown.
    pub(crate) fn starts(&self) -> bool {
        self.current().welcome() && !self.tasks
    }
    /// A chat that has not begun moves to another folder, with what was written
    /// and chosen for it. What the assistant may do without asking was meant for
    /// the folder it was chosen in.
    pub(crate) fn move_to(&mut self, dir: PathBuf) -> Task<Msg> {
        let picked = self.picked_mode();
        self.settle_in(self.active, dir);
        self.begin_over(picked);
        self.activate()
    }
    /// A chat that has not begun gets another folder, and keeps all that was
    /// written and chosen for it.
    pub(crate) fn settle_in(&mut self, i: usize, dir: PathBuf) {
        self.serial += 1;
        let id = self.serial;
        let old = &mut self.tabs[i];
        let mut chat = Chat::at(old.chat.connection, dir, None).expect("a new chat");
        chat.model = old.chat.model.take();
        chat.effort = old.chat.effort.take();
        chat.thinking = old.chat.thinking;
        chat.account = old.chat.account;
        let mut next = Tab::new(id, chat, std::mem::take(&mut old.title));
        next.named = old.named;
        next.draft = std::mem::take(&mut old.draft);
        (next.pictures, next.along) = old.unload();
        next.opening = std::mem::take(&mut old.opening);
        (next.agent_limit, next.hands) = (old.agent_limit, old.hands);
        next.show_hud = old.show_hud;
        next.wrap = old.wrap;
        next.rights.plan = old.rights.plan;
        next.rights.mode = old.rights.mode;
        next.rights.begin = old.rights.begin.clone();
        next.followups = std::mem::take(&mut old.followups);
        next.picks = std::mem::take(&mut old.picks);
        next.size = std::mem::take(&mut old.size);
        *old = next
    }
    /// The start page names the assistants, and which one was chosen.
    pub(crate) fn names_partners(&self) -> bool {
        self.partners().len() > 1
    }
    /// The assistants that can answer here. The one that was chosen is always
    /// among them.
    fn partners(&self) -> Vec<Connection> {
        let t = self.current();
        let here = |c: &Connection| {
            *c == t.chat.connection
                || !c.api()
                    && if t.ssh.is_some() {
                        self.ssh_installed(*c)
                    } else {
                        self.diagnostics.installed(*c)
                    }
        };
        Connection::ALL.iter().copied().filter(here).collect()
    }
    /// What the rows below the message box offer. None stand under a message
    /// that is being written.
    pub(crate) fn ways(&self) -> Vec<Way> {
        let t = self.current();
        if !t.draft.is_empty() || t.laden() {
            return Vec::new();
        }
        if t.homeless() {
            return self.folders();
        }
        let last = self.last_here();
        if t.free() {
            let words = [
                ("eye", "Bir konuyu açıkla", "Şu konuyu kısaca açıkla: "),
                ("rename", "Bir metni düzelt", "Şu metni düzelt ve kısalt: "),
                ("bug", "Bir hatayı yorumla", "Şu hata ne anlama geliyor: "),
            ];
            let words = words.map(|(sign, title, words)| Some(Way::say(sign, title, words)));
            let ways = std::iter::once(last).chain(words);
            return ways.flatten().take(WAYS).collect();
        }
        let new = last.is_none().then(|| {
            Way::say(
                "eye",
                "Bu projeyi anlat",
                "Bu projeyi anlat: ne işe yarıyor, hangi parçalardan oluşuyor ve nasıl çalıştırılıyor? Dosyaları değiştirme.",
            )
        });
        let changed = self.changed().map(|n| {
            Way::say(
                "diff",
                format!("{n} dosyadaki değişikliği gözden geçir"),
                "Commit edilmemiş değişiklikleri gözden geçir. Hataları, eksik testleri ve riskleri dosya ve satırıyla yaz. Dosyaları değiştirme.",
            )
        });
        let commands = self.project_commands();
        let tests = tests(commands.iter().map(|(line, _)| *line)).map(|line| {
            let words = format!(
                "`{line}` çalıştır. Kırılan test varsa nedenini bul, düzelt ve yeniden çalıştır."
            );
            Way::say("check", "Testleri çalıştır, kırılanı düzelt", words).note(line)
        });
        let bug = Way::say(
            "bug",
            "Bir hatayı bul ve düzelt",
            "Şu hatayı bul ve düzelt: ",
        );
        let ways = [last, new, changed, tests, Some(bug)];
        ways.into_iter().flatten().take(WAYS).collect()
    }
    /// The chat that was used last in this project.
    fn last_here(&self) -> Option<Way> {
        let t = self.current();
        if t.ssh.is_some() {
            let far = self.ssh_chats().into_iter().find(|r| !r.current)?;
            return Some(Way::new(
                Sign::Mark(far.conn.provider()),
                far.title,
                far.msg,
            ));
        }
        let rows = self.library.rows.iter().enumerate();
        let home = self.home_of(&t.chat.cwd);
        let here = rows
            .filter(|(_, r)| self.home_of(&r.chat.cwd) == home)
            .filter(|(_, r)| !self.notes.away(&r.key, r.last));
        let (i, r) = here.max_by_key(|(_, r)| r.last)?;
        let open = self.tabs.iter().find(|t| t.matches(&r.chat));
        let sign = Sign::Mark(r.chat.connection.provider());
        let title = open.map_or(&r.title, |t| &t.title);
        let go = open.map_or(Msg::Open(i), |t| Msg::Focus(t.id));
        let way = Way::new(sign, title, go);
        Some(match open.and_then(|t| t.standing(self.ink())) {
            Some(state) => Way {
                tone: Some(state.tone),
                ..way.note(state.words)
            },
            None => way.note(format!("Son sohbet, {}", when(r.last, time::now()))),
        })
    }
    fn folders(&self) -> Vec<Way> {
        let known = self.known_projects().into_iter();
        let known = known.filter(|(dir, ..)| dir.is_absolute() && !free::is(dir));
        let known = known.take(PLACES - 2);
        let place = |(dir, ..): (&std::path::Path, usize, i64)| {
            let go = Msg::Project(Some(dir.to_owned()));
            Way::new(Sign::Icon("folder"), folder_name(dir), go).note(above(dir))
        };
        let mut all: Vec<_> = known.map(place).collect();
        let some = !all.is_empty();
        all.push(
            Way::new(Sign::Icon("chat"), free::TITLE, free::Act::Begin.into()).note(free::NOTE),
        );
        if some {
            let more = Sign::Icon("folder-plus");
            let drop = "veya pencereye sürükle";
            all.push(Way::new(more, "Başka bir klasör aç…", Msg::Choose).note(drop))
        }
        all
    }
    /// How the page divides what the message box leaves over and under it, and
    /// how many rows fit below. The parts stand in the middle together.
    fn halves(&self) -> (f32, f32, usize) {
        let pills = if self.names_partners() {
            PILL + 2. * GROUP_PAD + GAP
        } else {
            0.
        };
        let setup = if self.assistant_setup().is_some() {
            PILL + GAP
        } else {
            0.
        };
        let head = LINE + pills + GAP + setup;
        let free = (self.height - HEADER_H - BOX - head).max(0.);
        // The rows keep their room while a message is written.
        let most = if self.current().homeless() {
            PLACES
        } else {
            WAYS
        };
        // A row includes its gap to the next. There is no gap after the last one.
        let fits = ((free - 3. * GAP + WAY_GAP) / ROW).max(0.) as usize;
        let rows = most.min(fits);
        let list = if rows > 0 {
            GAP + rows as f32 * ROW - WAY_GAP
        } else {
            0.
        };
        let edge = (free - list).max(0.) / 2.;
        (head + edge, list + edge, rows)
    }
    fn assistant_setup(&self) -> Option<(&'static str, Msg)> {
        use crate::probes::State;
        let t = self.current();
        let conn = t.chat.connection;
        if t.ssh.is_some() || conn.api() {
            return None;
        }
        let label = match self.diagnostics.state(conn, &t.chat.cwd) {
            State::Missing => "Asistanı kur ve oturum aç",
            State::Broken => "Oturum ve bağlantıyı denetle",
            // Nothing is known to be wrong. The first message tells when it is.
            State::Works | State::Here | State::Looking | State::Trying => return None,
        };
        Some((label, Msg::Program(conn)))
    }
    /// What stands over the message box.
    pub(crate) fn start_head(&self, width: f32, c: Ink) -> El<'_> {
        let partners = self.partners();
        let pills = (partners.len() > 1).then(|| self.pills(&partners, width, c));
        let setup = self.assistant_setup().map(|(label, msg)| {
            let link = crate::kit::press_small(label, Look::Outline, Some(msg));
            // It begins where the line above it and the message box begin.
            container(tip(
                link,
                "Kurulu programları açıp girişlerini sorar. Mesaj göndermez.",
                tooltip::Position::Bottom,
            ))
            .width(Fill)
        });
        let head = column![self.title_line(width, c), pills, setup]
            .spacing(GAP)
            .width(width)
            .padding(Padding::ZERO.bottom(GAP));
        let (over, ..) = self.halves();
        container(container(head).center_x(Fill))
            .align_bottom(FillPortion(over as u16))
            .clip(true)
            .into()
    }
    /// The question with the project in it. The name opens the list of projects.
    fn title_line(&self, width: f32, c: Ink) -> El<'_> {
        let t = self.current();
        let font = weight(Weight::Semibold);
        let project = self.project_name(t);
        // Smaller letters rather than a name that is cut.
        let rest = match t.free() {
            true => FREE,
            false => REST,
        };
        let needs = |size| {
            let label = if t.free() {
                measure(&project, size, font)
            } else {
                crate::fit::measure_raw(&project, size, font)
            };
            let question = measure(rest, size, font);
            (label + question + ARROW, question)
        };
        let roomy = width - 2. * INSET;
        let large = (width >= 560. && self.height >= 600.).then(|| needs(LARGE));
        let (size, (needed, question)) = match large {
            Some(pair) if pair.0 <= roomy => (LARGE, pair),
            _ => (SMALL, needs(SMALL)),
        };
        let words = |words| {
            text(words)
                .size(size)
                .font(font)
                .color(c.fg)
                .wrapping(text::Wrapping::None)
        };
        if t.homeless() {
            let line = container(words("Hangi projede çalışalım?"));
            return line.center_y(LINE).padding([0, INSET as u16]).into();
        }
        if project.is_empty() {
            let line = container(words("Ne yapalım?"));
            return line.center_y(LINE).padding([0, INSET as u16]).into();
        }
        let msg: Msg = if t.ssh.is_some() {
            places::Act::Open(Anchor::Start).into()
        } else {
            Move::Open(Level::Projects, String::new()).into()
        };
        let name = if t.free() {
            crate::fit::own(project)
        } else {
            crate::fit::raw(project)
        };
        let name = name.size(size).font(font).color(c.fg);
        // Drop the icon first when space is tight, keeping the project readable.
        let sign = (needed + PROJECT_ICON <= roomy && !t.free()).then(|| {
            glyph(
                if t.ssh.is_some() { "server" } else { "folder" },
                c.copper,
                18.,
            )
        });
        let face = row![sign, name, glyph("down", c.muted, 18.)]
            .spacing(6)
            .align_y(Center);
        let face = button(face)
            .padding([3, 8])
            .style(move |theme, status| {
                let mut style = control(theme, status, false);
                if status == button::Status::Active {
                    style.background = Some(c.layer.into());
                }
                style.border = style.border.width(1).color(c.edge);
                style
            })
            .on_press(msg.clone());
        let hint = if t.ssh.is_some() {
            let link = self.ssh_link();
            link.map_or(String::new(), |l| {
                format!("{}\n{}", l.profile.name, l.place())
            })
        } else {
            t.chat.cwd.display().to_string()
        };
        let hint = format!("{hint}\nBaşka bir proje seç");
        let face = container(focusable(face.into(), msg)).id(Anchor::Start.name());
        let face = tip(face, hint, tooltip::Position::Bottom);
        // The name gives way, not the question.
        let room = roomy - TITLE_GAP - question;
        let pad = Padding::ZERO.left(INSET - 8.);
        if room < NAME {
            let below = container(words(rest)).padding(Padding::ZERO.left(8));
            return column![face, below].spacing(2).padding(pad).into();
        }
        let line = row![container(face).max_width(room), words(rest)]
            .spacing(TITLE_GAP)
            .align_y(Center);
        line.height(LINE).padding(pad).into()
    }
    /// Who answers, in one line. Without room only the chosen one keeps its name.
    fn pills(&self, all: &[Connection], width: f32, c: Ink) -> El<'_> {
        let chosen = self.current().chat.connection;
        let font = weight(Weight::Medium);
        let wide = |c: &Connection| measure(name(*c), 13., font) + 45.;
        let roomy = all.iter().map(wide).sum::<f32>() <= width - 2. * INSET;
        let mut line = Row::new().spacing(3);
        for &conn in all {
            let on = conn == chosen;
            let tone = c.provider(conn.provider());
            let words = (roomy || on).then(|| {
                text(name(conn))
                    .size(13)
                    .font(font)
                    .color(if on { c.fg } else { c.muted })
                    .wrapping(text::Wrapping::None)
            });
            let face = row![mark(conn.provider(), 16., c), words]
                .spacing(7)
                .align_y(Center)
                .height(Fill);
            let msg = Msg::Switch(conn);
            let face = button(face)
                .height(PILL)
                .padding([0., INNER])
                .style(move |theme, status| {
                    if !on {
                        return control(theme, status, false);
                    }
                    let alpha = match status {
                        button::Status::Hovered => 0.20,
                        button::Status::Pressed => 0.25,
                        _ => 0.13,
                    };
                    button::Style {
                        background: Some(tone.scale_alpha(alpha).into()),
                        border: Border::default()
                            .rounded(RADIUS)
                            .width(1)
                            .color(tone.scale_alpha(0.4)),
                        ..Default::default()
                    }
                })
                .on_press(msg.clone());
            let face = focusable(face.into(), msg);
            line = line.push(if roomy || on {
                face
            } else {
                tip(face, name(conn), tooltip::Position::Bottom)
            })
        }
        let group = container(line)
            .padding(GROUP_PAD)
            .style(move |_| crate::theme::surface(c.sunken, c.edge, RADIUS + GROUP_PAD));
        container(group)
            .padding(Padding::ZERO.left(INSET - INNER - GROUP_PAD))
            .into()
    }
    /// The rows below the message box.
    pub(crate) fn start_ways(&self, width: f32, c: Ink) -> El<'_> {
        let (_, under, rows) = self.halves();
        let mut list = Column::new()
            .width(width)
            .spacing(WAY_GAP)
            .padding(Padding::ZERO.top(GAP));
        let ways = self.ways();
        // Without any project to choose, one is opened first of all.
        if ways.len() == 1 && self.current().homeless() {
            let open = press("Proje klasörü aç", Look::Primary, Some(Msg::Choose));
            list = list.push(open)
        }
        // The last of the projects leads to all others.
        let rest = ways.len().saturating_sub(rows);
        let skip = if self.current().homeless() { rest } else { 0 };
        // Project and history links take a full row. Short prompts can share
        // one, wrapping in keyboard order when space runs out.
        let group = |prompts| {
            Row::with_children(prompts)
                .spacing(8)
                .wrap()
                .vertical_spacing(WAY_GAP)
        };
        let mut prompts = Vec::new();
        // The limit is in visual rows, not in the number of actions.
        let mut count = 0;
        let mut used = 0.;
        let mut line = 0;
        for way in ways.iter().skip(skip) {
            if matches!(way.go, Msg::Write(_)) && way.note.is_empty() {
                let need = measure(&way.title, 13.5, weight(Weight::Medium)) + 48.;
                if used == 0. || used + 8. + need > width {
                    line += 1;
                    used = need;
                } else {
                    used += 8. + need;
                }
            } else {
                line += 1;
                used = 0.;
            }
            if line > rows {
                break;
            }
            count += 1;
        }
        for way in ways.into_iter().skip(skip).take(count) {
            let sign = match way.sign {
                Sign::Mark(provider) => mark(provider, 16., c),
                Sign::Icon(name) => glyph(name, c.muted, 16.),
                Sign::Theme(_) => continue,
            };
            let prompt = matches!(way.go, Msg::Write(_));
            let compact = prompt && way.note.is_empty();
            let title = if matches!(way.sign, Sign::Mark(_) | Sign::Icon("folder")) {
                crate::fit::raw(way.title)
            } else {
                fit(way.title)
            };
            let title = title.size(13.5).font(weight(Weight::Medium)).color(c.fg);
            let length = if compact { iced::Length::Shrink } else { Fill };
            let note = (!way.note.is_empty()).then(|| {
                container(
                    fit(way.note.clone())
                        .size(12.)
                        .color(way.tone.unwrap_or(c.muted)),
                )
                .max_width(width * 0.4)
            });
            let body = row![
                sign,
                title.width(length),
                note,
                (!prompt).then(|| glyph("next", c.muted, 13.))
            ]
            .spacing(8)
            .align_y(Center)
            .height(Fill);
            let face = button(body)
                .width(length)
                .height(ROW - WAY_GAP)
                .padding([0, 12])
                .style(move |_, status| {
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: Some(if hot { c.active } else { c.bg }.into()),
                        border: Border::default()
                            .width(1)
                            .rounded(if compact { 16. } else { 10. })
                            .color(if hot { c.strong } else { c.edge }),
                        ..Default::default()
                    }
                })
                .on_press(way.go.clone());
            let face = focusable(face.into(), way.go);
            if compact {
                prompts.push(face);
            } else {
                if !prompts.is_empty() {
                    list = list.push(group(std::mem::take(&mut prompts)));
                }
                list = list.push(if way.note.is_empty() {
                    face
                } else {
                    tip(face, way.note, tooltip::Position::Bottom)
                });
            }
        }
        if !prompts.is_empty() {
            list = list.push(group(prompts));
        }
        container(container(list).center_x(Fill))
            .height(FillPortion(under as u16))
            .clip(true)
            .into()
    }
}
fn name(conn: Connection) -> &'static str {
    if conn.api() {
        conn.label()
    } else {
        short_name(conn)
    }
}

#[cfg(test)]
mod tests;
