//! A page of this computer beside the chat: seen and used in the panel, and an element of
//! it goes into the message when somebody picks it. The browser that draws it is one of
//! the computer, without a window and with a folder of its own (launch.rs). What the page
//! may do stands in page/guard.rs.
mod address;
mod element;
mod engine;
mod faults;
mod find;
mod keys;
mod launch;
mod near;
mod news;
mod pace;
mod page;
mod screen;
mod size;
mod socket;
mod view;
mod wire;

#[cfg(test)]
mod live_tests;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

use crate::{
    app::{App, Msg, Page as Place, focus},
    extra,
    panel::Tab,
    toast::Toast,
};
use address::{Address, Refused};
use element::{Element, Mark};
use engine::{Blocked, Engine, News, Order, Picture, View, Why};
use faults::Faults;
use iced::{Task, widget::image::Handle};
use image::RgbaImage;
pub use launch::sweep;
use page::Hand;
use screen::Shared;
use size::Size;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

const FIELD: &str = "preview-address";
const WISH: &str = "preview-wish";
/// A question of the page takes no answer in its first moment.
const GUARD: Duration = Duration::from_millis(700);

/// What is known about the page in view.
#[derive(Default)]
struct Live {
    url: String,
    back: bool,
    forward: bool,
    loads: bool,
    faults: Faults,
    /// It did not come. The word of the browser for it, as far as there is one.
    failed: Option<String>,
    crashed: bool,
    /// It wants to go there, and nobody has said yes to that host.
    leaves: Option<Address>,
    /// When the page asked for that. None: it was typed here.
    asked: Option<Instant>,
    /// A question of its own, and whether there is a no to it.
    asks: Option<(bool, String)>,
    blocked: Option<Blocked>,
    over: Option<Mark>,
    hand: Hand,
}
/// What lies over the lower end of the page.
enum Card {
    /// The element somebody has picked, its picture, and what is to be done about it.
    Element {
        own: Element,
        picture: Option<(Arc<RgbaImage>, Handle)>,
        wish: String,
    },
    Faults,
}
#[derive(Default)]
pub struct Preview {
    engine: Option<Engine>,
    /// The browsers so far. News of an old one count no more.
    run: u64,
    ended: Option<Why>,
    /// Nobody sees it, so the page rests.
    rests: bool,
    /// The chat whose page is in view, and the last address of each.
    chat: Option<u64>,
    pages: HashMap<u64, String>,
    /// Hosts elsewhere that the user has said yes to.
    allowed: HashSet<String>,
    live: Live,
    picture: Option<Picture>,
    size: Size,
    picks: bool,
    card: Option<Card>,
    /// What stands in the field, and whether somebody is still writing it.
    typed: String,
    writes: bool,
    refused: Option<Refused>,
    /// Servers of this computer that answer.
    near: Vec<u16>,
    shared: Rc<Shared>,
}
#[derive(Clone, Debug)]
pub enum Act {
    News(u64, News),
    /// Opens the tab with this address.
    Open(String),
    /// Opens it, and leaves the address to somebody.
    Begin,
    Typed(String),
    Go,
    Walk(bool),
    Reload,
    Stop,
    /// In the browser of the user.
    Outside,
    Size(Size),
    Pick(bool),
    Shot,
    /// An answer about this address elsewhere.
    Leave(Leaving, String),
    /// To a question of the page.
    Answer(bool),
    /// What was blocked is read.
    Quiet,
    Faults,
    Wish(String),
    /// What lies in the card goes into the message, or nowhere.
    Add,
    Drop,
    /// A picture was written into a file, for this chat.
    Kept(u64, Result<PathBuf, String>),
    Near(Vec<u16>),
    /// Looks for servers again.
    Look,
}
#[derive(Clone, Copy, Debug)]
pub enum Leaving {
    Here,
    Outside,
    No,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Preview(act).into()
    }
}
impl Act {
    /// It changes nothing but the page, and comes many times in a second.
    pub fn light(&self) -> bool {
        use News::{Hand, Over, Picture};
        matches!(self, Self::News(_, Picture | Over(_) | Hand(_)))
    }
}
/// For every button that opens a page of this computer, as that of a server which was
/// started here: the tab with it in this window. The way over which the port of another
/// computer comes here is made before that.
#[cfg_attr(not(any(test, feature = "visual-test")), allow(dead_code))]
pub fn show(url: impl Into<String>) -> Msg {
    Act::Open(url.into()).into()
}
/// The tab, for somebody who has the address in the head.
pub fn begin() -> Msg {
    Act::Begin.into()
}

