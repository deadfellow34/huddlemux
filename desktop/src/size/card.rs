//! The first part of the card of `/context`: how full the chat is, and how much it may keep.
use super::{AWAY, Act, Can, cuts};
use crate::{
    app::{App, Msg, Tab},
    details::gauge,
    kit::{Look, notice, press, setting, switch},
    lang::text,
    theme::{Ink, weight},
    view::{El, short_name, small},
};
use huddlemux_core::{
    connection::Connection,
    context_size::{self as sizes, CREW, PRICE, Size, short},
    indicators::Context,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    font::Weight,
    widget::{Column, Row, column, row, space},
};

const TITLE: &str = "Bağlam boyutu";
/// Wide enough for "1.000.000".
const FIELD: f32 = 150.;

/// The sizes to choose from, one button each. Also for a page that only asks for this.
pub(crate) fn choices<'a>(
    can: Can,
    now: Size,
    msg: impl Fn(Size) -> Msg,
) -> iced::widget::row::Wrapping<'a, Msg> {
    let button = |size: Size| {
        let on = can.same(size, now);
        let look = if on { Look::Primary } else { Look::Outline };
        press(can.title(size), look, Some(msg(size)))
    };
    let all = can.choices(now).into_iter().map(button);
    Row::with_children(all)
        .spacing(8)
        .wrap()
        .vertical_spacing(8)
}
/// "106K / 258K" beside how much that is, over a bar.
fn full<'a>(context: Context, c: Ink) -> El<'a> {
    let title = |words: String| text(words).size(14).font(weight(Weight::Semibold));
    let (Some(percent), Some(used), Some(all)) =
        (context.percent(), context.used, context.capacity)
    else {
        let words = "Ne kadarının dolduğu ilk yanıttan sonra görünür.";
        return column![title(TITLE.into()).color(c.fg), small(words, c.muted)]
            .spacing(6)
            .into();
    };
    let tone = crate::composer::tone(percent, c);
    let ink = if tone == c.muted { c.fg } else { tone };
    let bar = if tone == c.muted { c.link() } else { tone };
    let about = if context.estimated { "≈ " } else { "" };
    let numbers = format!("{about}{} / {}", short(used), short(all));
    let head = row![
        title(TITLE.into()).color(c.fg),
        space().width(Fill),
        small(numbers, c.muted),
        title(format!("%{percent:.0} dolu")).color(ink),
    ];
    column![
        head.spacing(10).align_y(Center),
        gauge(percent, bar, c.edge)
    ]
    .spacing(8)
    .into()
}
impl Tab {
    /// Why the assistant reports something else than the size of the chat.
    fn size_differs(&self, tokens: Option<u64>) -> Option<String> {
        let conn = self.chat.connection;
        let (told, name) = (self.state.capacity.filter(|n| *n > 0)?, short_name(conn));
        // Two ways to round are no difference.
        let other = |n: u64| told.abs_diff(n) * 100 > n;
        if let Some(n) = tokens.filter(|n| conn == Connection::Claude && told > *n && other(*n)) {
            let (told, own) = (short(told), short(n));
            return Some(format!(
                "Doluluk modelin tamamına göre gösterilir ({told}). Bu sohbet {own} ile çalışır."
            ));
        }
        let went = self.size.went.filter(|w| w.conn == conn)?;
        let new = self.state.measured.is_some() && self.state.measured != went.before;
        let (asked, told) = (short(went.tokens), short(told));
        (new && other(went.tokens)).then(|| {
            format!("{asked} istendi, {name} {told} bildirdi. Modelin veya hesabının sınırı bu olabilir.")
        })
    }
}
impl App {
    pub(crate) fn size_part(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let (can, now) = (self.can_size(t), self.size_now(t));
        let msg = |act: Act| Msg::ContextSize(t.id, act);
        let mut body = column![full(t.state.context_snapshot(), c)].spacing(14);
        if let Err(why) = self.may_size(can) {
            let tone = if why == AWAY { c.muted } else { c.fg };
            let room = self.may_compact().then(|| {
                press(
                    "Sohbeti şimdi özetle",
                    Look::Outline,
                    Some(msg(Act::Compact)),
                )
            });
            return body.push(small(why, tone)).push(room).into();
        }
        body = body
            .push(choices(can, now, |size| msg(Act::Pick(size))))
            .push(self.own_number(c));
        if let Some((used, tokens)) = t.size.asked.and_then(|s| cuts(can, s, t.state.context)) {
            body = body.push(shrinks(used, tokens, msg, c))
        }
        if let Some((words, refused)) = &t.size.said {
            let (sign, tone) = match refused {
                true => ("warn", c.gold),
                false => ("check", c.success),
            };
            body = body.push(notice(sign, tone, words.clone(), c))
        }
        body.push(self.size_lines(can, now, c))
            .push(self.for_new_chats(can, now, c))
            .into()
    }
    fn own_number(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let msg = |act: Act| Msg::ContextSize(t.id, act);
        let id = t.id;
        let typed = &t.size.typed;
        let field = crate::kit::field("750K", typed)
            .id("context-size")
            .width(FIELD)
            .on_input(move |s| Msg::ContextSize(id, Act::Type(s)))
            .on_submit(msg(Act::Enter));
        let ready = !typed.trim().is_empty();
        row![
            small("Başka bir sayı", c.muted),
            field,
            press("Uygula", Look::Outline, ready.then(|| msg(Act::Enter)))
        ]
        .spacing(10)
        .align_y(Center)
        .into()
    }
    /// What there is to know about the size that counts, in quiet lines.
    fn size_lines(&self, can: Can, now: Size, c: Ink) -> El<'_> {
        let t = self.current();
        let at = match can {
            Can::Any(limits) => limits.tokens(now).map(|n| limits.compacts_at(n)),
            _ => None,
        };
        let at = at.map(|n| format!("Konuşma {} dolunca kendiliğinden özetlenir.", short(n)));
        let few = (can == Can::Few).then(|| super::FEW.to_owned());
        let picked = t.size.said.as_ref().is_some_and(|(_, refused)| !refused);
        let changes = picked && !t.chores().is_empty();
        let ends = changes.then_some("Arka planda çalışan komutlar yeni boyutla birlikte durur.");
        let lines = [
            t.size_differs(can.tokens(now)),
            at,
            few,
            Some(PRICE.to_owned()),
            Some(CREW.to_owned()),
            ends.map(str::to_owned),
        ];
        let lines = lines.into_iter().flatten().map(|line| small(line, c.muted));
        Column::with_children(lines).spacing(4).into()
    }
    /// Offered when there is something to take over, or something to take back.
    fn for_new_chats(&self, can: Can, now: Size, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let conn = t.chat.connection;
        let usual = self.prefs.context_sizes.get(conn);
        if usual == Size::Auto && now == Size::Auto {
            return None;
        }
        let on = usual == now;
        let hint = format!(
            "Yeni {} sohbetlerinin boyutu: {}",
            short_name(conn),
            can.title(usual)
        );
        let turn = switch(on, Msg::ContextSize(t.id, Act::Usual(!on)), c);
        Some(setting("Yeni sohbetlerde de kullan", hint, turn, c))
    }
}
/// The question before the conversation is cut short.
fn shrinks<'a>(used: u64, tokens: u64, msg: impl Fn(Act) -> Msg, c: Ink) -> El<'a> {
    let words = sizes::shrinks(used, tokens);
    column![
        notice("warn", c.gold, words, c),
        row![
            press("Yine de seç", Look::Primary, Some(msg(Act::Sure))),
            press("Vazgeç", Look::Outline, Some(msg(Act::Leave)))
        ]
        .spacing(8)
    ]
    .spacing(8)
    .into()
}
