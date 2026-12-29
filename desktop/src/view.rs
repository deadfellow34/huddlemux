pub(crate) use crate::glyphs::{glyph, icon};
use crate::lang::text;
use crate::{
    app::{App, Drag, Msg},
    kit::scroll_sideways,
    theme::{Ink, surface},
};
use huddlemux_core::{connection::Connection, model::Provider};
use iced::{
    Alignment::Center,
    Color, Element,
    Length::Fill,
    Padding,
    widget::{Column, Row, column, container, opaque, row, space, stack},
};
pub(crate) type El<'a> = Element<'a, Msg>;
/// 12 px text, or the HUDDLEMUX_SMALL candidate (13 px or medium weight).
pub(crate) fn small_style<'a>(t: iced::widget::Text<'a>) -> iced::widget::Text<'a> {
    let small = crate::fonts::small();
    let t = t.size(small.size());
    match small.weight() {
        Some(w) => t.font(crate::theme::weight(w)),
        None => t,
    }
}
pub(crate) fn small<'a>(s: impl Into<String>, c: Color) -> El<'a> {
    small_style(text(s.into())).color(c).into()
}
pub(crate) fn label<'a>(s: impl Into<String>, c: Color) -> El<'a> {
    text(s.into()).size(14).color(c).into()
}
pub(crate) fn cut(s: &str, n: usize) -> String {
    let len = s.chars().count();
    if len <= n {
        return s.to_owned();
    }
    format!(
        "{}…{}",
        s.chars().take(n / 2).collect::<String>(),
        s.chars().skip(len - n / 2 + 1).collect::<String>()
    )
}
pub(crate) fn line<'a>(c: Ink) -> El<'a> {
    container(space().height(1))
        .width(Fill)
        .style(move |_| surface(c.edge, Color::TRANSPARENT, 0.))
        .into()
}
/// Who pays for the work of an assistant.
pub(crate) fn pays(conn: Connection) -> &'static str {
    match conn {
        _ if conn.api() => "Ücretli API",
        _ if conn.subscription() => "Abonelik",
        _ => "Kendi hesabı",
    }
}
/// What a question to a direct API costs.
pub(crate) const PRICE: &str = "API ile çalışır, aboneliğinden ayrı ücretlendirilir.";
pub(crate) fn horiz<'a>(body: impl Into<El<'a>>) -> El<'a> {
    scroll_sideways(body).into()
}
/// Who something is handed to: "Codex’e", "Claude’a".
pub(crate) fn to_name(conn: Connection) -> String {
    use huddlemux_core::connection::Profile::*;
    // The vowel that is heard last decides.
    let end = match conn {
        Connection::Codex => "e",
        Connection::Claude | Connection::LocalAcp(Copilot | OpenCode) => "a",
        _ => "ye",
    };
    format!("{}’{end}", short_name(conn))
}
/// Whose something is: "Codex’in", "Claude’un".
pub(crate) fn of_name(conn: Connection) -> String {
    use huddlemux_core::connection::Profile::*;
    let end = match conn {
        Connection::Codex => "in",
        Connection::Claude | Connection::LocalAcp(Copilot | OpenCode) => "un",
        _ => "nin",
    };
    format!("{}’{end}", short_name(conn))
}
/// Where something is: "Codex’te", "Claude’da".
pub(crate) fn in_name(conn: Connection) -> String {
    use huddlemux_core::connection::Profile::*;
    let end = match conn {
        Connection::Codex => "te",
        Connection::Claude | Connection::LocalAcp(OpenCode) => "da",
        Connection::LocalAcp(Copilot) => "ta",
        _ => "de",
    };
    format!("{}’{end}", short_name(conn))
}
pub(crate) fn short_name(conn: Connection) -> &'static str {
    match conn {
        Connection::Codex => "Codex",
        Connection::Claude => "Claude",
        Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity) => "Antigravity",
        Connection::LocalAcp(huddlemux_core::connection::Profile::Copilot) => "Copilot",
        _ => conn.label(),
    }
}
pub(crate) fn provider_name(provider: Provider) -> &'static str {
    short_name(match provider {
        Provider::Codex => Connection::Codex,
        Provider::Claude => Connection::Claude,
        Provider::Acp(profile) => Connection::LocalAcp(profile),
    })
}
impl App {
    pub fn view(&self) -> El<'_> {
        crate::kit::bold_scrollbars(self.prefs.bold_scrollbars);
        crate::shortcuts::say(&self.prefs.keys);
        crate::lang::choose(self.prefs.language);
        #[cfg(feature = "visual-test")]
        if let Some(specimen) = crate::typecase::specimen(self) {
            return specimen;
        }
        let c = self.ink();
        // The page stays the first child, so a message above it never costs
        // the composer its focus.
        if self.is_mini() {
            return crate::layer::root(self.mini_page(c));
        }
        let page = crate::layer::background(self.page(c), self.asks_stop(), false);
        let above = self.ask_view(c).or_else(|| self.toast_view(c));
        let window = stack![page].push(above);
        crate::layer::root(self.barred(window.into(), c))
    }
    fn page(&self, c: Ink) -> El<'_> {
        if self.arriving() {
            return self.arrival(c);
        }
        let wide = self.docked();
        let edge = |side| crate::grip::grip(side, self.drag == Some(side), c);
        let mut layout = Row::new().height(Fill);
        if self.left_width() > 0. {
            layout = layout.push(self.sidebar(c)).push(edge(Drag::Left))
        }
        let tab = self.current();
        let git = self.git_there();
        let mut main = Column::new();
        if !git {
            main = main.push(self.chat_header(c));
        }
        // Behind a panel that has the whole page the chat keeps its place and its draft,
        // but nothing reaches it.
        let whole = self.tasks_whole();
        main = main.push(if git {
            self.turns(self.git_page(c), c)
        } else {
            self.turns(crate::layer::background(self.chat(c), whole, false), c)
        });
        if self.tasks_shown() {
            let edge = match whole {
                true => space().height(1).into(),
                false => edge(Drag::Bottom),
            };
            main = main.push(edge).push(self.tasks_panel(c))
        }
        // The same for a panel over the whole page.
        let covered = self.panel_whole();
        let main = main.width(Fill).height(Fill);
        let main = stack![crate::layer::background(main.into(), covered, false)];
        layout = layout.push(main.push(covered.then(|| opaque(self.panel_view(c)))));
        if let Some(reader) = self.aide_sheet(c, true) {
            layout = layout.push(reader);
        }
        let panel = self.panel_open() && !git && !covered;
        if panel && wide {
            layout = layout.push(edge(Drag::Right)).push(self.panel_view(c))
        }
        let base = container(layout)
            .width(Fill)
            .height(Fill)
            .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.).color(c.fg));
        let modal = self.settings_open()
            || self.sheet()
            || tab.approval.is_some() && tab.pending.is_empty()
            || self.popup.is_some()
            || self.projects
            || self.menu.is_some()
            || self.git_asks()
            || self.list_over()
            || panel && !wide;
        let probe = self.graphics.backend.is_none();
        let mut layers = stack![crate::layer::background(base.into(), modal, probe)];
        let greets = self.welcome_page(c).map(|page| {
            let covered = self.settings_open() || self.extra.card.is_some();
            crate::layer::background(page, covered, false)
        });
        if greets.is_some() && !self.settings_open() {
            return layers.push(greets).push(self.extra_window(c)).into();
        }
        layers = layers.push(greets);
        if self.settings_open() {
            // Keep the launcher in place, but route keys and focus traversal
            // only to the tool dialog while it covers the settings.
            let tool = self.extra_window(c);
            let settings = crate::layer::background(self.settings_shell(c), tool.is_some(), false);
            return layers.push(settings).push(tool).into();
        }
        if tab.approval.is_some() && tab.pending.is_empty() {
            return layers.push(self.approval(c)).into();
        }
        let form = self
            .transfer_form(c)
            .or_else(|| self.side_form(c))
            .or_else(|| self.labels_form(c))
            .or_else(|| self.rounds_form(c))
            .or_else(|| self.timed_window(c))
            .or_else(|| self.extra_window(c));
        let form = form.or_else(|| self.setup_form(c));
        let form = form.or_else(|| self.onward_form(c));
        let form = form.or_else(|| self.leaving_form(c));
        let form = form.or_else(|| self.return_form(c));
        let form = form.or_else(|| self.notes_window(c));
        let form = form.or_else(|| self.paste_window(c));
        let form = form.or_else(|| self.talk_window(c));
        let form = form.or_else(|| self.chore_window(c));
        let form = form.or_else(|| self.aide_sheet(c, false));
        if let Some(form) = form.or_else(|| self.shelf_form(c)) {
            return layers.push(form).into();
        }
        if let Some(code) = self.code_view(c).or_else(|| self.viewer(c)) {
            return layers.push(opaque(code)).into();
        }
        let lines = self.lines_view(c).map(opaque);
        let ask = self.restore_form(c);
        if lines.is_some() || ask.is_some() {
            return layers.push(lines).push(ask).into();
        }
        if git && let Some(card) = self.git_card(c) {
            return layers.push(card).into();
        }
        if let Some(card) = self.full_card(c) {
            return layers.push(card).into();
        }
        if self.list_over() {
            layers = layers
                .push(self.scrim(Msg::ToggleLeft, true))
                .push(opaque(self.sidebar(c)))
        } else if panel && !wide {
            layers = layers
                .push(self.scrim(Msg::ToggleRight, true))
                .push(container(opaque(self.panel_view(c))).align_right(Fill))
        }
        if self.popup.is_some() || self.projects {
            return layers.push(self.popup_view(c)).into();
        }
        if !git && let Some(picker) = self.choices(c) {
            if self.menu.is_some() {
                layers = layers.push(self.scrim(Msg::Escape, false));
            }
            layers = layers.push(picker);
        }
        layers.push(self.drop_hint(c)).into()
    }
    /// One code block in the whole window, with the numbers of its lines.
    fn code_view(&self, c: Ink) -> Option<El<'_>> {
        let tab = self.current();
        use crate::find::{
            Ask,
            words::{Sought, Words},
        };
        let (key, j) = tab.full_code?;
        let i = tab.docs.iter().position(|d| d.key == key)?;
        let query = &tab.block_find;
        let (language, code) = tab.docs.get(i)?.code(j)?;
        let size = self.prefs.font as f32 - 2.;
        let count = crate::app::line_count(code);
        let done = self.just_copied(crate::toast::Copied::Code(tab.id, i, j));
        let head = row![
            label(crate::paint::title(language), c.fg),
            small(format!("{count} satır"), c.muted),
            space().width(Fill),
            crate::navigation::copying("Kodu kopyala", Ask::CopyBlock(key, j).into(), done, c),
            crate::navigation::tool("close", "Kapat", Msg::FullCode(None), c)
        ]
        .spacing(8)
        .align_y(Center);
        let mut numbers = String::with_capacity(count.saturating_mul(5));
        for n in 1..=count {
            use std::fmt::Write;
            if n > 1 {
                numbers.push('\n');
            }
            let _ = write!(numbers, "{n}");
        }
        let lane = text(numbers)
            .font(crate::theme::mono())
            .size(size)
            .line_height(1.5)
            .align_x(iced::Alignment::End)
            .color(c.muted);
        let words = Words::new(&query.text);
        let marks = Sought::new(&words, Some(query.nth)).marks(code);
        let hits = if marks.is_empty() { 0 } else { query.nth + 1 };
        let bar = row![
            crate::kit::bare_field("Kodda ara", &query.text)
                .on_input(|s| Ask::BlockText(s).into())
                .on_submit(Ask::BlockStep(true).into())
                .width(Fill),
            small(format!("{hits} / {}", marks.len()), c.muted),
            crate::navigation::tool("less", "Önceki eşleşme", Ask::BlockStep(false).into(), c),
            crate::navigation::tool("down", "Sonraki eşleşme", Ask::BlockStep(true).into(), c),
            crate::kit::bare_field("Satıra git", &query.line)
                .on_input(|s| Ask::Line(s).into())
                .on_submit(Ask::Jump.into())
                .width(86),
            crate::navigation::tool("next", "Satıra git", Ask::Jump.into(), c)
        ]
        .spacing(6)
        .align_y(Center);
        let body = crate::prose::painted(code, language, &marks, c, tab.docs[i].syntax(j))
            .size(size)
            .line_height(1.5)
            .wrapping(text::Wrapping::None);
        let lines = row![lane, body].spacing(18);
        let page = crate::kit::scroll_both(lines.padding(Padding::from([8, 0]).bottom(18)))
            .id(crate::find::BLOCK)
            .width(Fill)
            .height(Fill);
        Some(
            container(column![head, bar, line(c), page])
                .width(Fill)
                .height(Fill)
                .padding(Padding::from([10, 20]).bottom(0))
                .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.))
                .into(),
        )
    }
}
