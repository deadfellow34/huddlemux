//! The questions of an assistant: one at a time, with its choices below it. An
//! answer in own words is written in the message box under the card.
use super::{Act, Card, Key, reply::Reply, stacked};
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab},
    bleed::bleed,
    fit::fit,
    kit::{Look, field, keys, press, radio, tick, tip},
    layer::focusable,
    theme::{Ink, control, weight},
    view::{El, cut, glyph, small, to_name},
    worker::Request,
};
use huddlemux_core::stream::{Answer, Ask, Question};
use iced::{
    Alignment::Center,
    Border,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, Row, button, column, container, row, space, tooltip},
};

/// Room for the sign of a choice.
const SIGN: f32 = 16.;
/// The tint of a row reaches this far over the text around it.
const OVER: f32 = 10.;
/// Below this height of the window a choice is a single line.
const LOW: f32 = 625.;
/// The field for an answer that must not be readable on the screen.
pub(super) const SECRET: &str = "secret-answer";

/// A choice, or the answer in own words.
pub(super) struct Line<'a> {
    pub many: bool,
    pub on: bool,
    /// What is under the title stands beside it.
    pub flat: bool,
    pub title: El<'a>,
    pub under: Option<El<'a>>,
    /// The digit that takes it.
    pub digit: Option<usize>,
}
impl<'a> Line<'a> {
    fn face(self, c: Ink) -> El<'a> {
        let sign = if self.many {
            tick(self.on.then_some("check"), false, c)
        } else {
            radio(self.on, c)
        };
        let words: El = if self.flat {
            let words = row![self.title, self.under].spacing(10);
            words.align_y(Center).width(Fill).into()
        } else {
            let words = column![self.title, self.under].spacing(2);
            words.width(Fill).into()
        };
        row![
            // Beside the first line of the words.
            container(sign).width(SIGN).padding(Padding::ZERO.top(1)),
            words,
            self.digit.map(|n| keys(&n.to_string(), c))
        ]
        .spacing(10)
        .into()
    }
    pub fn view(self, msg: Msg, c: Ink) -> El<'a> {
        let on = self.on;
        let air = if self.flat { 5. } else { 7. };
        let face = button(self.face(c))
            .width(Fill)
            .padding([air, OVER])
            .style(move |theme, status| {
                let mut style = control(theme, status, false);
                if on {
                    style.background = Some(c.active.into());
                    style.border = Border::default().rounded(8).width(1).color(c.edge)
                }
                style
            })
            .on_press(msg.clone());
        bleed(focusable(face.into(), msg), OVER)
    }
}
pub(super) fn title<'a>(words: &str, c: Ink) -> El<'a> {
    crate::lang::own(words.to_owned())
        .size(13.5)
        .font(weight(Weight::Medium))
        .color(c.fg)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}
/// All questions of a request; the answered ones carry a tick.
fn steps<'a>(ask: &Ask, reply: &Reply, key: Key, c: Ink) -> El<'a> {
    let mut bar = row![].spacing(4);
    for (i, (q, row)) in ask.questions.iter().zip(&reply.rows).enumerate() {
        let name = if q.title.is_empty() {
            crate::lang::say(&format!("Soru {}", i + 1)).into_owned()
        } else {
            cut(&q.title, 24)
        };
        let here = i == reply.at;
        let done = (!row.words(q).is_empty()).then(|| glyph("check", c.success, 12.));
        let name = crate::lang::own(name)
            .size(13)
            .color(if here { c.fg } else { c.muted })
            .wrapping(text::Wrapping::None);
        let msg = Msg::Permit(key, Act::Turn(i));
        let face = button(row![done, name].spacing(5).align_y(Center))
            .padding([4., OVER])
            .style(move |theme, status| {
                let mut style = control(theme, status, false);
                if here {
                    style.background = Some(c.active.into())
                }
                style
            })
            .on_press(msg.clone());
        bar = bar.push(focusable(face.into(), msg))
    }
    let bar = container(bleed(bar.wrap().into(), OVER));
    bar.padding(Padding::ZERO.top(4)).into()
}

