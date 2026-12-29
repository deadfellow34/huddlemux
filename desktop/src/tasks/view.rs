//! The panel below the chat: what is started at the top, the jobs and the
//! commands of the project at the left, the output of one job at the right.
use super::{Act, FIELD, Kind, NUMBERED, QUESTION, review, told};
use crate::lang::text;
use crate::{
    anew::anew,
    app::{App, Doc, Msg},
    fit,
    header::HEADER_H,
    kit::{
        Look, SCROLL_LANE, field, heading, ink, lamp, mark_in, press, scroll, scroll_both,
        segmented, tip,
    },
    layer::focusable,
    navigation::{copying, toggle, tool},
    prose::{Page, Place},
    shortcuts::Do,
    theme::{Ink, control, mono, surface, weight},
    toast::Copied,
    view::{El, PRICE, glyph, line, small, to_name},
};
use huddlemux_core::{
    chores::pages,
    connection::Connection,
    git::opinion::Question,
    jobs::{Brief, State},
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, row, space, tooltip},
};

/// Height of a row of the list, and of the bar over the panel.
const ROW: f32 = 32.;
const BAR: f32 = 50.;
/// The title of the panel is left out below this width, and the list is
/// narrower below that one.
const TITLED: f32 = 900.;
const NARROW: f32 = 700.;
/// The widest a text is set, as in the chat.
const MEASURE: f32 = 736.;
/// Lines of an output that are drawn. All of it can be copied.
const LINES: usize = 1500;
/// Size of an output, and the height of one of its lines.
const SIZE: f32 = 12.5;
pub(super) const LINE: f32 = SIZE * 1.5;

/// "PowerShell’de", where a line of a shell runs.
pub(crate) fn in_shell() -> &'static str {
    match huddlemux_core::jobs::shells::now() {
        _ if !cfg!(windows) => "Kabukta",
        Some("cmd") => "Komut İstemi’nde",
        Some("bash") => "Git Bash’te",
        Some("wsl") => "WSL’de",
        _ => "PowerShell’de",
    }
}
/// Colour of an assistant by the name the core gives a job.
fn assistant(b: &Brief) -> Option<Connection> {
    [Connection::Codex, Connection::Claude]
        .into_iter()
        .find(|conn| b.who.starts_with(crate::view::short_name(*conn)))
}
fn tone(b: &Brief, c: Ink) -> Color {
    match b.state {
        State::Running => assistant(b).map_or(c.fg, |conn| c.provider(conn.provider())),
        State::Done => c.success,
        State::Failed => c.red,
        State::Stopped => c.muted,
    }
}
fn sign<'a>(b: &Brief, c: Ink) -> El<'a> {
    let tone = tone(b, c);
    let sign = match b.state {
        State::Running => lamp(tone),
        State::Done => glyph("check", tone, 14.),
        State::Failed => glyph("warn", tone, 14.),
        State::Stopped => glyph("stop", tone, 13.),
    };
    container(sign).center_x(16).into()
}
/// "Çalışıyor, 12sn"
fn standing(b: &Brief) -> String {
    format!("{}, {}", told(b), time::elapsed(b.seconds))
}
/// The last lines of a long output, and how many are not shown.
fn last(output: &str) -> (&str, usize) {
    let count = output.lines().count();
    if count <= LINES {
        return (output, 0);
    }
    let from = output.match_indices('\n').nth(count - LINES - 1);
    (&output[from.map_or(0, |(at, _)| at + 1)..], count - LINES)
}

