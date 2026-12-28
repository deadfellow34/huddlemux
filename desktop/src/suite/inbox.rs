//! A live, read-only index of open chats. Actions always return to the original
//! tab, whose own permission card checks request identity and expiration.
use super::{
    Act, App, Dialog, El, Ink, Look, Msg, Tab, Task, extra, glyph, press, press_small, small,
};
use crate::{
    kit,
    view::{cut, line},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, row},
};

#[derive(Default)]
pub struct State {
    attention: bool,
}

#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Attention(bool),
    Visit(u64),
}

fn msg(a: Action) -> Msg {
    Act::Inbox(a).into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Request,
    Offline,
    Failure,
    Running,
    Queued,
    Finished,
}

fn kind(t: &Tab) -> Option<Kind> {
    if t.ssh.as_ref().is_some_and(|s| s.lost || s.uncertain) {
        Some(Kind::Offline)
    } else if t.waiting() {
        Some(Kind::Request)
    } else if t.unread || !t.error.is_empty() || !t.git_error.is_empty() {
        Some(Kind::Failure)
    } else if t.busy || t.works() {
        Some(Kind::Running)
    } else if !t.followups.queue.rows().is_empty() || t.sends_later() || t.held.is_some() {
        Some(Kind::Queued)
    } else if t.fresh {
        Some(Kind::Finished)
    } else {
        None
    }
}

impl App {
    pub(super) fn inbox_act(&mut self, a: Action) -> Task<Msg> {
        match a {
            Action::Open => self.extra.suite.inbox.attention = false,
            Action::Attention(on) => self.extra.suite.inbox.attention = on,
            Action::Visit(id) => {
                if self.tabs.iter().any(|tab| tab.id == id) {
                    return Task::batch([
                        self.update(extra::Act::Leave.into()),
                        self.update(Msg::Focus(id)),
                    ]);
                }
            }
        }
        Task::none()
    }

    pub(super) fn inbox_card(&self, c: Ink) -> El<'_> {
        let attention = self.extra.suite.inbox.attention;
        let mut entries: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|t| kind(t).map(|k| (k, t)))
            .collect();
        entries.sort_by_key(|(k, t)| (*k, t.pending.first().map(|p| p.at)));
        let urgent = entries.iter().filter(|(k, _)| *k <= Kind::Failure).count();
        let mut body = column![
            kit::segmented(
                [
                    ("Tümü", !attention, msg(Action::Attention(false))),
                    ("İşlem bekleyenler", attention, msg(Action::Attention(true)))
                ],
                c
            ),
            small(
                "Açık sohbetler · İzinler yalnızca ilgili sohbette yanıtlanır.",
                c.muted
            ),
        ]
        .spacing(9);
        if entries.is_empty() || (attention && urgent == 0) {
            body = body.push(small(
                if attention {
                    "İşlem bekleyen sohbet yok."
                } else {
                    "Yeni etkinlik yok."
                },
                c.fg,
            ));
        }
        for (k, t) in entries
            .into_iter()
            .take(if attention { urgent } else { usize::MAX })
        {
            let (label, tone) = match k {
                Kind::Request => (t.wants().map_or("Onay bekliyor", |w| w.state()), c.gold),
                Kind::Offline => (
                    if t.ssh.as_ref().is_some_and(|s| s.lost) {
                        "SSH bağlantısı kesildi"
                    } else {
                        "Teslim doğrulanamadı"
                    },
                    c.gold,
                ),
                Kind::Failure => (
                    if !t.git_error.is_empty() && t.error.is_empty() {
                        "Git hatası"
                    } else {
                        "Hata"
                    },
                    c.red,
                ),
                Kind::Running => ("Çalışıyor", c.provider(t.chat.connection.provider())),
                Kind::Queued => ("Sırada", c.muted),
                Kind::Finished => ("Yeni yanıt", c.success),
            };
            let machine = match &t.ssh {
                Some(s) => self.ssh.links.get(&s.space).map_or_else(
                    || "SSH".to_owned(),
                    |link| format!("SSH · {}", cut(&link.profile.name, 24)),
                ),
                None => crate::lang::say("Yerel bilgisayar").to_string(),
            };
            let at = match k {
                Kind::Request => t.pending.first().map(|p| p.at),
                Kind::Running => t.start,
                _ => None,
            };
            let mut context = format!("{machine} · {}", t.chat.connection.label());
            if let Some(s) = at {
                context.push_str(&format!(" · {}", time::elapsed(s.elapsed().as_secs())))
            }
            let title = if t.title.is_empty() {
                t.label()
            } else {
                t.title.clone()
            };
            body = body.push(line(c)).push(
                row![
                    column![
                        small(cut(&title, 58), c.fg),
                        small(context, c.muted),
                        small(label, tone)
                    ]
                    .spacing(2)
                    .width(Fill),
                    press_small("Sohbete git", Look::Outline, Some(msg(Action::Visit(t.id))))
                ]
                .align_y(Center)
                .spacing(8),
            );
        }
        self.dialog(
            Dialog {
                sign: glyph("bell", c.fg, 18.),
                title: super::DialogKind::Inbox.title().into(),
                body,
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 610.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_occupies_one_row_with_the_most_actionable_status() {
        let (mut a, _) = App::new();
        let tab = a.tab();
        tab.fresh = true;
        assert_eq!(kind(tab), Some(Kind::Finished));
        tab.busy = true;
        assert_eq!(kind(tab), Some(Kind::Running));
        tab.error = "failed".into();
        assert_eq!(kind(tab), Some(Kind::Failure));
    }

    #[test]
    fn navigation_never_sends_a_draft_or_changes_a_missing_tab() {
        let (mut a, _) = App::new();
        // Opening another chat reuses an empty tab. A real draft must retain it.
        a.tab().draft = iced::widget::text_editor::Content::with_text("unsent");
        let before = a.current().id;
        let _ = a.inbox_act(Action::Visit(u64::MAX));
        assert_eq!(a.current().id, before);
        let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
        assert_ne!(a.current().id, before);
        let _ = a.inbox_act(Action::Visit(before));
        assert_eq!(a.current().id, before);
        assert_eq!(a.current().draft.text(), "unsent");
        assert!(!a.current().busy);
    }
}