impl App {
    pub(super) fn question_card<'a>(
        &'a self,
        r: &'a Request,
        head: Row<'a, Msg>,
        c: Ink,
    ) -> El<'a> {
        let t = self.current();
        let reply = &t.reply;
        let Some((key, q)) = t.question() else {
            return space().into();
        };
        let act = |act| Msg::Permit(key, act);
        let alone = r.ask.questions.len() == 1;
        let head = if alone && !q.title.is_empty() && !q.text.is_empty() {
            head.push(small(cut(&q.title, 32), c.muted))
        } else {
            head
        };
        let body = Column::new()
            .spacing(10)
            .width(Fill)
            .push(asked(q, self.height < LOW, c))
            .push(choices(t, key, q, self.height < LOW, c));
        let count = r.ask.questions.len();
        let answered = reply.answered(&r.ask);
        let last = reply.last(&r.ask);
        let short = r.short().map(|left| {
            let words = format!("{left} sn içinde yanıtlamazsan soru yanıtsız sayılır");
            small(words, c.gold)
        });
        let skip = reply.ready().then(|| act(Act::Give(Answer::Deny)));
        let left = row![
            press("Yanıtlamadan geç", Look::Outline, skip),
            (!reply.begun()).then(|| keys("Esc", c))
        ]
        .spacing(6);
        let open = (last && answered > 0 && answered < count)
            .then(|| small(format!("{} soru yanıtsız", count - answered), c.muted));
        let back = (reply.at > 0)
            .then(|| press("Geri", Look::Outline, Some(act(Act::Turn(reply.at - 1)))));
        let go = if last {
            let ready = reply.ready() && answered > 0;
            press("Yanıtla", Look::Primary, ready.then(|| act(Act::Go)))
        } else {
            press("Sonraki soru", Look::Primary, Some(act(Act::Go)))
        };
        Card {
            head: head.into(),
            under: (!alone).then(|| steps(&r.ask, reply, key, c)),
            body: body.into(),
            lines: stacked(short.into_iter().collect()),
            left: left.align_y(Center).into(),
            right: row![open, back, go].spacing(10).align_y(Center).into(),
            height: self.room(0.42),
        }
        .view(c)
    }
}
/// What is asked.
fn asked<'a>(q: &'a Question, flat: bool, c: Ink) -> El<'a> {
    const MANY: &str = "Birden fazlasını seçebilirsin.";
    let words = if q.text.is_empty() { &q.title } else { &q.text };
    let many = q.many && !q.options.is_empty();
    let words = match many && flat {
        true => format!("{words} {}", crate::lang::say(MANY)),
        false => words.clone(),
    };
    let words = crate::lang::own(words)
        .size(14)
        .line_height(1.45)
        .color(c.fg)
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph);
    let more = (many && !flat).then(|| small(MANY, c.muted));
    column![words, more].spacing(4).into()
}
/// The first line of the answer in own words. The box below shows it in full.
fn own<'a>(words: &str, c: Ink) -> El<'a> {
    let line = words.lines().next().unwrap_or_default().to_owned();
    fit(line).size(13.).color(c.fg).width(Fill).into()
}
fn choices<'a>(t: &'a Tab, key: Key, q: &'a Question, flat: bool, c: Ink) -> El<'a> {
    let (reply, who) = (&t.reply, t.chat.connection);
    let row = &reply.rows[reply.at];
    let keyed = t.draft.is_empty();
    let mut list = Column::new().spacing(3).width(Fill);
    for (i, o) in q.options.iter().enumerate() {
        let under = (!o.detail.is_empty()).then(|| match flat {
            true => fit(o.detail.as_str())
                .size(12.)
                .color(c.muted)
                .width(Fill)
                .into(),
            false => small(o.detail.as_str(), c.muted),
        });
        let line = Line {
            many: q.many,
            on: row.picked.contains(&i),
            flat,
            title: title(&o.label, c),
            under,
            digit: (keyed && i < 9).then_some(i + 1),
        };
        let line = line.view(Msg::Permit(key, Act::Pick(i)), c);
        list = list.push(match flat && !o.detail.is_empty() {
            true => tip(line, o.detail.clone(), tooltip::Position::Top),
            false => line,
        })
    }
    let words = row.own.trim();
    if q.secret && q.free {
        let input = field("Yanıtın", &row.own)
            .id(SECRET)
            .secure(true)
            .on_input(move |s| Msg::Permit(key, Act::Secret(s)))
            .on_submit(Msg::Permit(key, Act::Go));
        let hint = format!("Ekranda gizlenir, {} olduğu gibi gider.", to_name(who));
        list = list.push(
            container(column![input, small(hint, c.muted)].spacing(6))
                .padding(Padding::ZERO.top(if q.options.is_empty() { 0 } else { 6 })),
        )
    } else if q.free && !q.options.is_empty() {
        let on = row.owns(q);
        let under: El<'_> = if words.is_empty() || !on && reply.typed {
            small("Aşağıdaki kutuya yaz.", c.muted)
        } else {
            own(words, c)
        };
        let line = Line {
            many: q.many,
            on,
            flat,
            title: title("Kendi yanıtın", c),
            under: Some(under),
            digit: None,
        };
        list = list.push(line.view(Msg::Permit(key, Act::Own), c))
    } else if q.free && !reply.typed && !keyed {
        // It was begun before the question came.
        let msg = Msg::Permit(key, Act::Own);
        let take = press("Kutudaki metni yanıt say", Look::Outline, Some(msg));
        list = list.push(row![take])
    } else if q.free && words.is_empty() {
        list = list.push(small("Yanıtını aşağıdaki kutuya yaz.", c.muted))
    } else if q.free {
        list = list.push(own(words, c))
    }
    list.into()
}