impl App {
    /// It stands beside the sidebar, as wide as the chat with its margins.
    pub(crate) fn tasks_panel(&self, c: Ink) -> El<'_> {
        let width = self.pane_width();
        let some = !self.task_list().briefs.is_empty()
            || !self.project_commands().is_empty()
            || !self.current().chores().is_empty();
        let list = match some {
            true if width < NARROW => 216.,
            true => 288.,
            false => 0.,
        };
        let rows = some.then(|| {
            let edge = container(space()).width(1).height(Fill);
            row![
                container(self.task_rows(c)).width(list).height(Fill),
                edge.style(move |_| surface(c.edge, Color::TRANSPARENT, 0.))
            ]
        });
        let page = container(self.task_page(width - list - 1., c));
        let body = row![rows, page.width(Fill).height(Fill)];
        let height = if self.tasks_whole() {
            self.height - HEADER_H - 1.
        } else if self.big {
            self.height * 0.64
        } else {
            self.prefs.bottom.min(self.height * 0.44)
        };
        // What went wrong stands above the message box, which is not in view now.
        let error = self.tasks_whole() && !self.current().error.is_empty();
        let error = error.then(|| container(self.trouble(c)).padding([10, 12]));
        container(column![self.task_bar(width, c), line(c), error, body])
            .width(Fill)
            .height(height)
            .style(move |_| surface(c.panel, Color::TRANSPARENT, 0.))
            .into()
    }
    /// What to start, and with whom.
    fn task_bar(&self, width: f32, c: Ink) -> El<'_> {
        let far = self.current().ssh.is_some();
        let title = (width >= TITLED).then(|| {
            text("Görevler")
                .size(14.5)
                .font(weight(Weight::Semibold))
                .color(c.fg)
        });
        let kinds = Kind::ALL.into_iter().filter(|k| !far || *k != Kind::Tree);
        let kinds = kinds.map(|k| (k.title(), k == self.desk.kind, Act::Kind(k).into()));
        let may = self.may_work();
        let asks = if may && self.in_shell() {
            format!("{} çalışacak satır", in_shell())
        } else if may {
            self.desk.kind.asks(width >= TITLED)
        } else {
            "Önce mesaj kutusunun üstünden yazmayı aç".into()
        };
        let words = field(&asks, self.task_text()).id(FIELD).padding([7, 10]);
        let words = if may {
            words.on_input(Msg::ActionText).on_submit(Act::Go.into())
        } else {
            words
        };
        let shell = (self.desk.kind == Kind::Command && !far).then(|| {
            let on = self.in_shell();
            let hint = format!("{} çalıştır, | ve $ gibi işaretler de çalışır", in_shell());
            toggle("shell", hint, Act::Shell(!on).into(), on, c)
        });
        let ready = may && !self.task_text().trim().is_empty();
        let go = press(
            self.desk.kind.verb(),
            Look::Primary,
            ready.then(|| Act::Go.into()),
        );
        let (sign, hint) = if self.big {
            ("down", "Paneli küçült")
        } else {
            ("rise", "Paneli büyüt")
        };
        let close = Do::Tasks.hint("Paneli kapat");
        row![
            title,
            segmented(kinds, c),
            shell,
            words.width(Fill),
            go,
            row![
                tool(sign, hint, Msg::Big, c),
                tool("close", close, Msg::Tasks, c)
            ]
            .spacing(2)
        ]
        .spacing(10)
        .align_y(Center)
        .height(BAR)
        .padding(Padding::ZERO.left(16).right(10))
        .into()
    }
    /// The jobs, newest first, and what the project offers.
    fn task_rows(&self, c: Ink) -> El<'_> {
        let list = self.task_list();
        let mut rows = Column::new().spacing(1);
        for b in &list.briefs {
            rows = rows.push(job(b, list.selected == Some(b.id), c))
        }
        let beside = self.beside_rows(list.briefs.is_empty(), c);
        let first = list.briefs.is_empty() && beside.is_none();
        rows = rows.push(beside);
        let commands = self.project_commands();
        if !commands.is_empty() {
            let above = if first { 2. } else { 12. };
            let title = container(heading("Projenin komutları", c));
            rows = rows.push(title.padding(Padding::new(8.).top(above).bottom(4)))
        }
        for (line, kept) in commands {
            rows = rows.push(offer(line, kept, c))
        }
        let pad = Padding::new(8.).right(8. + SCROLL_LANE);
        scroll(rows.padding(pad).width(Fill)).height(Fill).into()
    }
    fn task_page(&self, width: f32, c: Ink) -> El<'_> {
        let Some(b) = self.task() else {
            return self.no_task(c);
        };
        let asking = self.desk.asking && self.may_ask(b);
        let ask = asking.then(|| self.task_question(b, c));
        let page = column![
            self.task_head(b, width, c),
            ask,
            if asking {
                self.task_lines(width, c)
            } else {
                self.task_output(b, width, c)
            }
        ];
        // Each job opens at its own place.
        anew(b.id as u64, page.height(Fill).into())
    }
    /// A question about the output goes to the API: it needs an output that is
    /// complete, and over SSH a computer that knows about it.
    fn may_ask(&self, b: &Brief) -> bool {
        let link = self.ssh_link().is_none_or(|l| l.write && l.review);
        b.state != State::Running && !self.task_list().output.is_empty() && link
    }
    /// The name of a job, how it stands, and what can be done with it.
    fn task_head(&self, b: &Brief, width: f32, c: Ink) -> El<'_> {
        let title = fit::own(&b.title).size(13.5).color(c.fg);
        let title = if b.agent() {
            title.font(weight(Weight::Medium))
        } else {
            title.font(mono())
        };
        let state = (width >= 420.).then(|| {
            let ink = if b.state == State::Failed {
                c.red
            } else {
                c.muted
            };
            small(standing(b), ink)
        });
        let output = !self.task_list().output.trim().is_empty();
        let done = self.just_copied(Copied::Output);
        let mut tools = row![].spacing(1).align_y(Center);
        let runs = !b.agent() && b.state == State::Running;
        let page = runs.then(|| pages::page(&self.task_list().output));
        if let Some(url) = page.flatten() {
            tools = tools.push(crate::server::task_button(b.id, &url))
        }
        if output {
            tools = tools
                .push(tool("quote", "Çıktıyı mesaja ekle", Act::Hand.into(), c))
                .push(copying("Çıktıyı kopyala", Act::Copy.into(), done, c))
        }
        if self.may_ask(b) {
            tools = tools.push(tool("ask", "Çıktı hakkında sor", Act::Ask.into(), c))
        }
        if !b.line.is_empty() {
            let commands = self.project_commands();
            let kept = commands.iter().any(|(line, kept)| *kept && *line == b.line);
            if !kept {
                let keep = Act::Keep(b.line.clone(), true).into();
                tools = tools.push(tool("pin", "Projenin komutlarına ekle", keep, c))
            }
            if b.state != State::Running {
                let again = Act::Run(b.line.clone()).into();
                tools = tools.push(tool("refresh", "Yeniden çalıştır", again, c))
            }
        }
        let stop = (b.state == State::Running && self.may_work()).then(|| {
            let msg = Msg::Work(format!("/stop {}", b.id));
            container(press("Durdur", Look::Danger, Some(msg))).padding(Padding::ZERO.left(6))
        });
        row![
            sign(b, c),
            container(title).width(Fill).clip(true),
            state,
            tools,
            stop
        ]
        .spacing(9)
        .align_y(Center)
        .height(42)
        .padding(Padding::ZERO.left(14).right(10))
        .into()
    }
    /// The question, which lines go along with it, and to whom. Enter asks the
    /// assistant of the chat.
    fn task_question(&self, b: &Brief, c: Ink) -> El<'_> {
        let t = self.current();
        let typed = t.output_question.as_str();
        let reach = Question::lines(&self.task_list().output, typed);
        let (range, question) = Question::ranged(typed);
        let ready = reach.is_ok() && !question.is_empty() && !t.waiting();
        let send = |conn: Connection| {
            let msg = Msg::AskOutput(b.id, conn.provider().bin());
            ready.then_some(msg)
        };
        let ask = |conn, look| press(format!("{} sor", to_name(conn)), look, send(conn));
        let (one, other) = match t.chat.connection {
            Connection::Codex | Connection::OpenAI => (Connection::Codex, Connection::Claude),
            _ => (Connection::Claude, Connection::Codex),
        };
        let words = field("Bu çıktı hakkında ne sormak istiyorsun?", typed)
            .id(QUESTION)
            .on_input(Msg::OutputQuestion)
            .on_submit_maybe(send(one));
        let form = row![
            words.width(Fill),
            ask(one, Look::Primary),
            ask(other, Look::Outline)
        ];
        let (hint, tone) = match reach {
            Err(why) => (why, c.gold),
            Ok((from, to)) => {
                let count = to - from + 1;
                let lines = match range {
                    Some(_) => format!("Sorunla birlikte bu {count} satır gider."),
                    None => format!(
                        "Sorunla birlikte son {count} satır gider. Başka satırlar için başına 12-30 gibi bir aralık yaz."
                    ),
                };
                (format!("{lines} {PRICE}"), c.muted)
            }
        };
        column![form.spacing(8).align_y(Center), small(hint, tone)]
            .spacing(6)
            .padding(Padding::ZERO.left(14).right(12).bottom(10))
            .into()
    }
    /// The output with the numbers of its lines. Those that go along stand out.
    fn task_lines(&self, width: f32, c: Ink) -> El<'_> {
        let output = self.task_list().output.trim_end();
        let lines: Vec<_> = output.lines().collect();
        let first = lines.len().saturating_sub(LINES);
        let measure = |words: &str| crate::fit::measure(words, SIZE, mono());
        let lane = measure(&lines.len().to_string());
        let longest = lines[first..].iter().max_by_key(|l| l.chars().count());
        let longest = longest.map_or(0., |line| measure(line));
        let wide = (lane + 18. + longest + 32.).max(width - SCROLL_LANE);
        // From one line up to another that does not belong to it.
        let part = |from: usize, to: usize, goes: bool| {
            let (from, to) = (from.max(first), to.max(first));
            let numbers: Vec<_> = (from + 1..=to).map(|n| n.to_string()).collect();
            let numbers = text(numbers.join("\n"))
                .size(SIZE)
                .line_height(1.5)
                .font(mono())
                .align_x(iced::Alignment::End)
                .width(lane)
                .color(if goes { c.fg } else { c.muted });
            let words = iced_selection::text(lines[from..to].join("\n"))
                .size(SIZE)
                .line_height(1.5)
                .font(mono())
                .wrapping(text::Wrapping::None)
                .style(ink(if goes { c.fg } else { c.muted }));
            (from < to).then(|| {
                container(row![numbers, words].spacing(18))
                    .padding([0, 14])
                    .width(wide)
                    .style(move |_| match goes {
                        true => surface(c.active, Color::TRANSPARENT, 0.),
                        false => container::Style::default(),
                    })
            })
        };
        let reach = Question::lines(output, &self.current().output_question);
        let (from, to) = reach.map_or((lines.len(), lines.len()), |(from, to)| (from - 1, to));
        let parts = column![
            part(first, from, false),
            part(from, to, true),
            part(to, lines.len(), false)
        ];
        scroll_both(parts.padding(Padding::ZERO.bottom(12)))
            .id(NUMBERED)
            .anchor_bottom()
            .width(Fill)
            .height(Fill)
            .into()
    }
    fn task_output(&self, b: &Brief, width: f32, c: Ink) -> El<'_> {
        let output = &self.task_list().output;
        let pad = Padding::ZERO.left(14).right(14).bottom(14);
        if output.trim().is_empty() {
            let words = match b.state {
                State::Running => "Henüz bir şey yazmadı.",
                _ => "Bir şey yazmadan bitti.",
            };
            return container(small(words, c.muted)).padding(pad.top(2)).into();
        }
        if let Some((_, docs)) = &self.desk.answer {
            let room = width - 28. - SCROLL_LANE;
            let words: El = match &docs[..] {
                [doc] if !review(b) => {
                    let words = answer(0, doc, 14.5, room.min(MEASURE), c);
                    container(words).max_width(MEASURE).into()
                }
                // What a review found, each with a way into the message.
                docs => {
                    let rows = docs.iter().enumerate().map(|(i, doc)| {
                        let words = answer(i, doc, 13.5, room - 68., c);
                        let add = Msg::AddFinding(doc.raw.clone());
                        // The first line stands beside the sign.
                        let words = container(words).padding(Padding::ZERO.top(7));
                        let key = i as u64 + 1;
                        let there = self.shows_find(b.id, key);
                        let show = crate::along::Act::ToFind(Some(key)).into();
                        let show = there.then(|| tool("diff", "Farkta göster", show, c));
                        row![words, show, tool("quote", "Mesaja ekle", add, c)]
                            .spacing(if there { 2 } else { 10 })
                            .into()
                    });
                    crate::kit::sheet(rows, Padding::from([10, 12]), c)
                }
            };
            return scroll(container(words).padding(pad.top(2)).width(Fill))
                .height(Fill)
                .into();
        }
        let (shown, hidden) = last(output);
        let cut = (hidden > 0).then(|| {
            small(
                format!("Son {LINES} satır. Öncekiler kopyaladığında gelir."),
                c.muted,
            )
        });
        let words = iced_selection::text(shown.trim_end())
            .size(SIZE)
            .line_height(1.5)
            .font(mono())
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
            .style(ink(c.fg));
        // A running job is read from its end.
        scroll(column![cut, words].spacing(8).padding(pad.top(2)))
            .anchor_bottom()
            .width(Fill)
            .height(Fill)
            .into()
    }
}
/// Part `i` of the answer of an assistant.
fn answer(i: usize, doc: &Doc, size: f32, room: f32, c: Ink) -> El<'_> {
    let page = Page::new(c, size, room, Place::Task(i), doc);
    let parts = doc.pieces.iter().map(|p| page.view(p.items(&doc.raw)));
    Column::with_children(parts).spacing(12).width(Fill).into()
}
/// A row of the list.
pub(super) fn listed<'a>(words: impl Into<El<'a>>, chosen: bool, msg: Msg) -> El<'a> {
    let face = button(words)
        .width(Fill)
        .height(ROW)
        .padding([0, 8])
        .style(move |t, s| control(t, s, chosen))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
