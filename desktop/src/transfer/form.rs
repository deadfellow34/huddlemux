//! The messages an assistant gets to read and the exact text added to the next request.
use super::{Act, Change, Topic};
use crate::lang::pick;
use crate::lang::text;
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    kit::{Look, ink, mark, notice, press, press_as, press_small, scroll_beside, segmented, tick},
    notify::text::line,
    probes::State,
    theme::{Ink, control, surface, weight},
    view::{El, PRICE, short_name, small, to_name},
};
use huddlemux_core::{
    connection::Connection,
    handoff::{Excerpt, Transfer},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    font::Weight,
    widget::{Row, button, column, container, markdown, row, space},
};

/// Keep a few lines per message in the picker. The exact preview has no such cut.
const SHOWN: usize = 170;
/// A list as short as this is chosen from with its ticks alone.
const SHORT: usize = 8;
/// Space for dialog chrome, explanation and controls, before optional notices.
const AROUND: f32 = 290.;
const LINE: f32 = 32.;
const NOTICE: f32 = 58.;

/// Read answers like the conversation does. Keep user input literal and identify
/// any attached chat by its title instead of showing its escaped quote records.
fn shortened(e: &Excerpt, c: Ink) -> String {
    if e.user {
        if let Some(title) = crate::along::talk::along(&e.text) {
            let own = huddlemux_core::handoff::own(&e.text);
            let title = crate::lang::say(&title);
            return line(&format!("{own} · {title}"), SHOWN);
        }
    } else if e.text.contains(['*', '_', '`', '[', '#', '>', '\n', '~']) {
        // This runs during redraw. Parse just the opening of a long answer.
        let end = e.text.floor_char_boundary(SHOWN * 6);
        let opening = &e.text[..end];
        let page =
            markdown::Content::parse(&crate::markup::whole(&crate::paths::kept("", opening)));
        let spots = crate::prose::read(page.items(), c);
        let words: Vec<_> = spots.iter().map(|part| part.text()).collect();
        let mut words = words.join(" ");
        if !words.trim().is_empty() {
            if end < e.text.len() {
                words.push('…');
            }
            return line(&words, SHOWN);
        }
    }
    line(&e.text, SHOWN)
}
/// Why some messages are not in the list, and what is hidden in the others.
fn missing(plan: &Transfer) -> Option<String> {
    let unfit = format!("{} mesaj sınıra sığmadı.", plan.unfit());
    let guarded = format!(
        "{} mesaj yalnızca gizli bilgi içeriyor, listeye alınmadı.",
        plan.guarded
    );
    let masked = format!(
        "{} alıntıdaki parola ve anahtarlar [REDACTED] olarak gizlendi.",
        plan.masked()
    );
    let all = [
        (plan.unfit() > 0, unfit),
        (plan.guarded > 0, guarded),
        (plan.masked() > 0, masked),
    ];
    let all = all.into_iter().filter(|(on, _)| *on);
    let all: Vec<_> = all.map(|(_, words)| words).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

impl App {
    pub(crate) fn transfer_form(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let change = t.transfer.as_ref()?;
        let (plan, to) = (&change.plan, change.plan.to);
        let act = |act| Msg::Transfer(t.id, act);
        if change.waiting.is_some() {
            let busy = t.handoff_pending();
            let reason = if busy {
                None
            } else {
                self.cannot_move_queue(to)
            };
            let count = t.followups.queue.rows().len();
            let files = t.followups.shots().count();
            let facts = format!("{count} mesaj · {files} ek");
            let body = column![
                small(facts, c.muted),
                text("Sırayı taşırsan mesajlar ve ekleri yeni sohbette aynı sırayla bekler. Sen sürdürmeden gönderilmez.").size(14).line_height(1.5),
                small("Sırayı burada bırakırsan eski sohbet açık kalır ve sıra duraklatılır.", c.muted),
                reason.as_ref().map(|words| notice("warn", c.gold, words.clone(), c))
            ];
            let bar = if busy {
                row![small("Uzak sıra kaydediliyor…", c.muted)]
            } else {
                let actions = row![
                    press("Vazgeç", Look::Outline, Some(Msg::Escape)),
                    press("Burada bırak", Look::Outline, Some(act(Act::LeaveQueue))),
                    press(
                        "Sırayı taşı",
                        Look::Primary,
                        reason.is_none().then(|| act(Act::MoveQueue))
                    )
                ]
                .spacing(8);
                row![actions.wrap()]
            };
            return Some(self.dialog(
                Dialog {
                    sign: mark(to.provider(), 18., c),
                    title: format!("{} geç", to_name(to)),
                    body,
                    bar,
                    width: 570.,
                    leave: Msg::Escape,
                },
                c,
            ));
        }
        let far = self.ssh_link().map(|link| link.profile.name.as_str());

        let (title, what, facts) = if change.review {
            (
                format!("Sohbet geçmişi · {}", short_name(to)),
                "Seçtiğin alıntılar bir sonraki mesajına eklenir. Sohbet geçmişin burada kalır."
                    .to_owned(),
                None,
            )
        } else {
            let (title, what, facts) = new_chat(change, t.free(), far);
            (title, what, Some(small(facts, c.muted)))
        };
        let what = text(what).size(13.5).line_height(1.5).color(c.fg);
        let gone =
            !to.api() && far.is_none() && self.diagnostics.state(to, &t.chat.cwd) == State::Missing;
        // What goes along with the next message can still be changed.
        let absent = gone && !change.review;
        let warning = if to.api() {
            Some(PRICE.into())
        } else if gone {
            Some(format!(
                "{} bu bilgisayarda bulunamadı. Önce Ayarlar → Bağlantılar sayfasından ekle.",
                to.label()
            ))
        } else {
            None
        };
        let delta = change.delta.as_ref().map(|d| {
            let mut details = crate::lang::say(&format!(
                "Son devirden beri {} mesaj · {} tekrar çıkarıldı · {} değişen dosya",
                d.fresh,
                d.repeated,
                d.files.len()
            ))
            .into_owned();
            if !d.files.is_empty() {
                details.push_str("  ·  ");
                details.push_str(
                    &d.files
                        .iter()
                        .take(5)
                        .map(|name| crate::view::cut(name, 42))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                if d.files.len() > 5 {
                    details.push('…');
                }
                details.push_str(" · ");
                details.push_str(&crate::lang::say(
                    "Bu dosyalara ilişkin eski kararları kontrol et.",
                ));
            }
            small(details, c.muted)
        });
        let missing = missing(plan);
        let narrow = self.width < 580.;
        let used = AROUND
            + if narrow { LINE } else { 0. }
            + if facts.is_some() { LINE } else { 0. }
            + if warning.is_some() { NOTICE } else { 0. }
            + if missing.is_some() { LINE } else { 0. };
        let used = used + if delta.is_some() { NOTICE } else { 0. };
        let room = (self.height - used).clamp(96., 400.);
        let messages = (!plan.excerpts.is_empty()).then(|| {
            let views = [
                ("Mesajlar", !change.exact, act(Act::Exact(false))),
                ("Eklenecek metin", change.exact, act(Act::Exact(true))),
            ];
            let all = plan.count == plan.excerpts.len();
            let title = if all {
                "Seçimi kaldır"
            } else {
                "Hepsini seç"
            };
            let count = format!("{} / {} seçili", plan.count, plan.excerpts.len());
            // About four letters are one token, and only two where they are not Latin.
            let bytes = plan.prefix.len();
            let count = match plan.count {
                0 => count,
                _ => format!(
                    "{count} · ~{}–{} token",
                    bytes.div_ceil(4),
                    bytes.div_ceil(2)
                ),
            };
            let tabs = segmented(views, c);
            let count = small(count, c.muted);
            let all = press_small(title, Look::Outline, Some(act(Act::All(!all))));
            let head: El = if narrow {
                column![tabs, row![count, space().width(Fill), all].align_y(Center)]
                    .spacing(6)
                    .into()
            } else {
                row![tabs, space().width(Fill), count, all]
                    .spacing(10)
                    .align_y(Center)
                    .into()
            };
            let list: El = if change.exact {
                let words: El = if plan.count == 0 {
                    small(
                        "Hiç mesaj seçili değil. Yalnızca kendi mesajın gider.",
                        c.muted,
                    )
                } else {
                    // Show the literal outgoing quotes, including escaping and line breaks.
                    iced_selection::text(plan.prefix.trim_end())
                        .size(13.)
                        .line_height(1.5)
                        .font(crate::theme::mono())
                        .wrapping(text::Wrapping::WordOrGlyph)
                        .style(ink(c.fg))
                        .width(Fill)
                        .into()
                };
                container(words).padding([6, 8]).width(Fill).into()
            } else {
                let from = t
                    .continuation
                    .as_ref()
                    .filter(|_| change.review)
                    .map_or(t.chat.connection, |p| p.from);
                // Ways to choose a part of a long talk. A short one has its ticks.
                let mut groups = Vec::new();
                for (kind, title) in [
                    (Topic::Summary, pick("Özet", "Summary")),
                    (Topic::Goal, pick("Hedef", "Goal")),
                    (Topic::Decision, pick("Kararlar", "Decisions")),
                    (
                        Topic::Failure,
                        pick("Metinde geçen test hataları", "Test failures in messages"),
                    ),
                    (Topic::Pending, pick("Açık işler", "Open tasks")),
                    (Topic::Message, pick("Diğer", "Other")),
                ] {
                    let matching = plan.excerpts.iter().filter(|e| e.topic == kind);
                    let total = matching.clone().count();
                    if total != 0 {
                        let n = matching.filter(|e| e.selected).count();
                        groups.push(press_small(
                            format!("{title} {n}/{total}"),
                            Look::Outline,
                            Some(act(Act::Group(kind))),
                        ));
                    }
                }
                let many = groups.len() > 1 && plan.excerpts.len() > SHORT;
                let groups = many.then(|| Row::with_children(groups).spacing(4).wrap());
                let mut list = column![groups].spacing(5);
                for (i, e) in plan.excerpts.iter().enumerate() {
                    let item = excerpt(e, from, act(Act::Toggle(i)), narrow, c);
                    let source = e
                        .source
                        .filter(|_| change.review && !narrow && plan.count > 0)
                        .filter(|key| t.docs.iter().any(|d| d.key == *key));
                    list = list.push(if let Some(key) = source {
                        row![
                            container(item).width(Fill),
                            press_small(
                                pick("Kaydet ve git", "Save and go"),
                                Look::Plain,
                                Some(act(Act::Inspect(key)))
                            )
                        ]
                        .align_y(Center)
                        .into()
                    } else {
                        item
                    });
                }
                list.into()
            };
            let list = container(scroll_beside(list, 4.))
                .max_height(room)
                .padding(5)
                .style(move |_| surface(c.sunken, c.edge, 10.));
            column![head, list].spacing(10)
        });
        let none = plan
            .excerpts
            .is_empty()
            .then(|| small("Bu sohbette aktarılabilecek mesaj yok.", c.muted));
        let dialog = Dialog {
            sign: mark(to.provider(), 18., c),
            title,
            body: column![
                what,
                delta,
                messages,
                none,
                missing.map(|words| small(words, c.muted)),
                warning.map(|words| notice("warn", c.gold, words, c)),
                facts
            ],
            bar: if absent {
                // It could not answer there, so its program comes first.
                row![
                    press("Vazgeç", Look::Outline, Some(Msg::Escape)),
                    press("Kurulumu aç", Look::Primary, Some(Msg::Program(to)))
                ]
            } else {
                actions(change, t.id, self.width)
            },
            width: 680.,
            leave: Msg::Escape,
        };
        Some(self.dialog(dialog, c))
    }
}

/// Only the manual transfer and branch flows open a chat when the form is accepted.
fn new_chat(change: &Change, free: bool, far: Option<&str>) -> (String, String, String) {
    let to = change.plan.to;
    let title = match &change.dir {
        Some(_) => "Proje klasöründe sürdür".into(),
        None if change.start.is_some() => crate::branch::HERE.into(),
        None => format!("{} geç", to_name(to)),
    };
    let goes =
        "Seçtiğin mesajlar ilk mesajına eklenir, sen gönderene kadar hiçbir şey paylaşılmaz.";
    let what = match &change.dir {
        Some(_) if free => {
            format!("Sohbet, seçtiğin projede yeni bir sohbet olarak sürer. {goes}")
        }
        None if change.start.is_some() => {
            let who = short_name(to);
            format!("{who} bu sohbeti tam bu noktadan sürdüremiyor. {goes}")
        }
        Some(_) => {
            format!("Bu sohbetin klasörü artık yok, yerine yeni bir sohbet açılır. {goes}")
        }
        None => format!("{} bu konuşmayı bilmiyor. {goes}", short_name(to)),
    };
    let place = match (&change.dir, far) {
        (Some(dir), _) => format!("{} klasöründe, ", crate::platform::tilde(dir)),
        (_, Some(name)) => format!("{name} bilgisayarında, "),
        _ => String::new(),
    };
    let model = match change.plan.model.as_str() {
        _ if change.start.is_some() => "aynı modelle".into(),
        "" => "varsayılan modelle".into(),
        name => format!("{} modeliyle", crate::titles::model(name)),
    };
    let facts = match change.begins_instead() {
        true => format!("Sohbet {place}{model} burada yeniden başlar."),
        false => format!("Yeni sohbet {place}{model} açılır. Bu sohbet listede kalır."),
    };
    (title, what, facts)
}

fn actions<'a>(change: &Change, id: u64, width: f32) -> Row<'a, Msg> {
    let plan = &change.plan;
    let verb = match (&change.dir, &change.start) {
        (Some(_), _) => "sürdür",
        (_, Some(_)) => "aç",
        _ => "geç",
    };
    let go = |with| Msg::Transfer(id, Act::Go(with));
    let with = (!plan.excerpts.is_empty()).then(|| {
        let save = (plan.count > 0).then(|| go(true));
        if change.review {
            return press("Seçimi kaydet", Look::Primary, save);
        }
        // As wide as for all of them, so the other buttons stay where they are.
        let widest = with_messages(plan.messages(), verb);
        press_as(
            with_messages(plan.chosen(), verb),
            &widest,
            Look::Primary,
            save,
        )
    });
    let without = if with.is_some() {
        Look::Outline
    } else {
        Look::Primary
    };
    let label = if change.review {
        "Alıntıları çıkar".into()
    } else {
        format!("Mesajsız {verb}")
    };
    let bar = row![
        press("Vazgeç", Look::Outline, Some(Msg::Escape)),
        press(label, without, Some(go(false))),
        with
    ];
    if width < 520. {
        row![bar.spacing(8).wrap()]
    } else {
        bar
    }
}

fn excerpt<'a>(e: &Excerpt, from: Connection, msg: Msg, narrow: bool, c: Ink) -> El<'a> {
    let who = if e.topic == Topic::Summary {
        "Özet"
    } else if e.user {
        "Sen"
    } else {
        short_name(from)
    };
    let tone = if e.user || !e.selected {
        c.muted
    } else {
        c.provider(from.provider())
    };
    let who = text(who)
        .size(12.5)
        .font(weight(Weight::Semibold))
        .color(tone);
    let shade = if e.selected { c.fg } else { c.muted };
    let words = crate::lang::own(shortened(e, c))
        .size(13.5)
        .line_height(1.45)
        .wrapping(text::Wrapping::WordOrGlyph)
        .color(shade)
        .width(Fill);
    let message: El = if narrow {
        column![who, words].spacing(3).into()
    } else {
        row![container(who).width(94), words].spacing(8).into()
    };
    let line = row![
        container(tick(e.selected.then_some("check"), false, c)).padding([1, 0]),
        message
    ];
    let face = button(line.spacing(9))
        .padding([8, 9])
        .width(Fill)
        .on_press(msg.clone())
        .style(|theme, status| control(theme, status, false));
    crate::layer::focusable(face.into(), msg)
}
fn with_messages(count: usize, go: &str) -> String {
    match count {
        0 => format!("Mesajlarla {go}"),
        n => format!("{n} mesajla {go}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_follow_the_conversation_without_changing_the_quote() {
        let mut e = Excerpt {
            index: 0,
            topic: Topic::Message,
            source: None,
            user: false,
            text: "## Öneri\n\n**Dosya** `a.rs`".into(),
            selected: true,
        };
        let c = Ink::new(true);
        let sent = e.line();
        assert_eq!(shortened(&e, c), "Öneri Dosya a.rs");
        assert_eq!(e.line(), sent);
        e.user = true;
        assert_eq!(shortened(&e, c), "## Öneri **Dosya** `a.rs`");
        let title = huddlemux_core::handoff::headed("Rapor", "Codex");
        e.text = format!("Oku\n\n{title}\n{sent}");
        assert_eq!(shortened(&e, c), "Oku · Eklenen sohbet: Rapor");
    }
}
