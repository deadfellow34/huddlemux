//! Explicit excerpts from the loaded transcript. No automatic history upload.
use super::{Act, App, DialogKind, El, Ink, Look, Msg, Task, extra, press_small, small};
use crate::{lang::pick, theme::surface, view::cut};
use huddlemux_core::{
    connection::Connection,
    remote::bridge::{CONTEXT_WINDOW, WINDOW_CHOICES},
};
use iced::{
    Length::Fill,
    widget::{Column, column, container, row},
};
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Selection {
    keys: HashSet<u64>,
    budget: Option<usize>,
    more: usize,
}
#[derive(Clone, Debug)]
pub enum Action {
    Window(Option<u64>),
    Budget(Option<usize>),
    Toggle(u64),
    More,
    Apply,
}
const BUDGETS: [usize; 4] = [4000, 8000, 16000, 32000];
const PAGE: usize = 20;

fn messages(t: &crate::app::Tab) -> impl DoubleEndedIterator<Item = &crate::app::Doc> {
    t.docs.iter().filter(move |d| {
        !d.raw.trim().is_empty() && !(t.busy && d.attempt.as_ref().is_some_and(|a| a.id == t.turn))
    })
}
fn selected(t: &crate::app::Tab) -> impl Iterator<Item = &crate::app::Doc> {
    messages(t).filter(|d| t.context_pick.keys.contains(&d.key))
}
fn available(t: &crate::app::Tab) -> usize {
    let words = t.draft.text().len();
    crate::composer::MOST
        .saturating_sub(words)
        .saturating_sub(t.along.size(words))
        .min(t.context_pick.budget.map_or(usize::MAX, |n| n * 2))
}
fn prefix(user: bool) -> &'static str {
    if user {
        pick("Kullanıcı", "User")
    } else {
        pick("Asistan", "Assistant")
    }
}
fn heading() -> &'static str {
    pick(
        "Sohbetten alıntılar (yalnızca bağlam)",
        "Conversation excerpts (context only)",
    )
}
fn size(t: &crate::app::Tab) -> (usize, usize) {
    selected(t).fold((0, 0), |(count, n), d| {
        let n = if count == 0 { heading().len() + 2 } else { n };
        (
            count + 1,
            n.saturating_add(prefix(d.user).len() + d.raw.len() + " — \n\n".len()),
        )
    })
}

