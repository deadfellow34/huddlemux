//! The sidebar: where a new chat starts, which projects are listed, and every
//! chat with its assistant, its project and what it is doing.
use crate::lang::text;
use crate::{
    apart::onward,
    app::{App, ArchiveRow, Msg, Page, Popup, Tab},
    fit,
    kit::{Look, SCROLL_LANE, bare_field, keys, lamp, mark, press, scroll, tip},
    layer::focusable,
    layout::{CARD, HEADER, ROW},
    navigation::{card, entry, order, tool},
    notes,
    permit::Want,
    shortcuts::Do,
    ssh::places::{self, Anchor},
    theme::{Ink, RADIUS, colors, control, surface, weight},
    view::{El, glyph, icon, line, short_name, small},
};
use act::{Act, FIELD, Which};
use huddlemux_core::{failure::Kind, model::Provider, time};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, hover, mouse_area, row, space, tooltip},
};
use order::{Shown, Spot, arrange, by_project, filed, folder_name, when, with_folders};
use std::{collections::HashMap, path::Path};

pub mod act;
pub(crate) mod live;
mod next;
pub mod order;
pub(crate) mod pick;
pub(crate) mod series;

const BRAND_H: f32 = 56.;
const NEW_H: f32 = 36.;
const SCOPE_H: f32 = 44.;
const FOOT_H: f32 = 50.;
/// Room left of the list. On its right the scroller takes the same room.
const INSET: f32 = SCROLL_LANE;
/// Where the list starts, for menus that open beside a row.
pub(crate) const LIST_TOP: f32 = BRAND_H + NEW_H + SCOPE_H;
/// Height of the longest row menu, so it never leaves the window.
const ROW_MENU_H: f32 = 11. * (ROW + 1.) + 54.;
const MARK: f32 = 16.;
/// Projects listed in the menu; older ones are reached through search.
const PROJECTS: usize = 14;

fn under_project(above: &[ArchiveRow]) -> bool {
    matches!(
        above.iter().rev().find(|row| !row.chat()),
        Some(ArchiveRow::Project(_))
    )
}

/// How a chat stands, with a sign that is seen before the words are read.
#[derive(Clone, Debug)]
pub(crate) struct Standing {
    sign: &'static str,
    pub words: String,
    pub tone: Color,
}
/// In place of a drawn sign: something is running.
pub(crate) const LAMP: &str = "lamp";

/// Translate the virtual folder only. A real project may have the same name.
fn local_label(dir: &Path) -> String {
    if crate::free::is(dir) {
        crate::lang::say(crate::free::NAME).into_owned()
    } else {
        folder_name(dir)
    }
}

impl Standing {
    pub(crate) fn new(sign: &'static str, words: impl Into<String>, tone: Color) -> Self {
        Self {
            sign,
            words: words.into(),
            tone,
        }
    }
    /// Nothing but words, as for an age.
    pub(crate) fn plain(words: impl Into<String>, c: Ink) -> Self {
        Self::new("", words, c.muted)
    }
    pub(crate) fn view<'a>(self) -> El<'a> {
        let sign = match self.sign {
            "" => None,
            LAMP => Some(lamp(self.tone)),
            name => Some(glyph(name, self.tone, 14.)),
        };
        let usual = crate::fonts::small();
        let words = fit::fit(self.words).size(usual.size()).color(self.tone);
        let words = match usual.weight() {
            Some(w) => words.font(weight(w)),
            None => words,
        };
        row![sign, words].spacing(5).align_y(Center).into()
    }
}
/// One chat as the list draws it, local or on an SSH host.
pub(crate) struct Line {
    pub provider: Provider,
    pub title: String,
    pub place: String,
    /// It works in a copy of its project.
    pub apart: bool,
    pub state: Standing,
    /// Has something for the user, see `Tab::calls`.
    pub fresh: bool,
    /// The colour of its label.
    pub tint: Option<Color>,
    pub current: bool,
    /// Chosen together with others.
    pub picked: bool,
    /// The digit that leads to it, while it is shown.
    pub number: Option<usize>,
    pub hint: String,
    pub open: Msg,
    /// It is pinned, and what changes that. None where it cannot be.
    pub pin: Option<(bool, Msg)>,
    /// The same for the archive.
    pub shelf: Option<(bool, Msg)>,
    pub menu: Option<Msg>,
}
/// Side of a button that a row shows under the pointer.
const SMALL: f32 = 26.;
fn row_button<'a>(sign: &str, hint: &'static str, msg: Msg, c: Ink) -> El<'a> {
    let face = button(container(glyph(sign, c.fg, 15.)).center(SMALL))
        .padding(0)
        .on_press(msg)
        .style(|theme, status| {
            let mut style = control(theme, status, false);
            if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                style.background = Some(colors(theme).sunken.into());
            }
            style
        });
    tip(face, hint, tooltip::Position::Bottom)
}
pub(crate) fn chat_row<'a>(l: Line, c: Ink) -> El<'a> {
    let title =
        fit::own(l.title)
            .width(Fill)
            .color(c.fg)
            .font(weight(match (l.fresh, l.current) {
                (true, _) => Weight::Semibold,
                (_, true) => Weight::Medium,
                _ => Weight::Normal,
            }));
    let apart = l.apart.then(|| glyph(crate::apart::SIGN, c.muted, 13.));
    let label = l.tint.map(|tone| {
        let dot = space().width(8).height(8);
        container(dot).style(move |_| surface(tone, Color::TRANSPARENT, 4.))
    });
    let place = row![
        label,
        apart,
        fit::raw(l.place).size(12.).width(Fill).color(c.muted)
    ];
    let detail = row![place.spacing(4).align_y(Center).width(Fill), l.state.view()]
        .spacing(8)
        .align_y(Center);
    // As wide as the mark it stands for, so nothing moves.
    let sign: El = match l.number {
        _ if l.picked => container(pick::sign(c)).center(MARK).into(),
        Some(n) => container(text(n).size(12).font(weight(Weight::Semibold)))
            .center(MARK)
            .style(move |_| surface(c.sunken, c.strong, 4.).color(c.fg))
            .into(),
        None => mark(l.provider, MARK, c),
    };
    let body = row![
        container(sign).padding(Padding::ZERO.top(1)),
        column![title, detail].spacing(3).width(Fill)
    ]
    .spacing(9);
    // Keep the title and provider aligned when switching chats. The marker
    // uses the existing left inset and stays distinct from a multi-selection.
    let (body, left): (El, f32) = if l.current {
        let tone = c.provider(l.provider);
        let marker = container(space().width(3).height(26))
            .style(move |_| surface(tone, Color::TRANSPARENT, 2.));
        (
            row![container(marker).center_x(9), body]
                .align_y(Center)
                .into(),
            0.,
        )
    } else {
        (body.into(), 9.)
    };
    let current = l.current || l.picked;
    let face = button(body)
        .width(Fill)
        .height(CARD - 2.)
        .padding(Padding::from([7, 9]).left(left))
        .style(move |t, s| control(t, s, current))
        .on_press(l.open.clone());
    let face = container(tip(
        focusable(face.into(), l.open),
        l.hint,
        tooltip::Position::Right,
    ))
    .height(CARD);
    let Some(menu) = l.menu else {
        return face.into();
    };
    let pin = l.pin.map(|(on, msg)| {
        let hint = if on { "Sabitlemeyi kaldır" } else { "Sabitle" };
        row_button("pin", hint, msg, c)
    });
    let shelf = l.shelf.map(|(away, msg)| match away {
        true => row_button("restore", "Arşivden çıkar", msg, c),
        false => row_button("archive", "Arşivle", msg, c),
    });
    let more = row_button("more", "Sohbet menüsü", menu.clone(), c);
    // Only cover the end of the title. Leave the status and its click target
    // visible, even when an approval arrives under a stationary pointer.
    let dots = container(row![pin, shelf, more])
        .padding([1, 2])
        .style(move |_| surface(c.layer, c.edge, 7.));
    let dots = container(dots)
        .align_right(Fill)
        .padding(Padding::ZERO.right(3).top(1));
    mouse_area(hover(face, dots)).on_right_press(menu).into()
}