impl Preview {
    fn send(&self, order: Order) {
        if let Some(engine) = &self.engine {
            engine.line.send(order)
        }
    }
    /// Whether this is the page in view.
    #[cfg(test)]
    pub fn shows(&self, url: &str) -> bool {
        self.live.url == url
    }
    /// The keyboard writes into the page, so Tab belongs to it as well.
    pub fn typing(&self) -> bool {
        self.shared.typing.get()
    }
    fn address(&self) -> Option<Address> {
        Address::read(&self.live.url).ok()
    }
    /// Begins the browser with the page of the chat in view.
    fn start(&mut self) -> Task<Msg> {
        self.run += 1;
        let run = self.run;
        let usual = || Size::Panel.view(iced::Size::new(600., 700.), crate::graphics::scale());
        let view: View = self.shared.view.get().unwrap_or_else(usual);
        let (engine, news) = Engine::start(view);
        self.engine = Some(engine);
        (self.ended, self.rests) = (None, false);
        self.allowed
            .iter()
            .for_each(|host| self.send(Order::Allow(host.clone())));
        self.live.loads = true;
        self.send(Order::Go(self.live.url.clone()));
        Task::run(news, move |news| Act::News(run, news).into())
    }
    /// To an address that may be opened. A page that is there already loads again.
    fn go(&mut self, address: &Address) -> Task<Msg> {
        let same = self.live.url == address.url() && self.live.failed.is_none();
        let old = std::mem::take(&mut self.live);
        self.live = Live {
            url: address.url().into(),
            back: old.back,
            forward: old.forward,
            loads: true,
            ..Live::default()
        };
        self.typed = address.short().into();
        (self.writes, self.refused, self.picks, self.card) = (false, None, false, None);
        if let Some(chat) = self.chat {
            self.pages.insert(chat, address.url().into());
        }
        if self.engine.is_none() {
            return self.start();
        }
        self.send(match same {
            true => Order::Reload,
            false => Order::Go(address.url().into()),
        });
        Task::none()
    }
    fn wants(&mut self, address: Result<Address, Refused>) -> Task<Msg> {
        match address {
            Ok(address) if address.near() || self.allowed.contains(address.host()) => {
                return self.go(&address);
            }
            Ok(address) => {
                (self.live.leaves, self.live.asked, self.refused) = (Some(address), None, None)
            }
            Err(why) => self.refused = Some(why),
        }
        Task::none()
    }
    /// The page of another chat, or none when that has had none.
    fn turn_to(&mut self, chat: u64) -> Task<Msg> {
        self.chat = Some(chat);
        (self.live, self.picture) = (Live::default(), None);
        (self.writes, self.refused, self.picks, self.card) = (false, None, false, None);
        self.typed.clear();
        let known = self.pages.get(&chat).map(|url| Address::read(url));
        match known {
            Some(Ok(address)) => self.go(&address),
            _ => near::look(),
        }
    }
    fn rest(&mut self, on: bool) {
        if std::mem::replace(&mut self.rests, on) != on {
            self.send(Order::Rest(on))
        }
    }
    /// Lets the browser end. What comes back waits for that.
    pub fn close(&mut self) -> Option<impl FnOnce() + Send + 'static> {
        self.engine.take().map(Engine::close)
    }
}
impl App {
    fn preview_there(&self) -> bool {
        self.page == Place::Chat && !self.is_mini() && self.panel_shows(Tab::Preview)
    }
    /// After every message: the page of another chat is in view, or none.
    pub(crate) fn preview_follows(&mut self) -> Task<Msg> {
        let (there, chat) = (self.preview_there(), self.current().id);
        let open = self.tabs.len();
        let p = &mut self.extra.preview;
        if !there {
            p.rest(true);
            p.picks = false;
            return Task::none();
        }
        if p.pages.len() > open {
            let tabs = &self.tabs;
            p.pages.retain(|id, _| tabs.iter().any(|t| t.id == *id))
        }
        if p.chat != Some(chat) {
            let task = p.turn_to(chat);
            p.rest(p.live.url.is_empty());
            return task;
        }
        p.rest(p.live.url.is_empty());
        // It has ended while nobody looked, and somebody looks again.
        let again = p.engine.is_none() && p.ended == Some(Why::Rested);
        match again && !p.live.url.is_empty() {
            true => p.start(),
            false => Task::none(),
        }
    }
    pub(crate) fn preview_do(&mut self, act: Act) -> Task<Msg> {
        let p = &mut self.extra.preview;
        match act {
            Act::News(run, news) if run == p.run => return self.preview_heard(news),
            Act::News(..) => {}
            Act::Open(url) => {
                let shown = self.panel_act(crate::panel::Act::Show(Tab::Preview));
                let chat = self.current().id;
                let p = &mut self.extra.preview;
                let turned = match p.chat == Some(chat) {
                    true => Task::none(),
                    false => p.turn_to(chat),
                };
                p.typed = url;
                let address = Address::typed(&p.typed);
                return Task::batch([shown, turned, p.wants(address)]);
            }
            Act::Begin => {
                let shown = self.panel_act(crate::panel::Act::Show(Tab::Preview));
                return shown.chain(crate::layer::take(FIELD));
            }
            Act::Typed(words) => {
                (p.typed, p.writes, p.refused) = (words, true, None);
            }
            Act::Go => {
                let address = Address::typed(&p.typed);
                return p.wants(address);
            }
            Act::Walk(on) => p.send(Order::Walk(on)),
            Act::Reload => {
                // One that has never come has nothing to load again.
                if let Some(address) = p.address() {
                    let stuck = p.engine.is_none() || p.live.crashed;
                    if stuck {
                        p.engine = None
                    }
                    return p.go(&address);
                }
            }
            Act::Stop => {
                p.live.loads = false;
                p.send(Order::Stop)
            }
            Act::Outside => {
                let there = p.address().map(|address| address.url().to_owned());
                if let Some(url) = there.or(Address::typed(&p.typed).ok().map(|a| a.url().into())) {
                    return self.update(Msg::OpenLink(url));
                }
            }
            Act::Size(size) => p.size = size,
            Act::Pick(on) => {
                (p.picks, p.live.over) = (on, None);
                if on {
                    p.card = None;
                    return crate::layer::take(screen::ID);
                }
            }
            Act::Shot => p.send(Order::Shot),
            Act::Leave(what, url) => return self.preview_leaves(what, &url),
            Act::Answer(yes) => {
                p.live.asks = None;
                p.send(Order::Answer(yes));
                return crate::layer::take(screen::ID);
            }
            Act::Quiet => p.live.blocked = None,
            Act::Faults => {
                p.card = match p.card {
                    Some(Card::Faults) => None,
                    _ => Some(Card::Faults),
                }
            }
            Act::Wish(words) => {
                if let Some(Card::Element { wish, .. }) = &mut p.card {
                    *wish = words
                }
            }
            Act::Drop => {
                p.card = None;
                return focus();
            }
            Act::Add => return self.preview_adds(),
            Act::Kept(chat, kept) => return self.preview_kept(chat, kept),
            Act::Near(ports) => p.near = ports,
            Act::Look => return near::look(),
        }
        Task::none()
    }
    fn preview_leaves(&mut self, what: Leaving, url: &str) -> Task<Msg> {
        let p = &mut self.extra.preview;
        // The page may have changed its question under the finger. The first moment does not
        // count either: that press was meant for something else.
        if p.live.asked.is_some_and(|at| at.elapsed() < GUARD) {
            return Task::none();
        }
        let Some(address) = p.live.leaves.take_if(|address| address.url() == url) else {
            return Task::none();
        };
        match what {
            Leaving::Here => {
                p.allowed.insert(address.host().into());
                p.send(Order::Allow(address.host().into()));
                p.go(&address)
            }
            Leaving::Outside => self.update(Msg::OpenLink(address.url().into())),
            Leaving::No => {
                if let Some(address) = p.address() {
                    p.typed = address.short().into()
                }
                Task::none()
            }
        }
    }
    /// What was read from the page goes into the message, marked as such.
    fn preview_adds(&mut self) -> Task<Msg> {
        if let Some(why) = self.no_adding() {
            return self.toast(Toast::new(format!("{why}.")));
        }
        let chat = self.current().id;
        let p = &mut self.extra.preview;
        let (about, facts, picture, wish) = match p.card.take() {
            Some(Card::Element { own, picture, wish }) => {
                let picture = picture.map(|(picture, _)| picture);
                (own.mark.name.clone(), own.facts().to_owned(), picture, wish)
            }
            Some(Card::Faults) => {
                let told = p.live.faults.told(&p.live.url);
                (String::from("konsol hataları"), told, None, String::new())
            }
            None => return Task::none(),
        };
        if let Err(why) = self.lay_read(&about, &facts) {
            return self.toast(Toast::error(why));
        }
        let words = match wish.trim() {
            "" => focus(),
            wish => self.put_below(wish),
        };
        Task::batch([words, self.preview_keeps(chat, picture)])
    }
    /// A picture of the page becomes a file, as every pasted one does.
    fn preview_keeps(&self, chat: u64, picture: Option<Arc<RgbaImage>>) -> Task<Msg> {
        let Some(picture) = picture.filter(|_| self.no_pictures().is_none()) else {
            return Task::none();
        };
        crate::app::blocking(
            move || crate::pictures::store(Arc::unwrap_or_clone(picture)),
            move |kept| Act::Kept(chat, kept).into(),
        )
    }
    fn preview_kept(&mut self, chat: u64, kept: Result<PathBuf, String>) -> Task<Msg> {
        match kept {
            Ok(path) if self.current().id == chat => self.add_pictures(vec![path]),
            Ok(_) => Task::none(),
            Err(why) => {
                log::warn!("preview: {why}");
                self.toast(Toast::error(
                    "Görsel kaydedilemedi. Diskte yer olup olmadığına bak.",
                ))
            }
        }
    }
}
