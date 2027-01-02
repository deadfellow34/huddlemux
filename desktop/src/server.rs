//! The page of a server that the assistant or a task has started: a button that opens it. The
//! server can run on another computer. Then a port of this computer leads there for as long
//! as the server, its chat and the window are there.
use crate::{
    app::{App, Msg, blocking},
    kit::{Look, press, press_small, tip},
    lang::say,
    toast::Toast,
    view::El,
};
use huddlemux_core::{
    chores::pages::{host, moved, port, short},
    jobs::State,
    tunnel::Tunnel,
};
use iced::{Task, widget::tooltip::Position};
use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    sync::Arc,
    time::Duration,
};

const NO_WAY: &str = "Sayfayı açmak için önce bu bilgisayara bağlan.";
const LATE: &str = "Bağlantı kesildi. Yeniden bağlanınca bir daha dene.";
const ELSEWHERE: &str = "Sunucunun sayfası öteki sohbette hazır.";

/// What shows the page.
#[derive(Clone, Debug, PartialEq)]
pub enum By {
    /// A command in the background of this chat.
    Chore(u64, String),
    /// A task of the project that this chat is about.
    Task(u64, usize),
}
#[derive(Clone, Debug)]
pub enum Act {
    /// The button of a command in the background of the current chat.
    Chore(String, String),
    Task(usize, String),
    /// A port of this computer leads there now.
    Ready(Lead),
    /// The page of a chat that was not in view when the way to it was there.
    Show(u64, String),
    Failed(String),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Server(act)
    }
}
/// A port of this computer that leads to a server on another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Lead {
    by: By,
    /// That computer.
    of: String,
    remote: u16,
    local: u16,
    /// The page, as this computer reaches it.
    url: String,
}

/// "Aç · localhost:5173". The address is the one that the server has printed.
pub(crate) fn button<'a>(chore: &str, url: &str, low: bool) -> El<'a> {
    face(url, low, Act::Chore(chore.to_owned(), url.to_owned()))
}
pub(crate) fn task_button<'a>(task: usize, url: &str) -> El<'a> {
    face(url, true, Act::Task(task, url.to_owned()))
}
fn face<'a>(url: &str, low: bool, act: Act) -> El<'a> {
    let words = format!("{} · {}", say("Aç"), short(url));
    let press = if low { press_small } else { press };
    let press = press(words, Look::Outline, Some(act.into()));
    // The button names only the port.
    tip(press, url, Position::Top)
}

/// Nobody on this computer answers here. A browser asks both addresses for "localhost".
fn free(port: u16) -> bool {
    let four = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let six = SocketAddr::from((Ipv6Addr::LOCALHOST, port));
    let answers = |at| TcpStream::connect_timeout(&at, Duration::from_millis(150)).is_ok();
    port >= 1024 && !answers(four) && !answers(six) && TcpListener::bind(four).is_ok()
}
/// The same port when it can be had, because some pages name it in their addresses.
fn local_for(remote: u16) -> Result<u16, String> {
    if free(remote) {
        return Ok(remote);
    }
    let any = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|port| port.local_addr());
    any.map(|at| at.port())
        .map_err(|e| format!("Bu bilgisayarda boş port bulunamadı: {e}"))
}