impl App {
    fn context_excerpt(&self) -> Option<String> {
        let t = self.current();
        let (count, bytes) = size(t);
        if t.waiting() || count == 0 || count != t.context_pick.keys.len() || bytes > available(t) {
            return None;
        }
        let mut text = String::with_capacity(bytes);
        text.push_str(heading());
        for d in selected(t) {
            text.push_str("\n\n");
            text.push_str(prefix(d.user));
            text.push_str(" — ");
            text.push_str(&d.raw);
        }
        text.truncate(text.trim_end().len());
        let cost = if self.sets_aside(t.id, &text) {
            crate::along::Paste::new(&text).size() + 2
        } else {
            text.len() + 2
        };
        (cost <= available(t)).then_some(text)
    }
    fn window_available(&self) -> bool {
        self.current().chat.connection == Connection::Codex
            && (self.current().ssh.is_none()
                || self.ssh_link().is_some_and(|l| l.knows(CONTEXT_WINDOW)))
    }
    pub(super) fn context_action(&mut self, id: u64, action: Action) -> Task<Msg> {
        if self.current().id != id
            || !matches!(
                self.extra.card,
                Some(extra::Card::Suite(DialogKind::Context))
            )
        {
            return Task::none();
        }
        match action {
            Action::Window(window)
                if !self.current().busy
                    && !self.current().loading
                    && window
                        .is_none_or(|w| self.window_available() && WINDOW_CHOICES.contains(&w)) =>
            {
                self.tab().chat.requested_window = window;
            }
            Action::Budget(n) if n.is_none_or(|size| BUDGETS.contains(&size)) => {
                self.tab().context_pick.budget = n
            }
            Action::More => self.tab().context_pick.more += PAGE,
            Action::Toggle(key) if messages(self.current()).any(|d| d.key == key) => {
                let keys = &mut self.tab().context_pick.keys;
                if !keys.remove(&key) {
                    keys.insert(key);
                }
            }
            Action::Apply => {
                let Some(text) = self.context_excerpt() else {
                    return Task::none();
                };
                match self.set_beside(id, &text) {
                    Err(e) => return self.toast(crate::toast::Toast::error(e)),
                    Ok(false) => self.inject_into_draft(text),
                    Ok(true) => {}
                }
                self.tab().context_pick = Default::default();
                self.extra.card = None;
                return crate::app::focus();
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn context_selection(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let event = |a| Act::Context(t.id, a).into();
        let option = |label: String, on: bool, action: Option<Action>| {
            press_small(
                label,
                if on { Look::Primary } else { Look::Outline },
                action.map(event),
            )
        };
        let mut body = column![].spacing(10);
        let snapshot = t.state.context_snapshot();
        if snapshot.capacity.is_some() {
            body = body.push(small(snapshot.label(false), c.muted));
        }
        if t.chat.connection == Connection::Codex {
            let mut window = row![].spacing(5);
            for n in std::iter::once(None).chain(WINDOW_CHOICES.map(Some)) {
                let label = n.map_or_else(
                    || pick("Otomatik", "Auto").to_owned(),
                    |v| format!("{}K", v / 1000),
                );
                let allowed = !t.busy && !t.loading && (n.is_none() || self.window_available());
                window = window.push(option(
                    label,
                    n == t.chat.requested_window,
                    allowed.then_some(Action::Window(n)),
                ));
            }
            let help = if !self.window_available() {
                pick("Uzak CLI güncellemesi gerekiyor.", "Update the remote CLI.")
            } else if t.busy {
                pick(
                    "Tur bitince değiştirilebilir.",
                    "Available after the turn ends.",
                )
            } else {
                pick(
                    "Bu sekmede sonraki mesaj için istenir. Modelin desteklediği sınır geçerlidir.",
                    "Requested for the next message in this tab. Model limits apply.",
                )
            };
            body = body
                .push(small(
                    pick("Codex bağlam penceresi", "Codex context window"),
                    c.fg,
                ))
                .push(window.wrap())
                .push(small(help, c.muted));
        }
        let (count, bytes) = size(t);
        let ok = self.context_excerpt().is_some();
        let mut budgets = row![].spacing(5);
        for n in std::iter::once(None).chain(BUDGETS.map(Some)) {
            let label = n.map_or_else(
                || pick("Otomatik", "Auto").to_owned(),
                |v| format!("{}K", v / 1000),
            );
            budgets = budgets.push(option(
                label,
                n == t.context_pick.budget,
                Some(Action::Budget(n)),
            ));
        }
        let rows = messages(t)
            .rev()
            .take(PAGE + t.context_pick.more + 1)
            .collect::<Vec<_>>();
        body = body
            .push(
                row![
                    press_small(
                        pick("Dosya seç", "Choose file"),
                        Look::Outline,
                        Some(Act::Open(DialogKind::Files).into())
                    ),
                    press_small(
                        DialogKind::Xray.title(),
                        Look::Outline,
                        Some(Act::Open(DialogKind::Xray).into())
                    ),
                    press_small(
                        pick("Kullanım", "Usage"),
                        Look::Outline,
                        Some(Act::ContextDetails.into())
                    )
                ]
                .spacing(6)
                .wrap(),
            )
            .push(small(
                pick(
                    "Alıntı bütçesi · tahmini token",
                    "Excerpt budget · estimated tokens",
                ),
                c.fg,
            ))
            .push(budgets.wrap())
            .push(small(
                pick(
                    "Seçilen metinler taslağa eklenir. Mevcut sohbet geçmişi değişmez.",
                    "Selected text is added to the draft. Existing history stays intact.",
                ),
                c.muted,
            ));
        if rows.is_empty() {
            return body
                .push(small(
                    pick("Henüz seçilebilir mesaj yok.", "No messages available yet."),
                    c.muted,
                ))
                .into();
        }
        let caption = format!(
            "{} · {} · ≈ {}–{} token",
            pick("Seçilen", "Selected"),
            count,
            bytes.div_ceil(4),
            bytes.div_ceil(2)
        );
        body = body.push(
            row![
                small(caption, if count > 0 && !ok { c.gold } else { c.fg }),
                press_small(
                    pick("Taslağa ekle", "Add to draft"),
                    Look::Primary,
                    (ok && !t.waiting()).then(|| event(Action::Apply))
                )
            ]
            .align_y(iced::Alignment::Center)
            .spacing(12)
            .wrap(),
        );
        if count > 0 && !ok {
            body = body.push(small(
                pick(
                    "Seçimi küçült veya bütçeyi artır.",
                    "Select less text or increase the budget.",
                ),
                c.gold,
            ));
        }
        let mut list = Column::new().spacing(4);
        for d in rows.iter().take(PAGE + t.context_pick.more) {
            let on = t.context_pick.keys.contains(&d.key);
            let summary = crate::lang::own(cut(&d.raw, 110).replace('\n', " "))
                .size(13.)
                .color(c.fg)
                .width(Fill);
            list = list.push(
                container(
                    row![
                        option(prefix(d.user).into(), on, Some(Action::Toggle(d.key))),
                        summary,
                        small(format!("≈ {}", d.raw.len().div_ceil(3)), c.muted)
                    ]
                    .spacing(9)
                    .align_y(iced::Alignment::Center),
                )
                .padding(6)
                .width(Fill)
                .style(move |_| surface(if on { c.active } else { c.sunken }, c.edge, 7.)),
            );
        }
        body = body.push(list);
        if rows.len() > PAGE + t.context_pick.more {
            body = body.push(press_small(
                pick("Daha fazla", "Show more"),
                Look::Outline,
                Some(event(Action::More)),
            ));
        }
        body.into()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Doc;
    #[test]
    fn context_reserves_draft_and_paste_overhead_and_window_survives_move() {
        let mut a = App::new().0;
        a.tab().chat.connection = Connection::Codex;
        a.tab().chat.requested_window = Some(128000);
        a.settle_in(0, std::env::temp_dir());
        assert_eq!(a.current().chat.requested_window, Some(128000));
        let t = a.tab();
        let d = Doc::new(true, "a".repeat(10 * 1024));
        t.context_pick.keys.insert(d.key);
        t.add_doc(d);
        assert!(a.context_excerpt().is_some());
        for len in [90 * 1024, crate::composer::MOST - size(a.current()).1] {
            a.tab().draft = iced::widget::text_editor::Content::with_text(&"a".repeat(len));
            assert!(a.context_excerpt().is_none());
        }
    }

    #[test]
    fn context_is_ordered_tied_to_its_tab_and_never_auto_sent() {
        let mut a = App::new().0;
        let t = a.tab();
        t.chat.connection = Connection::Codex;
        let id = t.id;
        let first = Doc::new(true, "İlk".into());
        let second = Doc::new(false, "Son".into());
        let keys = [second.key, first.key];
        t.add_doc(first);
        t.add_doc(Doc::new(false, "omit".into()));
        t.add_doc(second);
        let _ = a.suite_act(Act::Open(DialogKind::Context));
        assert!(
            crate::testing::Window::new()
                .texts(&a)
                .iter()
                .any(|s| s.contains("128K"))
        );
        for key in keys {
            let _ = a.context_action(id, Action::Toggle(key));
        }
        let _ = a.context_action(id, Action::Window(Some(128000)));
        assert_eq!(a.current().chat.requested_window, Some(128000));
        let _ = a.context_action(id, Action::Window(Some(12)));
        assert_eq!(a.current().chat.requested_window, Some(128000));
        let _ = a.context_action(id + 1, Action::Apply);
        assert!(a.current().draft.is_empty());
        let _ = a.context_action(id, Action::Apply);
        let out = a.current().along.spoken(a.current().draft.text());
        assert!(out.find("İlk").unwrap() < out.find("Son").unwrap() && !out.contains("omit"));
        assert!(!a.current().busy);
    }
}
