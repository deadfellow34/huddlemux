//! The page: a bar, the sentence about the branch, the list and what is open.
use super::{
    Call, Pane, Repo, Side,
    request::{Ask, OPEN, STATE},
    run::{Last, Run, What},
    sheet::hollow,
    solve::{Act, deeds},
    state::{Mood, Way, state},
};
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, Popup},
    fit::fit,
    header::{HEADER_H, NARROW, flag},
    kit::{Look, empty, mark, pills, press, tick, tip},
    layer::focusable,
    navigation::{choice, entry, order, toggle, tool},
    open::Open,
    shortcuts::Do,
    theme::{Ink, control, surface, weight},
    view::{El, cut, glyph, line, short_name, small, to_name},
};
use huddlemux_core::{
    connection::Connection,
    git::{
        focus::Focus,
        status::{Head, NONE, Status},
        write::{BEHIND, Source},
    },
    model::clean,
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, Row, button, column, container, row, space, tooltip},
};

/// From this width on a file stands beside the list.
pub const WIDE: f32 = 860.;
/// Height of the line about the branch. A long failure needs more.
const STRIP: f32 = 44.;
/// Characters of a branch name in the bar.
const NAME: usize = 44;
/// Width of the menus of the bar.
pub const MENU_W: f32 = 290.;
pub const REVIEW_W: f32 = 366.;

pub(crate) fn edge<'a>(c: Ink) -> El<'a> {
    container(space().width(1).height(Fill))
        .style(move |_| surface(c.edge, Color::TRANSPARENT, 0.))
        .into()
}