impl App {
    /// The one place where such a page is opened: beside the chat, where a button leads on to
    /// the user's own browser. `url` leads to this computer.
    pub(crate) fn open_server(&mut self, url: String) -> Task<Msg> {
        self.update(crate::preview::show(url))
    }
    pub(crate) fn server_act(&mut self, act: Act) -> Task<Msg> {
        let tab = self.current().id;
        match act {
            Act::Chore(id, url) => self.serve(By::Chore(tab, id), url),
            Act::Task(id, url) => self.serve(By::Task(tab, id), url),
            // The server may have ended while the way to it was opened. `servers_follow`
            // closes that way.
            Act::Ready(lead) => {
                let (By::Chore(chat, _) | By::Task(chat, _)) = lead.by;
                let (lives, url) = (self.serves(&lead.by), lead.url.clone());
                self.leads.push(lead);
                if !lives {
                    return Task::none();
                }
                // The user may be in another chat by now, which has a page of its own.
                if chat != tab {
                    let show = Act::Show(chat, url).into();
                    return self.toast(Toast::new(ELSEWHERE).action("Aç", show));
                }
                self.open_server(url)
            }
            Act::Show(chat, url) => {
                let there = self.update(Msg::Focus(chat));
                match self.current().id == chat {
                    true => Task::batch([there, self.open_server(url)]),
                    false => there,
                }
            }
            Act::Failed(why) => self.toast(Toast::error(why)),
        }
    }
    fn serve(&mut self, by: By, url: String) -> Task<Msg> {
        let Some((there, remote)) = host(&url).zip(port(&url)) else {
            return Task::none();
        };
        if self.current().ssh.is_none() {
            return self.open_server(url);
        }
        let Some(link) = self.ssh_link().filter(|link| !link.pipe.closed()) else {
            return self.toast(Toast::error(NO_WAY));
        };
        let (profile, pipe) = (link.profile.clone(), Arc::downgrade(&link.pipe));
        let of = profile.id();
        if let Some(local) = self.leads_to(&of, remote)
            && let Some(url) = moved(&url, local)
        {
            let lead = Lead {
                by,
                of,
                remote,
                local,
                url,
            };
            self.leads.retain(|known| *known != lead);
            return self.server_act(Act::Ready(lead));
        }
        let tunnels = self.extra.suite.tunnels.clone();
        let opens = move || {
            let local = local_for(remote)?;
            let url = moved(&url, local).ok_or_else(|| LATE.to_owned())?;
            let cmd = profile.tunnel(local, there, remote)?;
            let tunnel = Tunnel::open(of.clone(), profile.name.clone(), cmd, local, remote)?;
            let mut list = tunnels.lock().map_err(|e| e.to_string())?;
            // The user may have disconnected while it was opening.
            if pipe.upgrade().is_none_or(|pipe| pipe.closed()) {
                return Err(LATE.into());
            }
            list.push(tunnel);
            Ok(Lead {
                by,
                of,
                remote,
                local,
                url,
            })
        };
        blocking(opens, |res: Result<Lead, String>| {
            res.map_or_else(Act::Failed, Act::Ready).into()
        })
    }
    /// The port here that leads to that one already.
    fn leads_to(&self, of: &str, remote: u16) -> Option<u16> {
        let known = |lead: &&Lead| lead.of == of && lead.remote == remote;
        let local = self.leads.iter().find(known)?.local;
        let mut list = self.extra.suite.tunnels.lock().ok()?;
        let mut same = list.iter_mut().filter(|t| t.of == of);
        let lives = same.any(|t| t.local_port == local && t.alive());
        lives.then_some(local)
    }
    fn serves(&self, by: &By) -> bool {
        let (By::Chore(tab, _) | By::Task(tab, _)) = by;
        let Some(t) = self.tabs.iter().find(|t| t.id == *tab) else {
            return false;
        };
        match by {
            By::Chore(_, id) => t.runs_chore(id),
            By::Task(_, id) => {
                let link = t.ssh.as_ref().and_then(|s| self.ssh.links.get(&s.space));
                let list = link.map(|link| &link.list.briefs);
                list.is_some_and(|rows| {
                    let runs = |b: &huddlemux_core::jobs::Brief| b.state == State::Running;
                    rows.iter().any(|b| b.id == *id && runs(b))
                })
            }
        }
    }
    /// After every message: a way to a server that has ended is closed.
    pub(crate) fn servers_follow(&mut self) {
        if self.leads.is_empty() {
            return;
        }
        let leads = std::mem::take(&mut self.leads);
        let (stay, over): (Vec<_>, Vec<_>) = leads.into_iter().partition(|l| self.serves(&l.by));
        let used = |lead: &Lead| {
            stay.iter()
                .any(|l| (&l.of, l.local) == (&lead.of, lead.local))
        };
        if let Ok(mut list) = self.extra.suite.tunnels.lock() {
            for lead in over.iter().filter(|lead| !used(lead)) {
                list.retain(|t| (&t.of, t.local_port) != (&lead.of, lead.local))
            }
        }
        self.leads = stay
    }
    /// The window closes, and nothing that it has opened stays behind.
    pub(crate) fn servers_close(&mut self) {
        self.leads.clear();
        if let Ok(mut list) = self.extra.suite.tunnels.lock() {
            list.clear()
        }
    }
}

#[cfg(test)]
mod tests;