fn job<'a>(b: &Brief, chosen: bool, c: Ink) -> El<'a> {
    let who = assistant(b).map(|conn| mark_in(conn.provider(), 14., c.muted));
    let title = fit::own(&b.title).size(13.).color(c.fg).width(Fill);
    let words = row![
        sign(b, c),
        who,
        title,
        small(time::elapsed(b.seconds), c.muted)
    ];
    let words = words.spacing(8).align_y(Center).height(Fill);
    let row = listed(words, chosen, Msg::Work(format!("/output {}", b.id)));
    let about = if b.who.is_empty() {
        b.title.clone()
    } else {
        format!("{}\n{}\n{}", b.title, standing(b), b.dir)
    };
    tip(row, about, tooltip::Position::Top)
}
/// A command that can be run. One the user kept can be taken out again.
fn offer<'a>(line: &str, kept: bool, c: Ink) -> El<'a> {
    let title = fit::own(line)
        .size(12.5)
        .font(mono())
        .color(c.fg)
        .width(Fill);
    let words = row![container(glyph("play", c.muted, 13.)).center_x(16), title];
    let words = words.spacing(8).align_y(Center).height(Fill);
    let run = listed(words, false, Act::Run(line.into()).into());
    if !kept {
        return run;
    }
    let drop = tool(
        "close",
        "Projenin komutlarından çıkar",
        Act::Keep(line.into(), false).into(),
        c,
    );
    row![container(run).width(Fill), drop]
        .align_y(Center)
        .into()
}
