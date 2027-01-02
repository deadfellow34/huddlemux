//! The bar over a chat: where the chat belongs and what it is called, what
//! waits elsewhere, and the panels that open around it.
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, Popup},
    fit,
    kit::{bare_field, tip},
    layer::focusable,
    navigation::{toggle, tool},
    shortcuts::Do,
    sidebar::act::{Act, FIELD},
    ssh::places::{self, Anchor},
    stand::Stand,
    theme::{Ink, RADIUS, control, surface, weight},
    view::{El, cut, glyph, line, small},
    waiting::Said,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{button, column, container, row, space, tooltip},
};

pub const HEADER_H: f32 = 52.;
/// From this width on there is room for words in the field of a name.
const ROOMY: f32 = 900.;
const NAME_W: f32 = 560.;
/// The title keeps this much of the bar beside everything that wants to be told in it.
const TITLE_W: f32 = 80.;
/// Most room for the name of the project, and what stands around it: the edges of its button
/// and the line behind it.
const PROJECT_W: f32 = 152.;
const AROUND: f32 = 26.;
/// Below this width the bar keeps the title and what needs attention.
pub const NARROW: f32 = 640.;
const FLAG_H: f32 = 28.;
const SHARED: &str = "Seçtiğin sohbetler telefondan izlenebilir\nPaylaşım ayarları";
const ASKED: &str = "Bir cihaz sohbetlerini görmek istiyor\nİki ekrandaki sayıyı karşılaştır";

/// Something that goes on elsewhere and can be opened with a click.
pub(crate) fn flag<'a>(sign: &str, words: String, tone: Color, hint: String, msg: Msg) -> El<'a> {
    let body = row![
        glyph(sign, tone, 14.),
        text(words)
            .size(13)
            .color(tone)
            .font(weight(Weight::Medium))
            .wrapping(text::Wrapping::None)
    ]
    .spacing(6)
    .align_y(Center)
    .height(Fill);
    let face = button(body)
        .padding([0, 10])
        .height(FLAG_H)
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let fill = tone.scale_alpha(if hot { 0.22 } else { 0.13 });
            button::Style {
                background: Some(fill.into()),
                border: iced::Border::default().rounded(FLAG_H / 2.),
                ..Default::default()
            }
        })
        .on_press(msg.clone());
    tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
}

/// Width of a digit in the number beside the branch.
const DIGIT: f32 = 7.6;
/// The number of changed files as the header tells it. There is room for three digits.
fn figure(count: usize) -> String {
    match count {
        0..=999 => count.to_string(),
        _ => "999+".into(),
    }
}
fn digits(count: usize) -> f32 {
    figure(count).len() as f32
}
fn changes<'a>(count: usize, c: Ink) -> El<'a> {
    text(figure(count))
        .size(12.5)
        .font(weight(Weight::Medium))
        .color(c.fg)
        .width(digits(count) * DIGIT)
        .wrapping(text::Wrapping::None)
        .into()
}

