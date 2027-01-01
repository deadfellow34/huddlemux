//! Which of the commands in the background show a page. On this computer the window reads what
//! they print; another computer does that itself and tells the page with the list.
use super::{Act, Chore};
use crate::app::{App, Msg, Tab};
use huddlemux_core::chores::{Log, pages};
use iced::{
    Subscription,
    futures::{Stream, stream},
};
use std::{
    collections::VecDeque,
    hash::{Hash, Hasher},
    sync::Arc,
    time::Duration,
};

const PULSE: Duration = Duration::from_secs(1);

struct Watch {
    tab: u64,
    rows: Vec<Chore>,
}
impl Hash for Watch {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.tab.hash(h);
        self.rows.iter().for_each(|c| c.id.hash(h))
    }
}
fn told(watch: &Arc<Watch>) -> impl Stream<Item = Msg> + use<> {
    let first = (watch.clone(), pages::Pages::default(), VecDeque::new());
    stream::unfold(first, |(watch, mut known, mut news)| async move {
        loop {
            if let Some(msg) = news.pop_front() {
                return Some((msg, (watch, known, news)));
            }
            let due = known.due(&watch.rows);
            let read = move || {
                let read = due.into_iter().map(|(id, log)| (id, pages::named(&log)));
                read.collect::<Vec<_>>()
            };
            for (id, page) in tokio::task::spawn_blocking(read).await.ok()? {
                if known.found(&id, page)
                    && let Some(url) = known.of(&id)
                {
                    news.push_back(Act::Page(watch.tab, id.clone(), url.to_owned()).into())
                }
            }
            if news.is_empty() {
                tokio::time::sleep(PULSE).await
            }
        }
    })
}

impl Tab {
    /// The page that this one shows.
    pub(crate) fn page_of(&self, chore: &Chore) -> Option<&str> {
        self.chores.pages.get(&chore.id).map(String::as_str)
    }
    pub(crate) fn has_page(&self, id: &str) -> bool {
        self.chores.pages.contains_key(id)
    }
    /// It is in the list, also while nobody hears of the other computer.
    pub(crate) fn runs_chore(&self, id: &str) -> bool {
        self.chores.rows.iter().any(|c| c.id == id)
    }
    /// Only an address of the own computer counts, whoever names it.
    pub(crate) fn shows_page(&mut self, id: String, url: String) {
        let sound = pages::page(&url).filter(|own| *own == url);
        if let Some(url) = sound.filter(|_| self.runs_chore(&id)) {
            self.chores.pages.insert(id, url);
        }
    }
}
impl App {
    pub(crate) fn chore_pages(&self) -> Subscription<Msg> {
        // Also of the chats behind: only a page tells a server from work that ends.
        let ours = self.tabs.iter().filter(|t| t.ssh.is_none());
        Subscription::batch(ours.filter_map(|t| {
            let rows = t.chores().iter().filter(|c| c.log != Log::None);
            let rows: Vec<_> = rows.cloned().collect();
            let watch = Arc::new(Watch { tab: t.id, rows });
            (!watch.rows.is_empty()).then(|| Subscription::run_with(watch, told))
        }))
    }
}