/// The heading of a section. Its height is part of the scroll arithmetic.
pub(crate) fn heading<'a>(name: impl Into<String>, c: Ink) -> El<'a> {
    container(
        row![
            fit::fit(name)
                .size(12.)
                .font(weight(Weight::Semibold))
                .color(c.muted),
            line(c)
        ]
        .spacing(10)
        .align_y(Center),
    )
    .padding(Padding::ZERO.left(9).right(9).bottom(6))
    .align_bottom(HEADER)
    .into()
}

impl Tab {
    /// When the chat was last used, None before its first dated message.
    pub(crate) fn last_used(&self) -> Option<i64> {
        self.docs.iter().rev().find_map(|d| {
            d.attempt
                .as_ref()
                .and_then(|a| a.ended.or(a.started))
                .or(d.at)
        })
    }
    /// It has something for the user: a question, a plan, an answer or a failure
    /// that was not seen yet.
    pub(crate) fn calls(&self) -> bool {
        self.fresh || self.unread || self.stands_still()
    }
    /// Nothing goes on in it until the user says something.
    fn stands_still(&self) -> bool {
        self.wants().is_some() || self.proposed().is_some() || self.overdue()
    }
    /// Its name in the list. One that was only begun to be written is called by that.
    fn listed(&self) -> String {
        if self.named || !self.welcome() {
            return self.title.clone();
        }
        let words = self.draft.text();
        if words.trim().is_empty() {
            self.title.clone()
        } else {
            huddlemux_core::naming::of(&words)
        }
    }
    /// What the list says about an open chat, None when its age is enough.
    pub(crate) fn standing(&self, c: Ink) -> Option<Standing> {
        let failure = || {
            let a = self.docs.last()?.attempt.as_ref()?;
            a.failure.as_ref().map(|f| f.kind)
        };
        if let Some(want) = self.wants() {
            Some(Standing::new(want.sign(), want.state(), c.gold))
        } else if self.busy || self.runs_there() {
            let there = || self.open_attempt().map_or(0, |a| a.seconds());
            let seconds = self.start.map_or_else(there, |t| t.elapsed().as_secs());
            let words = format!("Çalışıyor {}", time::elapsed(seconds));
            let tone = c.provider(self.chat.connection.provider());
            Some(Standing::new(LAMP, words, tone))
        } else if self.makes() {
            let tone = c.provider(self.chat.connection.provider());
            let words = match self.brings() {
                true => "Dosya gönderiliyor",
                false => "Kopya hazırlanıyor",
            };
            Some(Standing::new(LAMP, words, tone))
        } else if let Some(words) = self.due_words() {
            let tone = if self.overdue() { c.gold } else { c.muted };
            Some(Standing::new("clock", words, tone))
        } else if self.unread {
            let reason = match failure() {
                Some(Kind::Quota) => "Kota doldu",
                Some(Kind::Limit) => "Sınıra takıldı",
                Some(Kind::Login) => "Giriş gerekli",
                Some(Kind::Missing) => "Program yok",
                _ => "Hata",
            };
            Some(Standing::new("warn", reason, c.red))
        } else if self.proposed().is_some() {
            Some(Standing::new(Want::Plan.sign(), "Plan hazır", c.gold))
        } else if let Some(words) = self.ready_words() {
            Some(Standing::new("check", words, c.success))
        } else if let Some(words) = self.after_words() {
            let tone = c.provider(self.chat.connection.provider());
            Some(Standing::new(LAMP, words, tone))
        } else if let Some(words) = self.job_words() {
            Some(match self.fresh {
                true => Standing::new("check", words, c.success),
                false => Standing::new(LAMP, words, c.provider(self.chat.connection.provider())),
            })
        } else if self.fresh {
            Some(Standing::new("check", "Yanıt hazır", c.success))
        } else if self.docs.is_empty() && self.chat.id.is_none() {
            Some(Standing::plain("Taslak", c))
        } else {
            None
        }
    }
}

