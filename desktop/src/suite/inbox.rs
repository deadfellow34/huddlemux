//! A live, read-only index of open chats. Actions always return to the original
//! tab, whose own permission card checks request identity and expiration.
use super::{Act, App, Ink, Look, Msg, Tab, Task, extra, press_small, small};
use crate::{
    kit,
    sidebar::{LAMP, Standing},
    stand::Stand,
    view::{cut, line},
    waiting::TAB,
};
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
    /// One of another window, or one that is not open here.
    Go(String, String),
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
    } else if t.awaits_user() {
        Some(Kind::Request)
    } else if t.unread || !t.error.is_empty() || !t.git_error.is_empty() {
        Some(Kind::Failure)
    } else if t.busy || t.works() || t.how() == Some(Stand::Runs) {
        Some(Kind::Running)
    } else if !t.followups.queue.rows().is_empty() || t.sends_later() || t.held.is_some() {
        Some(Kind::Queued)
    } else if t.fresh {
        Some(Kind::Finished)
    } else {
        None
    }
}

/// A chat as the card shows it.
struct Entry {
    kind: Kind,
    title: String,
    home: String,
    state: Standing,
    visit: Msg,
}
/// The project and the computer.
fn home(project: String, place: &str) -> String {
    let here = crate::lang::say("Bu bilgisayar");
    let place = if place.is_empty() { &here } else { place };
    match project.is_empty() {
        true => place.to_owned(),
        false => format!("{project} · {place}"),
    }
}

impl App {
    pub(super) fn inbox_act(&mut self, a: Action) -> Task<Msg> {
        match a {
            Action::Open => self.extra.suite.inbox.attention = false,
            Action::Attention(on) => self.extra.suite.inbox.attention = on,
            Action::Go(window, key) => {
                return Task::batch([
                    self.update(extra::Act::Leave.into()),
                    self.update(crate::waiting::Act::Go(window, key).into()),
                ]);
            }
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

    /// One of this window. It also says what only the window itself knows: a connection that
    /// is gone, a message in the queue.
    fn own_entry(&self, k: Kind, t: &Tab, c: Ink) -> Entry {
        let (label, tone) = match k {
            Kind::Offline => (
                if t.ssh.as_ref().is_some_and(|s| s.lost) {
                    "SSH bağlantısı kesildi"
                } else {
                    "Teslim doğrulanamadı"
                },
                c.gold,
            ),
            Kind::Failure if !t.git_error.is_empty() && t.error.is_empty() => ("Git hatası", c.red),
            Kind::Failure => ("Hata", c.red),
            Kind::Queued => ("Sırada", c.muted),
            Kind::Request => ("Seni bekliyor", c.gold),
            Kind::Running => ("Çalışıyor", c.provider(t.chat.connection.provider())),
            Kind::Finished => ("Yanıt hazır", c.success),
        };
        let link = t.ssh.as_ref().and_then(|s| self.ssh.links.get(&s.space));
        let title = match t.title.is_empty() {
            true => t.label(),
            false => t.title.clone(),
        };
        // Where the list says how the chat stands, these are the same words.
        let state = t
            .standing(c)
            .filter(|_| !matches!(k, Kind::Offline | Kind::Queued));
        Entry {
            kind: k,
            title,
            home: home(
                self.project_name(t),
                link.map(|l| l.profile.name.as_str()).unwrap_or_default(),
            ),
            state: state.unwrap_or_else(|| Standing::new(LAMP, label, tone)),
            visit: msg(Action::Visit(t.id)),
        }
    }
    /// Those of this window and those of the others, as the bell shows them.
    fn inbox_entries(&self, c: Ink) -> Vec<Entry> {
        let own = self.tabs.iter();
        let own = own.filter_map(|t| Some(self.own_entry(kind(t)?, t, c)));
        let mut all: Vec<_> = own.collect();
        for (window, row) in self.all_waiting() {
            if window.is_empty() && row.key.starts_with(TAB) {
                continue;
            }
            all.push(Entry {
                kind: match row.stand {
                    Stand::Waits => Kind::Request,
                    Stand::Failed => Kind::Failure,
                    Stand::Ready => Kind::Finished,
                    Stand::Runs => Kind::Running,
                },
                title: row.title.clone(),
                home: home(row.project.clone(), &row.place),
                state: row.standing(window.is_empty(), c),
                visit: msg(Action::Go(window, row.key)),
            })
        }
        all.sort_by_key(|entry| entry.kind);
        all
    }

    pub(super) fn inbox_card(&self, c: Ink) -> super::frame::Page<'_> {
        let attention = self.extra.suite.inbox.attention;
        let entries = self.inbox_entries(c);
        let urgent = entries.iter().filter(|e| e.kind <= Kind::Failure).count();
        let mut body = column![
            kit::segmented(
                [
                    ("Tümü", !attention, msg(Action::Attention(false))),
                    ("İşlem bekleyenler", attention, msg(Action::Attention(true)))
                ],
                c
            ),
            small(
                "Açık pencerelerdeki sohbetler. İzinleri sohbetin kendisinde yanıtlarsın.",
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
        let most = if attention { urgent } else { usize::MAX };
        for entry in entries.into_iter().take(most) {
            body = body.push(line(c)).push(
                row![
                    column![
                        small(cut(&entry.title, 58), c.fg),
                        small(entry.home, c.muted),
                        entry.state.view()
                    ]
                    .spacing(2)
                    .width(Fill),
                    press_small("Sohbete git", Look::Outline, Some(entry.visit))
                ]
                .align_y(Center)
                .spacing(8),
            );
        }
        super::frame::Page::new(body)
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