impl App {
    pub(crate) fn git_page<'a>(&'a self, c: Ink) -> El<'a> {
        let body: El<'a> = match (self.git_folder(), self.repo()) {
            _ if self.current().ssh.is_some() => self.far_page(c),
            (None, _) => empty(
                "folder",
                "Önce bir proje klasörü aç.",
                "Değişiklikler o klasörün Git deposundan okunur.",
                Some(press("Klasör seç", Look::Primary, Some(Msg::Choose))),
                c,
            ),
            (_, None) => hollow("clock", "Depo okunuyor…", "", c),
            (_, Some(repo)) => match &repo.status {
                Some(status) => self.standing_page(repo, status, self.strip(repo, status, c), c),
                None => self.troubled(repo, Call::Look.into(), c),
            },
        };
        column![self.git_bar(c), line(c), container(body).height(Fill)].into()
    }
    /// The page of a repository that is known, with this line about its branch.
    pub(super) fn standing_page<'a>(
        &'a self,
        repo: &'a Repo,
        status: &'a Status,
        strip: El<'a>,
        c: Ink,
    ) -> El<'a> {
        let below = |line_of: Option<El<'a>>| line_of.map(|bar| column![bar, line(c)]);
        let away = below(super::away::away_line(repo, c));
        let hub = below(self.hub_line(repo, status, c));
        column![strip, line(c), away, hub, self.columns(repo, c)].into()
    }
    fn columns<'a>(&'a self, repo: &'a Repo, c: Ink) -> El<'a> {
        let width = self.width - self.left_width();
        if !self.git_wide() {
            return match repo.side {
                Side::Nothing => self.git_list(repo, width, c),
                // An answer in another chat of this folder.
                Side::Report(id) if id != self.current().id => self.git_list(repo, width, c),
                _ => self.git_side(repo, width, c),
            };
        }
        let list = self.git_list_width();
        let side = width - list - super::width::HANDLE;
        row![
            container(self.git_list(repo, list, c)).width(list),
            super::width::handle(c),
            container(self.git_side(repo, side, c)).width(Fill)
        ]
        .into()
    }

    /// The bar over the page.
    fn git_bar(&self, c: Ink) -> El<'_> {
        let narrow = self.width - self.left_width() < NARROW;
        let mut bar = row![].spacing(2).align_y(Center).height(HEADER_H);
        if self.left_width() == 0. {
            let hint = Do::Sidebar.hint("Sohbetleri göster");
            bar = bar.push(tool("panel", hint, Msg::ToggleLeft, c))
        }
        let back = Msg::Page(Page::Chat);
        bar = bar.push(tool("back", "Sohbete dön (Esc)", back, c));
        let t = self.current();
        // The files and commits are on that computer.
        if let Some(link) = self.ssh_link() {
            let name = link.profile.name.as_str();
            let words = (!narrow).then(|| small(cut(name, 24), c.fg));
            let device = row![glyph("server", c.muted, 15.), words].spacing(7);
            let device = container(device.align_y(Center)).padding([0, 6]);
            let hint = format!("{name}: {}", crate::lang::say(super::far::THERE));
            bar = bar.push(tip(device, hint, tooltip::Position::Bottom))
        }
        let project = self.project_name(t);
        if !narrow && !project.is_empty() {
            let most = if t.nested().is_some() { 20 } else { 30 };
            bar = bar
                .push(container(small(cut(&project, most), c.muted)).padding([0, 6]))
                .push(small("/", c.strong))
        }
        if let Some(nested) = self.nested_button(narrow, c) {
            bar = bar.push(nested).push(small("/", c.strong))
        }
        let near = t.ssh.is_none();
        let status = self.shown_repo().and_then(|r| r.status.as_deref());
        bar = match status {
            Some(status) => {
                let roads = !near && self.no_roads().is_none();
                bar.push(branch(status, narrow, near || roads, c)).push(
                    roads
                        .then(|| tool("merge", "Başka bir dalı birleştir…", Call::Merge.into(), c)),
                )
            }
            None => {
                let title = text("Git")
                    .size(14.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg);
                bar.push(container(title).padding([0, 7]))
            }
        };
        bar = bar.push(space().width(Fill));
        if let Some(want) = t.wants() {
            let words = match narrow {
                true => want.state().to_owned(),
                false => format!("Bu sohbet {}", want.of_chat()),
            };
            let msg = Msg::Page(Page::Chat);
            let ask = flag(want.sign(), words, c.gold, "Sohbete dön".into(), msg);
            bar = bar.push(container(ask).padding(Padding::ZERO.right(6)))
        }
        if status.is_some() || !near {
            bar = bar.push(self.review_button(narrow, c))
        }
        if self.git_folder().is_some() || !near {
            bar = bar.push(tool("refresh", "Yeniden oku", Call::Look.into(), c))
        }
        if status.is_some() {
            let open = self.popup == Some(Popup::Git);
            let msg = Msg::Popup(Some(Popup::Git));
            bar = bar.push(toggle("more", "Git işlemleri", msg, open, c))
        }
        container(bar).padding([0, 12]).into()
    }
    fn review_button(&self, narrow: bool, c: Ink) -> El<'_> {
        let msg = Msg::Popup(Some(Popup::Review));
        let open = self.popup == Some(Popup::Review);
        if narrow {
            return toggle("eye", "İncelet", msg, open, c);
        }
        let face = row![
            glyph("eye", c.muted, 16.),
            text("İncelet")
                .size(13)
                .color(c.fg)
                .font(weight(Weight::Medium)),
            glyph("down", c.muted, 14.)
        ];
        let face = button(face.spacing(7).align_y(Center).height(Fill))
            .height(30)
            .padding([0, 10])
            .style(move |t, s| control(t, s, open))
            .on_press(msg.clone());
        let hint = "Değişikliklere bir göz daha";
        tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
    }

    /// One line about the branch, about what runs, or about how it ended. It
    /// is always there, so nothing below it moves.
    pub(super) fn strip<'a>(&'a self, repo: &'a Repo, status: &'a Status, c: Ink) -> El<'a> {
        let bar = match (&repo.run, &repo.last) {
            (Some(run), _) => running(run, c),
            (None, Some(last)) => self.ended_line(repo, last, status, c),
            (None, None) => self.standing(repo, status, c),
        };
        // The cross at its end stands over the one of the side.
        let end = if repo.run.is_none() && repo.last.is_some() {
            6.
        } else {
            14.
        };
        stripe(bar.spacing(9), end)
    }
    fn standing<'a>(&'a self, repo: &'a Repo, status: &Status, c: Ink) -> Row<'a, Msg> {
        let s = state(status);
        // Over there it needs a computer that can do it, and the permission to write.
        let locked = repo.far.then(|| self.far_locked()).flatten();
        let (sign, tone) = match s.mood {
            Mood::Calm => ("check", c.muted),
            Mood::Note => ("info", c.muted),
            Mood::Up => ("push", c.fg),
            Mood::Down => ("pull", c.fg),
            Mood::Care => ("warn", c.gold),
        };
        let asked = repo.asked.filter(|_| s.way == Some(Way::Fetch));
        let words = match asked {
            Some(at) => format!("{} Son denetleme {}.", s.words, time::clock(at)),
            None => s.words,
        };
        let words = fit(words)
            .size(13.)
            .color(if s.mood == Mood::Calm { c.muted } else { c.fg })
            .width(Fill);
        let way = s.way.map(|way| {
            let title = match way {
                Way::Hand => self.hand_title(),
                _ => way.title().to_owned(),
            };
            // With nothing to commit this is the next step. The list with all of a
            // branch has one of its own.
            let ahead = matches!(way, Way::Push | Way::Pull | Way::Join);
            let free = repo.changes().is_empty() && repo.pane != Pane::Whole;
            let next = ahead && free || matches!(way, Way::Finish(_));
            let look = if next { Look::Primary } else { Look::Outline };
            // The message box and the list of branches say themselves what they need.
            let other = matches!(way, Way::Hand | Way::Branch);
            let (msg, hint) = match locked.as_deref().filter(|_| !other) {
                Some(why) => (None, why.to_owned()),
                None => (Some(way.call().into()), way.hint().to_owned()),
            };
            tip(press(title, look, msg), hint, tooltip::Position::Bottom)
        });
        let quit = status.operation.filter(|_| locked.is_none());
        let quit = quit.map(|operation| {
            let title = match (self.git_wide(), deeds(operation).1) {
                (false, long) if s.way.is_some() && !long.is_empty() => "İptal et",
                (_, long) => long,
            };
            press(format!("{title}…"), Look::Outline, Some(Act::Quit.into()))
        });
        // Somebody may want his commits after the ones of the others instead.
        let hand = (s.way == Some(Way::Join) && self.git_wide()).then(|| {
            let button = press(self.hand_title(), Look::Outline, Some(Call::Hand.into()));
            tip(button, Way::Hand.hint(), tooltip::Position::Bottom)
        });
        row![glyph(sign, tone, 16.), words, quit, hand, way]
    }
    pub(super) fn hand_title(&self) -> String {
        format!("{} bırak", to_name(self.current().chat.connection))
    }
    fn ended_line<'a>(
        &'a self,
        repo: &'a Repo,
        last: &'a Last,
        status: &Status,
        c: Ink,
    ) -> Row<'a, Msg> {
        let (sign, tone) = if last.failed {
            ("warn", c.red)
        } else {
            ("check", c.success)
        };
        let words = text(&last.words)
            .size(13)
            .line_height(iced::Pixels(18.))
            .color(c.fg)
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph);
        let outline = |title: String, call: Call| press(title, Look::Outline, Some(call.into()));
        let mut bar = row![glyph(sign, tone, 16.), words];
        let printed = !last.output.trim().is_empty();
        if printed && repo.side != Side::Output {
            bar = bar.push(outline("Çıktı".into(), Call::Output))
        }
        if last.page.is_some() {
            let button = press(OPEN, Look::Outline, Some(Ask::Look(true).into()));
            let hint = "GitHub’ın gh programı varsa burada, yoksa tarayıcıda açarsın.";
            bar = bar.push(tip(button, hint, tooltip::Position::Bottom))
        }
        if let Some((title, msg)) = &last.then {
            bar = bar.push(press(title, Look::Outline, Some(msg.clone())))
        }
        if last.redo {
            let again = Some(Msg::Work("/redo".into()));
            bar = bar.push(press("Yeniden uygula", Look::Outline, again))
        }
        if last.failed && last.what == What::Finish {
            let again = Call::Solve(Act::Finish);
            bar = bar.push(outline("Yeniden dene".into(), again))
        }
        if repo.strays() {
            bar = bar.push(outline("Adresi düzelt".into(), Call::Bind))
        } else if last.failed && last.words == BEHIND {
            bar = bar.push(outline("Al".into(), Call::Pull))
        } else if last.failed && last.what == What::Pull && state(status).way == Some(Way::Join) {
            let way = Way::Join;
            let button = outline(way.title().into(), way.call());
            bar = bar.push(tip(button, way.hint(), tooltip::Position::Bottom))
        } else if last.failed && (printed || super::state::plea(status).is_some()) {
            // What the page cannot do itself is work for the assistant.
            let button = outline(self.hand_title(), Call::Hand);
            bar = bar.push(tip(button, Way::Hand.hint(), tooltip::Position::Bottom))
        }
        bar.push(tool("close", "Kapat", Call::Dismiss.into(), c))
    }

    /// How far the menu of the reviews is from the right edge: the buttons
    /// after its own are to its right.
    pub(crate) fn review_end(&self) -> f32 {
        let near = self.current().ssh.is_none();
        let status = self.shown_repo().is_some_and(|r| r.status.is_some());
        let refresh = self.git_folder().is_some() || !near;
        12. + if refresh { 34. + 2. } else { 0. } + if status { 34. + 2. } else { 0. }
    }
    /// The menu behind the dots.
    pub(crate) fn git_menu(&self, c: Ink) -> Column<'_, Msg> {
        let row = |sign, title: &str, call: Call| entry(sign, title, call.into(), false, c);
        let shown = self.shown_repo();
        let there = shown.is_some_and(|repo| repo.far);
        let locked = there.then(|| self.far_locked()).flatten();
        let far = shown.is_some_and(Repo::tied);
        let mut list = Column::new().spacing(2);
        if let Some(why) = &locked {
            // What only needs a look is still there.
            let why = container(small(why.clone(), c.muted)).padding([6, 10]);
            list = list.push(why).push(line(c))
        } else if far {
            list = list
                .push(row("cloud", "Uzaktaki yenilikleri denetle", Call::Fetch))
                .push(row("pull", "Yenilikleri al", Call::Pull))
                .push(row("push", "Commit’leri gönder…", Call::Send))
        } else {
            list = list.push(row("link", "Uzak depo bağla…", Call::Bind))
        }
        list = list.push(row("branch", "Dal değiştir veya aç…", Call::Branches));
        let repo = shown.filter(|r| !r.halted());
        if let Some(whole) = repo.and_then(Repo::whole).filter(|_| locked.is_none()) {
            let main = cut(&clean(&whole.main), 18);
            if whole.behind > 0 {
                let title = format!("{main} dalındakileri al…");
                list = list.push(row("pull", &title, Call::Take(Source::Main)))
            } else {
                let title = format!("{main} dalına birleştir…");
                list = list.push(row("merge", &title, Call::Land))
            }
        }
        if repo.is_some_and(Repo::named) {
            list = list.push(row("merge", "Başka bir dalı birleştir…", Call::Merge))
        }
        if let Some(repo) = repo.filter(|_| locked.is_none()) {
            list = list.push(line(c));
            if repo.changes().is_empty() && repo.mends_not().is_none() {
                list = list.push(row("rename", super::amend::TITLE, Call::Amend))
            }
            if !repo.changes().is_empty() {
                list = list
                    .push(row("archive", super::away::PUT, Call::PutAside))
                    .push(row("trash", super::throw::CHOSEN, Call::Throw(None)))
            }
            if let Some(name) = repo.returns_next() {
                let title = format!("Atılanı geri getir: {}", cut(&name, 18));
                list = list.push(row("restore", &title, Call::Restore))
            }
        }
        let able = !there || self.far_able();
        let asked = shown.and_then(Repo::no_request).is_none() && far && able;
        let ask = |sign, title, card| row(sign, title, Call::Hub(Ask::Look(card)));
        let page = asked.then(|| {
            let state = ask("refresh", STATE, false);
            column![ask("globe", OPEN, true), state].spacing(2)
        });
        let open = self.editor().filter(|_| !there).map(|editor| {
            let title = format!("Projeyi {} ile aç", editor.name);
            order("external", title, Do::Open, Open::Project.into(), c)
        });
        if page.is_some() || open.is_some() {
            list = list.push(line(c)).push(page).push(open)
        }
        list
    }
    /// Who may look at the changes.
    pub(crate) fn review_menu(&self, c: Ink) -> Column<'_, Msg> {
        let t = self.current();
        let repo = self.shown_repo();
        let one = repo.and_then(|r| match &r.side {
            Side::File(path) | Side::Part(path) => Some((path.as_str(), r.own(path)?, r.narrowed)),
            _ => None,
        });
        let mut list = Column::new().spacing(2);
        let whole = repo.is_some_and(Repo::looks_at_whole);
        let mut scope = if whole { "--branch" } else { "--all" }.to_owned();
        if let Some((path, own, on)) = one {
            let name = path.rsplit('/').next().unwrap_or(path);
            let title = format!("Yalnızca {} incelensin", clean(name));
            list = list
                .push(switch(title, on, Call::Narrow.into(), c))
                .push(line(c));
            if on {
                scope = format!("{scope} {own}")
            }
        }
        let near = t.ssh.is_none();
        let check = if whole { Call::CheckWhole } else { Call::Check };
        // On another computer the check runs there. What the branch brings is
        // here already.
        let about = if near || whole {
            "Bu bilgisayarda çalışır, hiçbir yere bir şey göndermez."
        } else {
            ""
        };
        let shield = crate::view::icon("shield", c.muted);
        list = list.push(choice(
            shield,
            "Yerel denetim",
            about,
            None,
            Some(check.into()),
            c,
        ));
        let both = [(Connection::Codex, "codex"), (Connection::Claude, "claude")];
        let asks = |conn: Connection, title: String, line: String| {
            let mark = mark(conn.provider(), 17., c);
            choice(mark, title, "", None, Some(Msg::Work(line)), c)
        };
        // An Ortak from before on the other computer does not know the word.
        let able = near || self.ssh_link().is_some_and(|l| l.focus);
        let focus = repo.filter(|_| able).map(|r| r.focus).unwrap_or_default();
        if able {
            let each = Focus::EACH.map(|f| (f.title(), f == focus, Call::Focus(f).into()));
            let what = container(small("Codex veya Claude neye baksın?", c.muted));
            list = list.push(line(c)).push(what.padding([4, 10]));
            list = list.push(container(pills(each, c)).padding(Padding::from([0, 8]).bottom(4)))
        }
        let own = container(small("Aboneliğinle çalışır.", c.muted));
        list = list.push(own.padding(Padding::from([0, 10]).bottom(2)));
        for (conn, key) in both {
            let title = format!("{} incelesin…", short_name(conn));
            let words = ["/review", key, focus.option(), &scope];
            let words: Vec<_> = words.into_iter().filter(|w| !w.is_empty()).collect();
            list = list.push(asks(conn, title, words.join(" ")))
        }
        if near || self.ssh_link().is_some_and(|l| l.review && l.write) {
            let price = small(super::opinion::KEY, c.muted);
            let price = column![price, small(crate::view::PRICE, c.muted)];
            list = list.push(line(c)).push(container(price).padding([4, 10]));
            for (conn, key) in both {
                let title = format!("Satır seçip {} sor…", to_name(conn));
                list = list.push(asks(conn, title, format!("/review {key} --select {scope}")))
            }
        }
        let auto = repo.is_some_and(|r| r.auto);
        let msg = Call::Auto(!auto).into();
        list.push(line(c))
            .push(switch("Her turdan sonra yerel denetim yap", auto, msg, c))
    }
}