impl App {
    /// One lookup per archive record. Index only the small set of open sessions,
    /// preserving the first match when providers return duplicate records.
    pub(crate) fn tab_records(&self) -> Vec<Option<usize>> {
        fn identity<'a>(
            chat: &'a huddlemux_core::chat::Chat,
            id: Option<&'a str>,
        ) -> Option<(huddlemux_core::connection::Connection, &'a Path, &'a str)> {
            Some((chat.connection, &chat.cwd, id?))
        }
        let mut wanted: HashMap<_, Option<usize>> = self
            .tabs
            .iter()
            .filter_map(|t| Some((identity(&t.chat, t.listed_id())?, None)))
            .collect();
        let mut remaining = wanted.len();
        for (i, row) in self.library.rows.iter().enumerate() {
            if remaining == 0 {
                break;
            }
            if let Some(slot) =
                identity(&row.chat, row.chat.id.as_deref()).and_then(|id| wanted.get_mut(&id))
                && slot.is_none()
            {
                *slot = Some(i);
                remaining -= 1;
            }
        }
        self.tabs
            .iter()
            .map(|tab| identity(&tab.chat, tab.listed_id()).and_then(|id| wanted[&id]))
            .collect()
    }

    /// Rebuilds the list after a scan, a change of state or a new filter.
    pub(crate) fn arrange(&mut self) {
        let now = time::now();
        self.settle_logs(now);
        let current = self.current().id;
        let mut taken = vec![false; self.library.rows.len()];
        let (mut chats, mut who) = (Vec::new(), Vec::new());
        for (t, record) in self.tabs.iter().zip(self.tab_records()) {
            if let Some(i) = record {
                taken[i] = true;
            }
            let active = t.at_work() || self.works_there(t) || t.awaits_user();
            // The list of one project shows these of other projects too.
            let shown = active || t.stands_still() || t.id == current;
            let started = t.chat.id.is_some() || !t.docs.is_empty() || active;
            let left_behind = || {
                t.worker.is_some()
                    || !t.followups.queue.rows().is_empty()
                    || t.laden()
                    || t.draft.lines().any(|line| !line.text.trim().is_empty())
            };
            if !(started || t.id != current && left_behind())
                || !(shown || self.in_scope(&t.chat.cwd, t.ssh.is_some()))
            {
                continue;
            }
            // It would stand under "şimdi" and jump away a moment later.
            if self.scanning && t.id != current && self.keep.dateless(t.id) {
                continue;
            }
            let record = record.map(|i| (i, &self.library.rows[i]));
            let last = t.last_used().max(record.map(|(_, r)| r.last));
            let key = notes::key(&t.chat).filter(|_| t.ssh.is_none());
            let logged = key.as_ref().and_then(|key| self.live.last(key));
            let away = key.as_ref();
            chats.push((
                ArchiveRow::Open(t.id, record.map(|(i, _)| i)),
                Spot {
                    active,
                    waiting: t.awaits_user(),
                    pinned: self
                        .pinned_as(
                            Some(t),
                            record.map(|(_, r)| &r.key).or(key.as_ref()).map(|k| &**k),
                        )
                        .is_some(),
                    away: away.is_some_and(|k| self.notes.away(k, last.unwrap_or(now))),
                    last: last.max(logged).unwrap_or(now),
                    rank: 0,
                },
            ));
            if active {
                who.push((Some(t.id), key));
            }
        }
        let sources = self.handoff_sources(self.library.rows.iter().enumerate().map(|(i, r)| {
            let now = taken[i] || self.live.works(&r.key);
            let last = r.last.max(self.live.last(&r.key).unwrap_or(0));
            (r.key.as_str(), if now { i64::MAX } else { last })
        }));
        for (i, r) in self.library.rows.iter().enumerate() {
            if !taken[i] && self.in_scope(&r.chat.cwd, false) {
                let works = self.live.works(&r.key);
                if !works && sources.contains(r.key.as_str()) {
                    continue;
                }
                // A script can have a dozen at work. They stay in their folder.
                let active = works && !self.automatic(&r.key);
                chats.push((
                    ArchiveRow::Session(i),
                    Spot {
                        active,
                        waiting: false,
                        pinned: self.pinned_as(None, Some(&r.key)).is_some(),
                        away: self.notes.away(&r.key, r.last),
                        last: r.last.max(self.live.last(&r.key).unwrap_or(0)),
                        rank: 0,
                    },
                ));
                if active {
                    who.push((None, Some(r.key.clone())))
                }
            }
        }
        let works = |(_, spot): &&mut (ArchiveRow, Spot)| spot.active;
        let ranks = self.live.ranks(&who);
        for ((_, spot), rank) in chats.iter_mut().filter(works).zip(ranks) {
            spot.rank = rank
        }
        // Whatever the list is narrowed to, these say something.
        let closed = self.library.rows.iter().enumerate();
        let closed = closed.filter(|(i, r)| {
            let news = || self.notes.later(&r.key) && !self.automatic(&r.key);
            let later = || news() && !self.notes.away(&r.key, r.last);
            !taken[*i] && (self.live.works(&r.key) || later())
        });
        let closed = closed.map(|(i, _)| i).collect();
        self.waiting_kept(closed);
        self.groups.clear();
        let (chats, folders) = filed(chats, |row| self.folder_of(row));
        self.rows = if self.prefs.grouped && self.prefs.scope.is_none() {
            let home = |row: &ArchiveRow| {
                let tab = |id: u64| self.tabs.iter().find(|t| t.id == id);
                let dir = match *row {
                    ArchiveRow::Open(id, _) => tab(id).map(|t| &t.chat.cwd),
                    ArchiveRow::Session(i) => self.library.rows.get(i).map(|r| &r.chat.cwd),
                    _ => None,
                };
                dir.map_or_else(Default::default, |dir| self.home_of(dir).to_owned())
            };
            let chats = chats.into_iter().map(|(row, spot)| {
                let home = home(&row);
                (row, spot, home)
            });
            let shown = |dir: &Path| Shown {
                folded: self.prefs.folded.iter().any(|d| d == dir),
                whole: self.whole.iter().any(|d| d == dir),
            };
            let (rows, groups) = by_project(chats.collect(), now, self.shelf, shown);
            self.groups = groups;
            rows
        } else {
            arrange(chats, now, self.shelf)
        };
        let closed = &self.prefs.closed;
        with_folders(&mut self.rows, &mut self.groups, folders, closed);
        self.archive_heights.rebuild(
            self.rows
                .iter()
                .map(|row| if row.chat() { CARD } else { HEADER }),
        );
        self.keep_picked()
    }
    fn in_scope(&self, dir: &Path, remote: bool) -> bool {
        self.prefs
            .scope
            .as_deref()
            .is_none_or(|only| !remote && (only == dir || only == self.home_of(dir)))
    }
    /// Changes when a row would move or read differently. The list is only
    /// rebuilt then, not with every streamed word.
    pub(crate) fn standing_key(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        for t in &self.tabs {
            (t.id, t.busy, t.awaits_user(), t.unread, t.fresh).hash(&mut h);
            (t.runs_there(), t.proposed(), t.overdue()).hash(&mut h);
            (t.docs.is_empty(), t.makes(), &t.title, &t.chat.id).hash(&mut h);
            (t.how(), t.runs_jobs()).hash(&mut h);
        }
        h.finish()
    }

    pub fn sidebar(&self, c: Ink) -> El<'_> {
        // Reserve space for both controls when the native title bar is absent.
        let name: El = if self.list_width() < if self.extra.bar.on { 236. } else { 276. } {
            space().width(Fill).into()
        } else {
            fit::own("Huddlemux")
                .size(17.)
                .font(weight(Weight::Semibold))
                .width(Fill)
                .color(c.fg)
                .into()
        };
        let brand = row![
            glyph("mark", c.copper, 22.),
            name,
            crate::navigation::search_tool(c),
            // The bar on top has it as well.
            (!self.extra.bar.on).then(|| tool(
                "panel",
                Do::Sidebar.hint("Listeyi gizle"),
                Msg::ToggleLeft,
                c
            ))
        ]
        .height(BRAND_H)
        .spacing(if self.list_width() < 248. { 4 } else { 8 })
        .align_y(Center)
        .padding(Padding::ZERO.left(9));
        let destination = |sign, label: &'static str, page| {
            let msg = Msg::Page(page);
            if self.list_width() >= 266. {
                return entry(sign, label, msg, false, c);
            }
            let face = row![icon(sign, c.muted), small(label, c.fg)]
                .spacing(6)
                .align_y(Center);
            let item = button(container(face).center_y(ROW).width(Fill))
                .padding([0, 4])
                .style(|theme, status| control(theme, status, false))
                .on_press(msg.clone());
            focusable(item.into(), msg)
        };
        let foot = row![
            destination("settings", "Ayarlar", Page::Settings),
            destination("bars", "Kullanım", Page::Usage)
        ]
        .height(FOOT_H)
        .spacing(4)
        .align_y(Center);
        let list = if self.current().ssh.is_some() {
            self.ssh_archive(c)
        } else {
            self.recent(c)
        };
        let above = column![
            brand,
            self.place_card(c),
            self.new_chat(c),
            self.picked_bar(c).unwrap_or_else(|| self.scope_bar(c))
        ];
        let tools = crate::navigation::choice(
            icon("tools", c.muted),
            "Araçlar",
            "",
            Some(keys("/tools", c)),
            Some(crate::suite::Act::Open(crate::suite::DialogKind::Hub).into()),
            c,
        );
        // The search window still finds them.
        let tools = (!self.prefs.simple).then_some(tools);
        let below = column![self.ssh_dock(c), line(c), tools, foot];
        let clear = Padding::ZERO.right(SCROLL_LANE);
        container(column![above.padding(clear), list, below.padding(clear)])
            .padding(Padding::ZERO.left(INSET))
            .width(
                self.list_width()
                    - if self.width >= 990. {
                        crate::panel::HANDLE
                    } else {
                        0.
                    },
            )
            .height(Fill)
            .style(move |_| surface(c.panel, Color::TRANSPARENT, 0.))
            .into()
    }
    fn new_chat(&self, c: Ink) -> El<'_> {
        let msg = Msg::New(self.new_partner());
        let face = button(
            row![
                icon("plus", c.mint),
                fit::fit("Yeni sohbet")
                    .font(weight(Weight::Semibold))
                    .width(Fill),
                keys(Do::NewChat.combo(), c)
            ]
            .spacing(8)
            .align_y(Center)
            .height(Fill),
        )
        .width(Fill)
        .height(NEW_H)
        .padding([0, 9])
        .style(|theme, status| {
            let c = colors(theme);
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(if hot { c.active } else { c.layer }.into()),
                text_color: c.fg,
                border: Border::default().rounded(RADIUS).width(1).color(if hot {
                    c.strong
                } else {
                    c.edge
                }),
                ..Default::default()
            }
        })
        .on_press(msg.clone());
        focusable(face.into(), msg)
    }
    /// The name of what is listed. It opens the menu that changes it.
    fn scope_bar(&self, c: Ink) -> El<'_> {
        let (name, hint) = if let Some(l) = self.ssh_link() {
            let dir = l.dir.rsplit(['/', '\\']).next().unwrap_or(&l.dir);
            (fit::raw(dir), format!("{}\n{}", l.profile.name, l.place()))
        } else if let Some(dir) = &self.prefs.scope {
            (fit::raw(local_label(dir)), dir.display().to_string())
        } else {
            (fit::fit("Tüm projeler"), "Listelenen projeyi seç".into())
        };
        let open = self.projects;
        let msg = match self.current().ssh.is_some() {
            true => places::Act::Open(Anchor::List).into(),
            false => Msg::Projects,
        };
        let face = button(
            row![
                name.width(Fill)
                    .size(13.)
                    .font(weight(Weight::Semibold))
                    .color(if open { c.mint } else { c.fg }),
                glyph("down", c.muted, 14.)
            ]
            .spacing(5)
            .align_y(Center),
        )
        .padding([6, 9])
        .style(move |t, s| control(t, s, open))
        .on_press(msg.clone());
        let face = container(focusable(face.into(), msg)).id(Anchor::List.name());
        row![
            tip(face, hint, tooltip::Position::Right),
            // A folder is chosen on this computer.
            self.current()
                .ssh
                .is_none()
                .then(|| tool("folder-plus", "Klasör aç", Msg::Choose, c))
        ]
        .height(SCOPE_H)
        .align_y(Center)
        .into()
    }

    fn recent(&self, c: Ink) -> El<'_> {
        if self.rows.is_empty() {
            return self.no_chats(c);
        }
        let now = time::now();
        let (range, before, after) =
            self.archive_heights
                .window(self.archive_offset, self.height, false);
        let mut y = LIST_TOP + before - self.archive_offset;
        let mut list = Column::new()
            .width(Fill)
            .padding(Padding::ZERO.right(SCROLL_LANE));
        if before > 0. {
            list = list.push(space().height(before))
        }
        let numbers = self.numbers.shown && self.heeds(&Msg::Nth(0));
        let above = &self.rows[..range.start];
        let mut nth = if numbers {
            above.iter().filter(|r| r.chat()).take(9).count()
        } else {
            0
        };
        // Look up a heading above the viewport once per frame, not once per row.
        let grouped = self.prefs.grouped && self.prefs.scope.is_none();
        let mut project = grouped && under_project(above);
        for item in &self.rows[range] {
            if item.chat() {
                nth += 1;
            } else {
                project = grouped && matches!(item, ArchiveRow::Project(_));
            }
            if let ArchiveRow::Group(name) = item {
                list = list.push(heading(*name, c));
                y += HEADER;
                continue;
            }
            let between = match *item {
                ArchiveRow::Shelf(n) => Some(self.shelf_row(n, c)),
                ArchiveRow::Project(i) => Some(self.project_row(i, c)),
                ArchiveRow::More(i, n) => Some(self.more_row(i, n, c)),
                _ => None,
            };
            if let Some(row) = between {
                list = list.push(row);
                y += HEADER;
                continue;
            }
            if let Some(field) = self.name_row(*item, c) {
                list = list.push(field);
                y += CARD;
                continue;
            }
            list = list.push(match self.line_at(*item, y, now, c, project) {
                Some(line) => {
                    let number = (numbers && nth <= 9).then_some(nth);
                    chat_row(Line { number, ..line }, c)
                }
                None => space().height(CARD).into(),
            });
            y += CARD;
        }
        list = list.push(space().height(after));
        if !self.library.warning.is_empty() {
            list = list.push(container(small(&self.library.warning, c.gold)).padding(9))
        }
        let list = scroll(list)
            .height(Fill)
            .id("recent")
            .on_scroll(|v| Msg::ArchiveScroll(v.absolute_offset().y));
        crate::smooth::smooth(list, self.moves())
    }
    /// Chats that were put away, folded into one line.
    fn shelf_row(&self, chats: usize, c: Ink) -> El<'_> {
        fold("Arşiv", chats, self.shelf, Act::Shelf.into(), c)
    }
    /// A project over its chats. The plus begins a new one there.
    fn project_row(&self, i: usize, c: Ink) -> El<'_> {
        let Some(g) = self.groups.get(i) else {
            return space().height(HEADER).into();
        };
        if g.made {
            let name = g.dir.to_string_lossy().into_owned();
            let msg = Act::Close(name.clone()).into();
            return fold(name, g.chats, g.open, msg, c);
        }
        let face = fold(
            local_label(&g.dir),
            g.chats,
            g.open,
            Act::Fold(g.dir.clone()).into(),
            c,
        );
        let hint = g.dir.display().to_string();
        with_plus(face, hint, Msg::Project(Some(g.dir.clone())), c)
    }
    /// The rest of a long project.
    fn more_row(&self, i: usize, chats: usize, c: Ink) -> El<'_> {
        let Some(g) = self.groups.get(i) else {
            return space().height(HEADER).into();
        };
        more_line(chats, Act::Whole(g.dir.clone()).into(), c)
    }
    /// The row of the chat that is getting a name.
    fn name_row(&self, item: ArchiveRow, c: Ink) -> Option<El<'_>> {
        let naming = self.naming.as_ref().filter(|n| !n.here)?;
        let (tab, row) = match item {
            ArchiveRow::Open(id, row) => (Some(id), row),
            ArchiveRow::Session(row) => (None, Some(row)),
            _ => return None,
        };
        let key = self.key_of(Which { tab, row });
        let same =
            naming.tab.is_some() && naming.tab == tab || naming.key.is_some() && naming.key == key;
        if !same {
            return None;
        }
        let chat = tab
            .and_then(|id| self.tabs.iter().find(|t| t.id == id))
            .map(|t| &t.chat)
            .or_else(|| row.and_then(|i| self.library.rows.get(i)).map(|r| &r.chat))?;
        Some(name_card(naming, chat.connection.provider(), c))
    }
    pub(crate) fn recent_line(&self, item: ArchiveRow, y: f32, now: i64, c: Ink) -> Option<Line> {
        let project = self.prefs.grouped
            && self.prefs.scope.is_none()
            && self
                .rows
                .iter()
                .position(|r| *r == item)
                .is_some_and(|at| under_project(&self.rows[..at]));
        self.line_at(item, y, now, c, project)
    }
    fn line_at(
        &self,
        item: ArchiveRow,
        y: f32,
        now: i64,
        c: Ink,
        under_project: bool,
    ) -> Option<Line> {
        let (open, index) = match item {
            ArchiveRow::Open(id, i) => (Some(id), i),
            ArchiveRow::Session(i) => (None, Some(i)),
            _ => return None,
        };
        let tab = open.and_then(|id| self.tabs.iter().find(|t| t.id == id));
        let record = index.and_then(|i| self.library.rows.get(i));
        let (title, chat, msg) = match (tab, record, index) {
            (Some(t), ..) => (t.listed(), &t.chat, Msg::Focus(t.id)),
            (None, Some(r), Some(i)) => (r.title.clone(), &r.chat, Msg::Open(i)),
            _ => return None,
        };
        let home = self.home_of(&chat.cwd);
        let project = match tab {
            Some(t) if t.ssh.is_some() => self.project_name(t),
            _ => local_label(home),
        };
        let key = self.key_of(Which {
            tab: open,
            row: index,
        });
        let picked = key.as_ref().is_some_and(|key| self.picked.has(key));
        // While one of the keys is held, a press chooses the chat.
        let choose = self
            .picked
            .picks()
            .and_then(|range| key.clone().map(|key| (key, range)));
        let msg = choose.map_or(msg, |(key, range)| Act::Pick(key, range).into());
        let last = tab
            .and_then(Tab::last_used)
            .max(record.map(|r| r.last))
            .max(key.as_ref().and_then(|key| self.live.last(key)))
            .unwrap_or(now);
        let runs = match (tab, &key) {
            (Some(t), _) => self.works_there(t),
            (None, key) => key.as_ref().is_some_and(|key| self.live.runs(key)),
        };
        let provider = chat.connection.provider();
        let runs = runs.then(|| Standing::new(LAMP, "Çalışıyor", c.provider(provider)));
        // Its sub-agents go on after the answer, in a chat that is not open here.
        let crew = key.as_ref().filter(|_| tab.is_none());
        let crew = crew.and_then(|key| self.live.crew(key));
        let runs = runs.or_else(|| crew.map(|crew| crew.standing(provider, c)));
        let tint = key.as_ref().map_or(0, |key| self.notes.tint(key));
        let tint = crate::labels::tone(tint);
        let later = key.as_ref().is_some_and(|key| self.notes.later(key));
        let state = tab
            .and_then(|t| t.standing(c))
            .or(runs)
            .or_else(|| later.then(|| Standing::new(LAMP, "Okunmadı", c.fg)))
            .unwrap_or_else(|| Standing::plain(when(last, now), c));
        let far = tab.and_then(|t| t.ssh.as_ref());
        let link = far.and_then(|far| self.ssh.links.get(&far.space));
        let apart = far.is_none() && self.is_copy(&chat.cwd);
        let folder = match link {
            Some(l) => format!("{}: {}", l.profile.name, l.place()),
            None if apart => format!("Kendi kopyasında: {}", chat.cwd.display()),
            None => chat.cwd.display().to_string(),
        };
        let hint = format!("{title}\n{} · {project}\n{folder}", chat.connection);
        // The name of the listed project stands over the list. One that runs in
        // another project is listed as well.
        let listed = self.prefs.scope.as_deref() == Some(home);
        let listed = far.is_none() && (listed || under_project);
        let menu = Popup::Row(open, index, y.min(self.height - ROW_MENU_H).max(12.) as u32);
        let which = Which {
            tab: open,
            row: index,
        };
        let at_work = tab.is_some_and(|t| t.at_work() || t.waiting());
        let mark = key.or_else(|| self.far_key(tab?));
        let route = self.handoff_label(tab, mark.as_deref(), chat.connection);
        Some(Line {
            pin: self.pin_act(tab, mark.as_deref()),
            shelf: mark
                .filter(|_| !at_work)
                .map(|key| match self.shelved(&key, last) {
                    true => (true, Act::BringBack(key).into()),
                    false => (false, Act::PutAway(which).into()),
                }),
            provider: chat.connection.provider(),
            title,
            place: if let Some(route) = route {
                if listed {
                    route
                } else {
                    format!("{route} · {project}")
                }
            } else if listed && apart {
                self.copy_name(&chat.cwd)
            } else if listed {
                short_name(chat.connection).into()
            } else {
                project
            },
            apart,
            state,
            fresh: later || tab.is_some_and(Tab::calls),
            current: open == Some(self.current().id),
            picked,
            number: None,
            tint,
            hint,
            open: msg,
            menu: Some(Msg::Popup(Some(menu))),
        })
    }
    /// The chats that run somewhere else or have something for the user, the ones
    /// that wait on top. A list that holds only one project of another computer
    /// would hide them.
    pub(crate) fn elsewhere(&self, c: Ink) -> Vec<Line> {
        let space = |t: &Tab| t.ssh.as_ref().map(|s| s.space.clone());
        let here = space(self.current());
        let other = |t: &&Tab| space(t) != here && !self.on_shelf(t) && t.how().is_some();
        let mut tabs: Vec<_> = self.tabs.iter().filter(other).collect();
        tabs.sort_by_key(|t| t.how());
        let now = time::now();
        let line = |t: &Tab| {
            let line = self.recent_line(ArchiveRow::Open(t.id, None), 0., now, c)?;
            Some(Line {
                place: if t.ssh.is_some() {
                    self.project_name(t)
                } else {
                    local_label(self.home_of(&t.chat.cwd))
                },
                pin: None,
                shelf: None,
                menu: None,
                ..line
            })
        };
        tabs.into_iter().filter_map(line).collect()
    }
    /// What can be done with a chat. `here`: it is the open one, and the menu
    /// belongs to the bar over it.
    pub(crate) fn row_menu(&self, which: Which, here: bool, c: Ink) -> Column<'_, Msg> {
        let tab = which
            .tab
            .and_then(|id| self.tabs.iter().find(|t| t.id == id));
        let record = which.row.and_then(|i| self.library.rows.get(i));
        let mut items = Column::new().spacing(1);
        let Some(chat) = tab.map(|t| &t.chat).or(record.map(|r| &r.chat)) else {
            return items;
        };
        let at_work = tab.is_some_and(|t| t.at_work() || t.waiting());
        let key = self.key_of(which);
        items = items.push(if here {
            let msg = Act::NameThis.into();
            order("rename", "Yeniden adlandır", Do::Rename, msg, c)
        } else {
            let msg = Act::Name(which).into();
            entry("rename", "Yeniden adlandır", msg, false, c)
        });
        if let Some(key) = self.label_key(which) {
            items = items.push(self.pin_row(tab, key, c))
        }
        if let (Some(i), Some(_)) = (which.row, record.filter(|r| r.chat.remote.is_some())) {
            let msg = Msg::Open(i);
            items = items.push(entry("pull", "Geçmişi yüklemek için aç", msg, false, c))
        }
        let open = tab.is_some_and(|t| t.id == self.current().id);
        if let Some(key) = key.as_ref().filter(|_| !open && !at_work) {
            let new = tab.is_some_and(|t| t.fresh || t.unread);
            let (sign, name, on) = match new || self.notes.later(key) {
                true => ("check", "Okundu yap", false),
                false => ("dot", "Okunmadı yap", true),
            };
            items = items.push(entry(sign, name, Act::Later(which, on).into(), false, c))
        }
        if let Some(key) = self.label_key(which).filter(|_| !at_work) {
            let last = tab
                .and_then(Tab::last_used)
                .max(record.map(|r| r.last))
                .unwrap_or(0);
            items = items.push(if self.shelved(&key, last) {
                let msg = Act::BringBack(key).into();
                entry("restore", "Arşivden çıkar", msg, false, c)
            } else {
                let msg = Act::PutAway(which).into();
                entry("archive", "Arşivle", msg, false, c)
            })
        }
        if self.label_key(which).is_some() {
            let msg = crate::labels::Act::Open(which).into();
            items = items.push(entry("folder", crate::labels::TITLE, msg, false, c))
        }
        if !here && !open {
            let msg = crate::pair::Act::Open(which).into();
            items = items.push(entry("aside", crate::pair::TITLE, msg, false, c))
        }
        if let Some(row) = self.window_row(which, c) {
            items = items.push(row)
        }
        items = items.push(line(c));
        let home = self.home_of(&chat.cwd);
        let dir = chat.cwd.display().to_string();
        items = items
            .push(entry(
                "folder",
                "Klasörü göster",
                Act::Folder(chat.cwd.clone()).into(),
                false,
                c,
            ))
            .push(entry(
                "copy",
                "Klasör yolunu kopyala",
                Act::Copy("Klasör yolu", dir).into(),
                false,
                c,
            ));
        if let Some(id) = chat.id.clone().filter(|_| !chat.connection.api()) {
            let msg = Act::Copy("Oturum kimliği", id).into();
            items = items.push(entry("copy", "Oturum kimliğini kopyala", msg, false, c))
        }
        if here && self.no_rival().is_none() {
            let msg = crate::pair::Act::Ask.into();
            items = items.push(entry("agent", self.rival_title(), msg, false, c))
        }
        if here {
            let msg = crate::timed::Act::Open.into();
            items = items.push(entry("clock", crate::timed::TITLE, msg, false, c))
        }
        if here && self.no_rounds().is_none() && self.current().rounds.is_none() {
            let msg = crate::rounds::Act::Open.into();
            items = items.push(entry("refresh", crate::rounds::TITLE, msg, false, c))
        }
        if !at_work && self.goes_on(which) {
            let msg = onward::Do::Ask(Some(which)).into();
            items = items.push(entry(crate::apart::SIGN, onward::TITLE, msg, false, c))
        }
        let copy = home != chat.cwd && tab.is_none_or(|t| t.ssh.is_none());
        if copy && !at_work && !self.copy_gone(&chat.cwd) {
            let msg = crate::apart::Act::Clear(chat.cwd.clone()).into();
            items = items.push(entry("trash", "Kopyayı kaldır…", msg, false, c))
        }
        if let Some(msg) = self.far_leaves(tab).filter(|_| !at_work) {
            items = items.push(entry("trash", "Kopyayı kaldır…", msg, false, c))
        }
        if let Some(id) = which.tab {
            let name = if at_work {
                "Durdur ve kapat"
            } else {
                "Sohbeti kapat"
            };
            let msg = Msg::Close(id);
            items = items.push(line(c)).push(if here {
                order("close", name, Do::CloseChat, msg, c)
            } else {
                entry("close", name, msg, false, c)
            })
        }
        items
    }
    pub(crate) fn pin_row(&self, tab: Option<&Tab>, key: String, c: Ink) -> El<'_> {
        let pin = self.pinned_as(tab, Some(&key));
        let name = match pin {
            Some(_) => "Sabitlemeyi kaldır",
            None => "Sabitle",
        };
        entry("pin", name, Act::Pin(pin.unwrap_or(key)).into(), false, c)
    }
    /// How the list stands, and a way to clear it up.
    fn sorting(&self, c: Ink) -> Column<'_, Msg> {
        let mut items = Column::new().spacing(1).push(line(c));
        if self.prefs.scope.is_none() {
            let by = |sign, name, on: bool| {
                let msg = Act::Group(on).into();
                choice(sign, name, String::new(), msg, self.prefs.grouped == on, c)
            };
            items = items
                .push(by("clock", "Zamana göre sırala", false))
                .push(by("folder", "Projeye göre grupla", true))
        }
        let old = self.old_chats().len();
        if old > 0 {
            let words = "30 günden eskileri arşivle";
            let msg = Act::PutOldAway.into();
            items = items.push(choice("archive", words, old.to_string(), msg, false, c))
        }
        items
    }
    fn no_chats(&self, c: Ink) -> El<'_> {
        let mut body = Column::new().spacing(10);
        if self.scanning {
            body = body.push(small("Geçmiş okunuyor…", c.muted))
        } else if self.prefs.scope.is_some() {
            body = body
                .push(small("Bu projede henüz sohbet yok.", c.muted))
                .push(press(
                    "Tüm projeleri göster",
                    Look::Outline,
                    Some(Msg::Only(None)),
                ))
        } else {
            body = body
                .push(small(
                    "Henüz sohbet yok. Bir proje klasörü aç ve ilk mesajını yaz.",
                    c.muted,
                ))
                .push(press("Klasör aç", Look::Outline, Some(Msg::Choose)))
        }
        if !self.library.warning.is_empty() {
            body = body.push(small(&self.library.warning, c.gold))
        }
        container(body).padding([8, 9]).height(Fill).into()
    }

    /// Folders that have chats: name, how many, and the last use.
    pub(crate) fn known_projects(&self) -> Vec<(&Path, usize, i64)> {
        let mut found: HashMap<&Path, (usize, i64)> = HashMap::new();
        for r in &self.library.rows {
            let known = found.entry(self.home_of(&r.chat.cwd)).or_default();
            *known = (known.0 + 1, known.1.max(r.last));
        }
        for dir in &self.prefs.recent {
            found.entry(self.home_of(dir)).or_default();
        }
        let mut list: Vec<_> = found.into_iter().map(|(d, (n, at))| (d, n, at)).collect();
        list.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
        list
    }
    pub(crate) fn project_menu(&self, c: Ink) -> El<'_> {
        let only = self.prefs.scope.as_deref();
        let remote = self.current().ssh.is_some();
        let mut items = Column::new().spacing(1);
        if remote {
            // What is there comes first.
            items = self.computers(c)
        }
        if remote && !self.is_far() {
            items = items
                .push(line(c))
                .push(heading("Bu bilgisayardaki projeler", c))
        }
        if !self.is_far() {
            items = items.push(choice(
                "chat",
                "Tüm projeler",
                self.library.rows.len().to_string(),
                Msg::Only(None),
                !remote && only.is_none(),
                c,
            ))
        }
        if !self.is_far() {
            items = items.push(entry(
                "search",
                "Tüm projelerde filtrele…",
                crate::palette::Move::Open(crate::palette::Level::Filter, String::new()).into(),
                false,
                c,
            ));
        }
        let here = self.known_projects().into_iter().filter(|_| !self.is_far());
        for (dir, chats, _) in here.take(PROJECTS) {
            items = items.push(tip(
                choice(
                    "folder",
                    local_label(dir),
                    if chats > 0 {
                        chats.to_string()
                    } else {
                        String::new()
                    },
                    Msg::Only(Some(dir.to_owned())),
                    !remote && only == Some(dir),
                    c,
                ),
                dir.display().to_string(),
                tooltip::Position::Right,
            ))
        }
        if !remote {
            items = items
                .push(entry(
                    "chat",
                    crate::free::TITLE,
                    crate::free::Act::Begin.into(),
                    false,
                    c,
                ))
                .push(entry("folder-plus", "Klasör aç…", Msg::Choose, false, c));
            items = items.push(self.sorting(c));
            items = items.push(line(c)).push(self.computers(c))
        }
        let top = LIST_TOP + self.place_height();
        let body = scroll(items)
            .id(crate::navigation::MENU_LIST)
            .height(iced::Length::Shrink);
        container(card(
            container(body).max_height((self.height - top - 28.).max(ROW)),
            300.,
            c,
        ))
        .padding(Padding::ZERO.top(top - 4.).left(INSET))
        .into()
    }
}
/// A line of the list that hides the chats under it, or shows them.
/// The field for a new name in the place of a row.
pub(crate) fn name_card(naming: &act::Naming, provider: Provider, c: Ink) -> El<'_> {
    let field = bare_field("Sohbetin adı", &naming.text)
        .id(FIELD)
        .padding(0)
        .on_input(|s| Act::Typed(s).into())
        .on_submit(Act::Named.into());
    let body = row![
        container(mark(provider, MARK, c)).padding(Padding::ZERO.top(1)),
        column![field, small("Enter kaydeder, Esc vazgeçer", c.muted)]
            .spacing(3)
            .width(Fill)
    ]
    .spacing(9);
    let card = container(body)
        .width(Fill)
        .height(CARD - 2.)
        .padding([7, 9])
        .style(move |_| surface(c.sunken, c.strong, RADIUS));
    container(card).height(CARD).into()
}
pub(crate) fn fold<'a>(
    name: impl Into<String>,
    chats: usize,
    open: bool,
    msg: Msg,
    c: Ink,
) -> El<'a> {
    // A project row has a floating new-chat button at the right edge.
    let right = if matches!(msg, Msg::Act(Act::Fold(_))) {
        35.
    } else {
        9.
    };
    let name = if matches!(msg, Msg::Act(Act::Fold(_))) {
        fit::raw(name)
    } else {
        fit::own(name)
    }
    .width(Fill)
    .size(12.)
    .font(weight(Weight::Semibold));
    let face = button(
        row![
            glyph(if open { "down" } else { "next" }, c.muted, 14.),
            name.color(if open { c.fg } else { c.muted }),
            (chats > 0).then(|| small(chats.to_string(), c.muted))
        ]
        .spacing(6)
        .align_y(Center)
        .height(Fill),
    )
    .width(Fill)
    .height(HEADER - 4.)
    .padding(Padding::ZERO.left(9).right(right))
    .style(|theme, status| button::Style {
        text_color: colors(theme).muted,
        ..control(theme, status, false)
    })
    .on_press(msg.clone());
    container(focusable(face.into(), msg))
        .height(HEADER)
        .align_bottom(HEADER)
        .into()
}
/// The name of a project with a button under the pointer that begins a chat there.
pub(crate) fn with_plus<'a>(face: El<'a>, hint: String, new: Msg, c: Ink) -> El<'a> {
    let face = tip(face, hint, tooltip::Position::Right);
    let plus = button(container(icon("plus", c.fg)).center(24))
        .padding(0)
        .on_press(new)
        .style(|theme, status| button::Style {
            background: Some(colors(theme).layer.into()),
            ..control(theme, status, false)
        });
    let plus = tip(plus, "Bu projede yeni sohbet", tooltip::Position::Right);
    let plus = container(plus)
        .align_right(Fill)
        .align_bottom(HEADER)
        .padding(Padding::ZERO.right(5).bottom(2));
    hover(face, plus)
}
/// The rest of a long project.
pub(crate) fn more_line<'a>(chats: usize, msg: Msg, c: Ink) -> El<'a> {
    let words = small(format!("{chats} sohbet daha"), c.muted);
    let face = button(container(words).center_y(Fill))
        .width(Fill)
        .height(HEADER - 4.)
        .padding(Padding::ZERO.left(MARK + 18.))
        .style(|theme, status| control(theme, status, false))
        .on_press(msg.clone());
    container(focusable(face.into(), msg)).height(HEADER).into()
}
/// A menu row with a short value at its end.
fn choice<'a>(
    name: &str,
    title: impl Into<String>,
    value: String,
    msg: Msg,
    chosen: bool,
    c: Ink,
) -> El<'a> {
    let title = if matches!(msg, Msg::Only(Some(_))) {
        fit::raw(title)
    } else {
        fit::own(title)
    };
    let face = button(
        row![
            icon(name, c.muted),
            title.width(Fill).color(c.fg),
            small(value, c.muted)
        ]
        .spacing(10)
        .align_y(Center)
        .height(Fill),
    )
    .width(Fill)
    .height(ROW)
    .padding([0, 10])
    .style(move |t, s| control(t, s, chosen))
    .on_press(msg.clone());
    focusable(face.into(), msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{
        Size,
        advanced::{layout::Limits, widget::Tree},
    };

    #[test]
    fn a_state_without_room_stays_one_line() {
        let c = Ink::new(true);
        let high = |room: f32| {
            let state = Standing::new("list", "Plan onayı bekliyor", c.gold);
            let mut all = state.view();
            let mut tree = Tree::new(&all);
            let limits = Limits::new(Size::ZERO, Size::new(room, 200.));
            let r = crate::testing::renderer();
            let size = all.as_widget_mut().layout(&mut tree, &r, &limits).size();
            assert!(size.width <= room);
            size.height
        };
        assert_eq!(high(70.), high(400.));
    }
}