impl App {
    pub fn chat_header(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let narrow = self.pane_width() < NARROW;
        let mut bar = row![].spacing(2).align_y(Center).height(HEADER_H);
        let naming = self.naming.as_ref().is_some_and(|n| n.here);
        let flags = if !naming || !narrow && self.pane_width() >= ROOMY {
            self.flags(narrow, c)
        } else {
            Vec::new()
        };
        if self.left_width() == 0. {
            if !self.extra.bar.on {
                let hint = Do::Sidebar.hint("Sohbetleri göster");
                bar = bar.push(tool("panel", hint, Msg::ToggleLeft, c))
            }
            // Leave room for a pending approval and the editable title.
            if !naming && (!narrow || flags.is_empty() || t.welcome()) {
                bar = bar.push(crate::navigation::search_tool(c))
            }
        }
        let show_tasks = !narrow || t.welcome() && flags.len() < 2;
        let place = container(self.place(narrow, c)).clip(true);
        let apart = |flag| container(flag).padding(Padding::ZERO.right(6)).into();
        let flags = flags.into_iter().map(apart).collect();
        bar = bar.push(crate::squeeze::line(
            place.into(),
            flags,
            self.place_least(narrow),
            2.,
        ));
        if !narrow && let Some(open) = self.open_button(self.pane_width() >= ROOMY, c) {
            bar = bar.push(container(open).padding(Padding::ZERO.right(6)))
        }
        if self.has_git() {
            bar = bar.push(self.changes_button(c))
        }
        if !self.extra.bar.on && !narrow {
            bar = bar.push(self.bell(34., c))
        }
        if show_tasks {
            let hint = Do::Tasks.hint("Görevler");
            bar = bar.push(toggle("tasks", hint, Msg::Tasks, self.tasks, c))
        }
        if !t.welcome() {
            if !narrow {
                let tab = self.panel_tab();
                let hint = tab.hint(tab.title());
                let open = self.panel_open();
                bar = bar.push(toggle("aside", hint, Msg::ToggleRight, open, c))
            }
            let open = self.popup == Some(Popup::Chat);
            let msg = Msg::Popup(Some(Popup::Chat));
            bar = bar.push(toggle("more", "Sohbet menüsü", msg, open, c))
        }
        let edge = (!t.welcome()).then(|| line(c));
        column![bar.padding([0, 12]), edge].into()
    }
    /// Leads to the Git page. The number is that of the changed files, once
    /// somebody has worked here.
    fn changes_button(&self, c: Ink) -> El<'_> {
        let hint = Do::Git.hint("Git değişiklikleri");
        let msg = Msg::Page(Page::Git);
        let Some(count) = self.changed() else {
            return tool("branch", hint, msg, c);
        };
        let face = row![glyph("branch", c.muted, 16.), changes(count, c)];
        let face = button(face.spacing(6).align_y(Center).height(Fill))
            .height(34)
            .padding([0, 9])
            .style(|t, s| control(t, s, false))
            .on_press(msg.clone());
        tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
    }
    /// The chat works in a folder that can have a Git page.
    fn has_git(&self) -> bool {
        let t = self.current();
        t.ssh.is_some() || !t.homeless() && !t.free()
    }
    /// Files that differ from the last commit, when there are any.
    pub(crate) fn changed(&self) -> Option<usize> {
        let count = self.repo()?.changes().len();
        (count > 0).then_some(count)
    }
    /// Room the icons at the end of the bar take, with what is behind them.
    pub(crate) fn tools_width(&self) -> f32 {
        let icons = if self.current().welcome() { 2. } else { 4. };
        let icons = if self.current().free() {
            icons - 1.
        } else {
            icons
        };
        let count = self.changed().map_or(0., |n| 6. + digits(n) * DIGIT);
        12. + icons * 34. + count + (icons - 1.) * 2. + 8.
    }
    /// The room that the project and the title need, however much there is to tell.
    fn place_least(&self, narrow: bool) -> f32 {
        let t = self.current();
        let project = self.project_name(t);
        let title = TITLE_W + 14.;
        if narrow || project.is_empty() {
            return title;
        }
        let name = fit::measure_raw(&project, 12., crate::theme::face()).min(PROJECT_W);
        let sign = if self.is_copy(&self.chat_ground(t)) {
            19.
        } else {
            0.
        };
        title + name + sign + AROUND
    }
    /// The project and the title. The title turns into a field in its place.
    fn place(&self, narrow: bool, c: Ink) -> El<'_> {
        let t = self.current();
        if t.welcome() {
            return space().into();
        }
        if let Some(naming) = self.naming.as_ref().filter(|n| n.here) {
            let field = bare_field("Sohbetin adı", &naming.text)
                .id(FIELD)
                .padding([5, 8])
                .on_input(|s| Act::Typed(s).into())
                .on_submit(Act::Named.into());
            let hint = (self.pane_width() >= ROOMY).then(|| {
                container(small("Enter kaydeder, Esc vazgeçer", c.muted))
                    .padding(Padding::ZERO.right(10))
            });
            let field = container(row![field, hint].align_y(Center))
                .max_width(NAME_W)
                .style(move |_| surface(c.sunken, c.strong, RADIUS));
            // A row stretches what fills it past its limit; a container does not.
            return container(field).width(Fill).into();
        }
        let project = self.project_name(t);
        let project = (!narrow && !project.is_empty()).then(|| {
            let msg = match t.ssh.is_some() {
                true => places::Act::Open(Anchor::Head).into(),
                false => Msg::from(Act::Folder(t.chat.cwd.clone())),
            };
            let apart = self.is_copy(&self.chat_ground(t));
            let sign = apart.then(|| glyph(crate::apart::SIGN, c.muted, 14.));
            let label = if t.free() {
                fit::own(project)
            } else {
                fit::raw(project)
            };
            let name = row![
                sign,
                container(label.size(12.).color(c.muted)).max_width(PROJECT_W)
            ];
            let face = button(name.spacing(5).align_y(Center))
                .padding([6, 7])
                .style(|t, s| control(t, s, false))
                .on_press(msg.clone());
            let hint = if t.ssh.is_some() {
                let place = self.ssh_link().map_or(String::new(), |l| l.place());
                format!("{place}\nBaşka bir proje seç")
            } else {
                let own = if apart {
                    "Projenin kendi dalı olan bir kopyasında çalışıyor\n"
                } else {
                    ""
                };
                format!("{own}{}\nKlasörü göster", t.chat.cwd.display())
            };
            let face = container(focusable(face.into(), msg)).id(Anchor::Head.name());
            row![
                tip(face, hint, tooltip::Position::Bottom),
                small("/", c.strong)
            ]
            .spacing(1)
            .align_y(Center)
        });
        let title = fit::own(&t.title)
            .size(14.5)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let title: El = {
            let msg = Msg::from(Act::NameThis);
            let face = button(title)
                .padding([6, 7])
                .style(|t, s| control(t, s, false))
                .on_press(msg.clone());
            let hint = Do::Rename.hint(&format!("{}\nYeniden adlandır", t.title));
            tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
        };
        row![project, title].spacing(1).align_y(Center).into()
    }
    /// Other chats that stand still until the user says something.
    fn waiting_flag(&self, others: &[Said], c: Ink) -> Option<El<'_>> {
        let mut waiting = others.iter().filter(|s| s.row.stand == Stand::Waits);
        let first = waiting.next()?;
        let more = waiting.count();
        // The title of the open chat comes before that of another one.
        // Without its name it must not read as the state of the open chat.
        let brief = self.pane_width() < ROOMY || !self.current().pending.is_empty();
        let words = match (more, first.row.want, brief) {
            (0, Some(want), false) => format!("{} {}", cut(&first.row.title, 24), want.of_chat()),
            (n, _, true) => format!("{} sohbet bekliyor", n + 1),
            (n, _, false) => format!("{} sohbet seni bekliyor", n + 1),
        };
        let sign = match (more, first.row.want) {
            (0, Some(want)) => want.sign(),
            _ => "chat",
        };
        let (hint, msg) = Self::leads(first, more);
        Some(flag(sign, words, c.gold, hint, msg))
    }
    /// Answers and failures of other chats that nobody has seen. One that waits says more,
    /// and there is no room for both.
    fn news_flag(&self, others: &[Said], narrow: bool, c: Ink) -> Option<El<'_>> {
        let count = |stand| others.iter().filter(|s| s.row.stand == stand).count();
        if narrow && count(Stand::Waits) > 0 {
            return None;
        }
        let news = |s: &&Said| s.row.stand != Stand::Waits;
        let first = others.iter().find(news)?;
        let (failed, ready) = (count(Stand::Failed), count(Stand::Ready));
        let words = match (failed, ready) {
            (0, n) => format!("{n} yanıt hazır"),
            (n, 0) => format!("{n} hata"),
            (failed, ready) => format!("{failed} hata, {ready} yanıt"),
        };
        let (sign, tone) = match failed {
            0 => ("check", c.muted),
            _ => ("warn", c.red),
        };
        let (hint, msg) = Self::leads(first, failed + ready - 1);
        Some(flag(sign, words, tone, hint, msg))
    }
    /// The way to one chat, or to the next of several.
    fn leads(first: &Said, more: usize) -> (String, Msg) {
        match more {
            0 => (
                format!("{} sohbetini aç", first.row.title),
                first.open.clone(),
            ),
            _ => (Do::Waiting.hint("Sıradakine geç"), Msg::Do(Do::Waiting)),
        }
    }
    fn flags(&self, narrow: bool, c: Ink) -> Vec<El<'_>> {
        // The most important one comes first: the last ones give way to the title.
        let mut flags = Vec::new();
        let mut news = None;
        let t = self.current();
        if let Some(r) = t.pending.first() {
            let want = crate::permit::Want::of(&r.ask);
            let age = r.at.elapsed().as_secs() / 60;
            let back = if self.height < 600. {
                "İsteği küçült"
            } else {
                "Mesaja dön"
            };
            let words = match (t.reply.reviewing, age, narrow) {
                (true, _, _) => back.to_owned(),
                (false, 0, _) => want.state().to_owned(),
                (false, _, true) => format!("{age} dk bekliyor"),
                _ => format!("{} · {age} dk", want.state()),
            };
            let hint = if t.reply.reviewing {
                back
            } else {
                "İsteği göster"
            };
            let msg = if t.reply.reviewing {
                Msg::ReturnToDraft(t.id)
            } else {
                Msg::ReviewRequests(t.id)
            };
            flags.push(flag(want.sign(), words, c.gold, hint.into(), msg));
            if narrow {
                return flags;
            }
        }
        // The sidebar says so itself while it is open.
        if self.left_width() == 0. {
            let here = format!("tab:{}", self.current().id);
            let mut others = self.in_window();
            others.retain(|said| said.row.key != here && said.row.calls());
            flags.extend(self.waiting_flag(&others, c));
            news = self.news_flag(&others, narrow, c)
        }
        // The name stands over the list and in the title bar. Without both it stands here.
        let hidden = self.left_width() == 0. && !self.extra.bar.on;
        if let Some(there) = self.there().filter(|_| hidden) {
            let offline = self.current().ssh.as_ref().is_some_and(|s| s.lost)
                || self.ssh_link().is_some_and(|l| l.pipe.closed());
            let change = "Bilgisayarı veya projeyi değiştir";
            let hint = format!("{}\n{change}", there.hint());
            let words = cut(&there.name, if narrow { 12 } else { 28 });
            let tone = if offline { c.red } else { c.fg };
            flags.push(flag("server", words, tone, hint, Msg::Projects))
        }
        let asked = self.remote.live.asked();
        if !asked {
            flags.extend(news.take())
        }
        if self.remote.hosted() {
            let (words, tone, hint) = match (asked, narrow) {
                (true, true) => ("Eşleşme", c.gold, ASKED),
                (true, _) => ("Eşleşme isteği", c.gold, ASKED),
                (_, true) => ("Paylaşım", c.success, SHARED),
                _ => ("Paylaşım açık", c.success, SHARED),
            };
            let msg = crate::ssh::page(crate::ssh::Access::Share);
            flags.push(flag("phone", words.into(), tone, hint.into(), msg))
        }
        flags.extend(news);
        flags
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Doc, testing::Window, worker::Request};
    use huddlemux_core::connection::Connection;
    use iced::Size;

    /// Two chats in a window of this width; the second one is open.
    fn app(width: f32) -> App {
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Size(Size::new(width, 700.)));
        for title in ["Kargo takibi", "Rapor taslağı"] {
            let t = a.tab();
            t.chat.cwd = "/projeler/notlar".into();
            t.title = title.into();
            t.add_doc(Doc::new(true, "Soru".into()));
            if title == "Kargo takibi" {
                let _ = a.update(Msg::New(Connection::Claude));
            }
        }
        a
    }
    fn sees(a: &App, what: &str) -> bool {
        Window::new().texts(a).iter().any(|t| t == what)
    }

    #[test]
    fn a_chat_is_named_over_itself_without_opening_the_list() {
        let mut a = app(900.);
        a.left = false;
        let _ = a.update(Act::NameThis.into());
        assert!(!a.left, "the list opened");
        assert!(sees(&a, "Enter kaydeder, Esc vazgeçer"));
        let _ = a.update(Act::Typed("Haftalık rapor".into()).into());
        let _ = a.update(Act::Named.into());
        assert!(sees(&a, "Haftalık rapor") && a.naming.is_none());
        // From the list the field stands in the list.
        let this = a.this_chat();
        let _ = a.update(Act::Name(this).into());
        assert!(a.left);
    }

    #[test]
    fn flags_leave_the_title_and_the_menu_in_the_bar() {
        let size = Size::new(900., 600.);
        for (reviewing, panel) in [(false, false), (true, false), (false, true)] {
            let mut a = app(size.width);
            let _ = a.update(Msg::Size(size));
            a.left = false;
            // Two other chats wait, one has failed and one is ready.
            for (title, ask) in [("Depo", true), ("Fatura", false), ("Hata", false)] {
                let _ = a.update(Msg::New(Connection::Claude));
                let t = a.tab();
                t.title = title.into();
                t.add_doc(Doc::new(true, "Soru".into()));
                (t.fresh, t.unread) = (title == "Fatura", title == "Hata");
                if ask {
                    let (id, detail) = (t.id, r#"{"command":"ls"}"#);
                    t.pending
                        .push(Request::new(id, 0, 1, "Bash".into(), detail.into()));
                }
            }
            let open = a.tabs[1].id;
            let _ = a.update(Msg::Focus(open));
            let turn = a.current().turn;
            let card = Request::new(open, turn, 9, "Komut".into(), "cargo test".into());
            a.tab().pending.push(card);
            a.tab().reply.reviewing = reviewing;
            a.share_open();
            if panel {
                a.prefs.tab = crate::panel::Tab::Changes;
                a.right = true;
            }
            let mut w = Window::of(size);
            let title = w.spot(&a, "Rapor taslağı").expect("the title");
            assert!(title.width >= 80., "{reviewing} {panel}: {title:?}");
            // Both edges of the last button open the menu.
            let end = a.pane_width() - 12.;
            for x in [end - 33., end - 1.] {
                let at = iced::mouse::Cursor::Available(iced::Point::new(x, HEADER_H / 2.));
                let click = [
                    iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left),
                    iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left),
                ];
                let told = click.map(|event| w.send(&a, &iced::Event::Mouse(event), at));
                let menu = |msg: &Msg| matches!(msg, Msg::Popup(Some(Popup::Chat)));
                assert!(told.iter().flatten().any(menu), "{reviewing} {panel}: {x}");
            }
        }
    }

    #[test]
    fn more_files_than_the_header_has_room_for_are_not_told_as_999() {
        let told = [0, 7, 999, 1000, 25_000].map(figure);
        assert_eq!(told, ["0", "7", "999", "999+", "999+"]);
        assert_eq!([999, 1000].map(digits), [3., 4.], "the sign has its room");
    }

    #[test]
    fn a_hidden_draft_cannot_be_edited_or_sent_by_the_keyboard() {
        let mut a = app(1150.);
        let (id, turn) = (a.current().id, a.current().turn);
        let card = Request::new(id, turn, 9, "Komut".into(), "cargo test".into());
        a.tab().pending.push(card);
        a.tab().draft = iced::widget::text_editor::Content::with_text("/recov");
        let _ = a.update(Msg::Release);
        let _ = a.update(Msg::ReviewRequests(id));
        assert!(a.current().reply.reviewing);
        for msg in [Msg::NextFocus(false), Msg::TypeOn("x".into()), Msg::Send] {
            let _ = a.update(msg);
            assert_eq!(a.current().draft.text().trim(), "/recov");
            assert_eq!(a.current().pending.len(), 1);
        }
        assert!(a.picker().is_none());
    }

    #[test]
    fn a_request_can_be_reopened_without_answering_or_losing_the_draft() {
        for (width, height, back) in [
            (560., 700., "Mesaja dön"),
            (760., 520., "İsteği küçült"),
            (1200., 700., "Mesaja dön"),
        ] {
            let mut a = app(width);
            let size = Size::new(width, height);
            let _ = a.update(Msg::Size(size));
            a.left = false;
            let (id, turn) = (a.current().id, a.current().turn);
            let card = Request::new(id, turn, 9, "Komut".into(), "cargo test".into());
            a.tab().pending.push(card);
            a.tab().draft = iced::widget::text_editor::Content::with_text("not sent");
            let _ = a.update(Msg::Release);
            assert!(sees(&a, "İzin bekliyor"));
            a.tab().reply.rest();
            let mut window = Window::of(size);
            window.texts(&a);
            window.settle(&mut a);
            let click = window.clicked(&a, "İzin bekliyor");
            assert!(
                click
                    .iter()
                    .any(|m| matches!(m, Msg::ReviewRequests(chat) if *chat == id)),
                "width {width}, target {:?}, {} events",
                window.spot(&a, "İzin bekliyor"),
                click.len()
            );
            for msg in click {
                let _ = a.update(msg);
            }
            assert!(a.current().reply.reviewing);
            assert!(sees(&a, back));
            let give = crate::permit::Act::Give(huddlemux_core::stream::Answer::Allow);
            let _ = a.update(Msg::Permit((id, turn, 9), give));
            assert_eq!(a.current().pending.len(), 1);
            window.click(&mut a, back);
            assert!(!a.current().reply.reviewing);
            assert_eq!(a.current().draft.text().trim(), "not sent");
        }
    }

    #[test]
    fn a_waiting_chat_is_announced_only_while_the_list_is_closed() {
        let mut a = app(1200.);
        let first = a.tabs[0].id;
        let ask = Request::new(first, 0, 1, "Bash".into(), r#"{"command":"ls"}"#.into());
        a.tabs[0].pending.push(ask);
        let words = "Kargo takibi izin bekliyor";
        a.left = true;
        assert!(!sees(&a, words));
        a.left = false;
        assert!(sees(&a, words));
        let _ = a.update(Msg::Focus(first));
        assert!(!sees(&a, words), "the open chat shows the request itself");
    }

    #[test]
    fn collapsing_the_sidebar_moves_search_to_the_chat_header() {
        let mut a = app(1100.);
        for left in [true, false] {
            a.left = left;
            let stops = Window::new().stops(&a);
            assert_eq!(
                stops
                    .iter()
                    .filter(|m| matches!(m, Msg::Do(Do::Palette)))
                    .count(),
                1
            );
        }
        let _ = a.update(Msg::New(Connection::Claude));
        let size = Size::new(560., 650.);
        let _ = a.update(Msg::Size(size));
        a.left = false;
        let stops = Window::of(size).stops(&a);
        assert!(stops.iter().any(|m| matches!(m, Msg::Do(Do::Palette))));
        assert!(stops.iter().any(|m| matches!(m, Msg::Tasks)));
    }

    #[test]
    fn real_project_names_stay_literal_in_the_header_and_sidebar() {
        let mut a = app(1150.);
        a.prefs.language = crate::lang::Language::English;
        let mut w = Window::new();
        crate::lang::choose(a.prefs.language);
        for (path, label) in [
            ("/projeler/Sunucu".into(), "Sunucu"),
            ("/projeler/Projesiz".into(), "Projesiz"),
            (crate::free::dir().unwrap(), "No project"),
        ] {
            a.tab().chat.cwd = path.clone();
            a.prefs.scope = Some(path);
            a.arrange();
            assert!(
                w.read(a.chat_header(a.ink())).iter().any(|p| p == label),
                "header: {label}"
            );
            assert!(
                w.read(a.sidebar(a.ink())).iter().any(|p| p == label),
                "sidebar: {label}"
            );
        }
    }

    #[test]
    fn a_narrow_bar_moves_its_panels_into_the_menu() {
        for (width, moved) in [(1000., false), (600., true)] {
            let mut a = app(width);
            a.left = false;
            let _ = a.update(Msg::Popup(Some(Popup::Chat)));
            assert!(sees(&a, "Yeniden adlandır"));
            assert_eq!(sees(&a, "Görevler"), moved, "{width}");
            assert_eq!(sees(&a, "Ayrıntılar"), moved, "{width}");
        }
    }
}