/// The highest thing in the line is a button. It keeps its height without one.
pub(super) fn stripe<'a>(bar: Row<'a, Msg>, end: f32) -> El<'a> {
    let bar = row![bar.align_y(Center), space().height(STRIP - 10.)];
    container(bar.align_y(Center))
        .width(Fill)
        .padding(Padding::new(5.).left(14).right(end))
        .into()
}
/// A row that is ticked or not.
pub(crate) fn switch<'a>(title: impl Into<String>, on: bool, msg: Msg, c: Ink) -> El<'a> {
    let tick = tick(on.then_some("check"), false, c);
    choice(tick, title, "", None, Some(msg), c)
}
fn running<'a>(run: &'a Run, c: Ink) -> Row<'a, Msg> {
    let title = text(run.title())
        .size(13)
        .font(weight(Weight::Medium))
        .color(c.fg)
        .wrapping(text::Wrapping::None);
    let passed = small(time::elapsed(run.since.elapsed().as_secs()), c.muted);
    let line = fit(run.line())
        .size(12.5)
        .font(crate::theme::mono())
        .color(c.muted)
        .width(Fill);
    let stop = run.stops().then(|| Msg::from(Call::Stop));
    let stop = press("Durdur", Look::Outline, stop);
    row![glyph("clock", c.fg, 16.), title, passed, line, stop]
}
/// The branch, which leads to the others when it is on this computer.
fn branch<'a>(status: &Status, narrow: bool, near: bool, c: Ink) -> El<'a> {
    let (name, tone) = match &status.head {
        Head::Branch(name) | Head::Unborn(name) => (clean(name), c.fg),
        Head::Detached(id) if id.is_empty() => ("dal yok".into(), c.gold),
        Head::Detached(id) => (format!("{id}, dal yok"), c.gold),
    };
    let name = text(cut(&name, if narrow { 22 } else { NAME }))
        .size(14)
        .font(weight(Weight::Semibold))
        .color(tone)
        .wrapping(text::Wrapping::None);
    let down = near.then(|| glyph("down", c.muted, 14.));
    let face = row![glyph("branch", c.muted, 16.), name, down];
    let face = face.spacing(7).align_y(Center).height(Fill);
    if !near {
        return container(face).height(30).padding([0, 8]).into();
    }
    let msg = Msg::from(Call::Branches);
    let face = button(face)
        .height(30)
        .padding([0, 8])
        .style(|t, s| control(t, s, false))
        .on_press(msg.clone());
    let hint = if status.default {
        "Deponun varsayılan dalı\nDal değiştir veya aç"
    } else {
        "Dal değiştir veya aç"
    };
    tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
}
impl App {
    /// Why nothing is known about the folder: there is no repository, or Git cannot read it.
    /// `retry` looks again.
    pub(super) fn troubled<'a>(&'a self, repo: &'a Repo, retry: Msg, c: Ink) -> El<'a> {
        let again = || Some(press("Yeniden dene", Look::Outline, Some(retry.clone())));
        if let Some(run) = &repo.run {
            return hollow("clock", run.title(), "", c);
        }
        let mut choose = (repo.trouble == NONE)
            .then(|| self.choose_page(c))
            .flatten();
        if let Some(last) = repo.last.as_ref().filter(|l| l.failed) {
            // A typed command fails here as long as no repository is chosen.
            let page = choose.take().filter(|_| last.what == What::Other);
            return page.unwrap_or_else(|| empty("warn", &last.words, "", again(), c));
        }
        match repo.trouble.as_str() {
            "" => hollow("clock", "Depo okunuyor…", "", c),
            NONE => choose.unwrap_or_else(|| self.start_page(c)),
            other => empty("warn", other, "", again(), c),
        }
    }
}
