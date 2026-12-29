//! For a host that cannot look through all its chats itself (far_hunt.rs). Its searches
//! only run after an explicit choice. Each request reads one
//! authorized page on the host and brings back a match or the next cursor.
use super::{App, Go, Item, Level, Move, Msg, Quote, Sign};
use crate::{app::blocking, find::words::Words, remote::Channel, ssh};
use iced::Task;
use serde_json::json;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct RemoteResults {
    token: Arc<()>,
    rows: Vec<(u64, String)>,
    failed: usize,
}
pub(super) struct RemoteHunt {
    token: Arc<()>,
    generation: u64,
    space: String,
    results: Option<RemoteResults>,
}

impl App {
    fn can_search_host(&self) -> bool {
        self.current().ssh.as_ref().is_some_and(|s| !s.lost)
            && self
                .ssh_link()
                .is_some_and(|l| !l.pipe.closed() && l.knows("search-log-v1"))
    }
    pub(super) fn search_host(&mut self) -> Task<Msg> {
        let query = self.palette.typed.trim().to_owned();
        if !self.can_search_host()
            || !(2..=80).contains(&query.chars().count())
            || query.chars().any(char::is_control)
        {
            return Task::none();
        }
        let Some(link) = self.ssh_link() else {
            return Task::none();
        };
        let Some(target) = &self.current().ssh else {
            return Task::none();
        };
        let pipe = link.road();
        let project = link.root.clone();
        let sessions: Vec<_> = link
            .rows
            .iter()
            .filter_map(|row| {
                let key = row["key"].as_u64()?;
                let revision = self
                    .tabs
                    .iter()
                    .filter_map(|t| t.ssh.as_ref())
                    .find(|s| s.space == target.space && s.key == key)
                    .map_or(0, |s| s.revision);
                Some((key, revision))
            })
            .collect();
        let token = Arc::new(());
        self.palette.remote_hunt = Some(RemoteHunt {
            token: token.clone(),
            generation: link.generation,
            space: target.space.clone(),
            results: None,
        });
        self.refill();
        blocking(
            move || {
                let mut results = RemoteResults {
                    token,
                    rows: Vec::new(),
                    failed: 0,
                };
                'sessions: for (key, revision) in sessions {
                    let mut before = String::new();
                    loop {
                        if Arc::strong_count(&results.token) == 1 {
                            break 'sessions;
                        }
                        let req = json!({"op":"search-log-v1","project":project,"key":key,"revision":revision,"query":query,"before":before});
                        let Ok((_, reply)) = pipe.exchange(req) else {
                            results.failed += 1;
                            break;
                        };
                        if let Some(text) = reply["snippet"].as_str() {
                            if text.chars().count() <= 180
                                && Words::new(&query).find(text).last().is_some()
                            {
                                results.rows.push((key, text.to_owned()));
                            } else {
                                results.failed += 1;
                            }
                            break;
                        }
                        let Some(older) = reply["older"].as_str() else {
                            results.failed += 1;
                            break;
                        };
                        if older.is_empty() {
                            break;
                        }
                        if older == before || older.len() > 64 {
                            results.failed += 1;
                            break;
                        }
                        before = older.to_owned();
                    }
                }
                results
            },
            |r| Move::HostResults(r).into(),
        )
    }
    pub(super) fn host_results(&mut self, results: RemoteResults) {
        if let Some(search) = self.palette.remote_hunt.as_mut()
            && Arc::ptr_eq(&search.token, &results.token)
        {
            search.results = Some(results);
            self.refill();
        }
    }
    pub(super) fn host_rows(&self, items: &mut Vec<Item>) {
        let query = self.palette.typed.trim();
        if !matches!(self.palette.level, Level::Chats | Level::All)
            || self.current().ssh.is_none()
            || self.hunts_there()
            || !self.can_search_host()
            || !(2..=80).contains(&query.chars().count())
            || query.chars().any(char::is_control)
        {
            return;
        }
        let Some(link) = self.ssh_link() else { return };
        let search = self.palette.remote_hunt.as_ref().filter(|h| {
            h.generation == link.generation
                && self
                    .current()
                    .ssh
                    .as_ref()
                    .is_some_and(|s| s.space == h.space)
        });
        let mut action = Item {
            id: "ssh-search".into(),
            note: link.place(),
            ..Item::new(
                Sign::Icon("search"),
                "SSH projesinin mesajlarında ara",
                Go::Stay(Box::new(Move::SearchHost.into())),
            )
        };
        if let Some(search) = search {
            let Some(result) = &search.results else {
                action.title = "Mesajlar aranıyor…".into();
                action.go = Go::Not("SSH");
                items.push(action);
                return;
            };
            for (key, text) in &result.rows {
                let Some(row) = link.rows.iter().find(|r| r["key"] == *key) else {
                    continue;
                };
                let Some(at) = Words::new(query).find(text).pop() else {
                    continue;
                };
                items.push(Item {
                    id: format!("ssh-hit:{key}"),
                    head: "SSH · Mesajlarda",
                    quote: Some(Quote {
                        text: text.clone(),
                        at,
                    }),
                    ..Item::say(
                        Sign::Icon("chat"),
                        ssh::get(row, "title"),
                        ssh::message(ssh::Ui::Open(*key)),
                    )
                });
            }
            if result.failed != 0 {
                action.title = "Yeniden dene".into();
                action.note = format!(
                    "{} {}",
                    result.failed,
                    crate::lang::pick("günlük okunamadı", "unreadable logs")
                );
            } else if result.rows.is_empty() {
                action.title = "SSH mesajlarında eşleşme yok.".into();
            } else {
                return;
            }
        }
        items.push(action);
    }
    pub(super) fn chat_search_hint(&self) -> &'static str {
        if self.current().ssh.is_none() || self.hunts_there() {
            return self.palette.level.ask();
        }
        if self.can_search_host() {
            "SSH başlıklarında ara"
        } else {
            "Yalnızca yereldeki başlıklarda ara"
        }
    }
}
