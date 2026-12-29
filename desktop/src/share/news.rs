//! News for a page that nobody looks at: that an assistant asks for something, is ready or has
//! failed. A phone may show them on its lock screen, so they tell the title of the chat and
//! the kind, and nothing else.
use super::*;
use crate::permit::Want;
use huddlemux_core::remote::Page;

const RING: usize = 64;
const READY: &str = "Yanıt hazır";
const FAILED: &str = "Yanıt tamamlanamadı";

#[derive(Clone, Copy, PartialEq)]
enum Stand {
    Rests,
    Works,
    /// The request in front, by its turn and its number.
    Wants(Want, u64, u64),
}
impl Stand {
    fn of(t: &Tab) -> Self {
        match (t.pending.first(), t.busy) {
            (Some(r), _) => Self::Wants(Want::of(&r.ask), r.turn, r.key),
            (None, true) => Self::Works,
            (None, false) => Self::Rests,
        }
    }
    /// What there is to tell about the way from here to `next`.
    fn news(self, next: Self, t: &Tab) -> Option<&'static str> {
        match next {
            _ if next == self => None,
            Self::Wants(want, ..) => Some(want.state()),
            Self::Works => None,
            Self::Rests => {
                // The next message of the queue goes out by itself.
                let queue = &t.followups.queue;
                let goes_on = !queue.rows().is_empty() && !queue.paused;
                let last = t.docs.last().and_then(|d| d.attempt.as_ref());
                let failed = last.is_some_and(|a| a.failure.is_some());
                (!t.cancelled && !goes_on).then_some(if failed { FAILED } else { READY })
            }
        }
    }
}
struct Line {
    number: u64,
    slot: String,
    text: String,
}
#[derive(Default)]
pub(super) struct News {
    stands: HashMap<String, Stand>,
    ring: VecDeque<Line>,
    number: u64,
}
impl State {
    /// Looks how every shared chat stands and keeps what is new.
    pub(super) fn follow(&mut self, app: &App) {
        let Self { slots, news, .. } = self;
        news.stands
            .retain(|id, _| slots.iter().any(|p| p.id == *id));
        for slot in slots.iter() {
            let Some(t) = app.tabs.iter().find(|t| t.id == slot.tab) else {
                continue;
            };
            let now = Stand::of(t);
            // What was so before the chat was shared is no news.
            let before = news.stands.insert(slot.id.clone(), now).unwrap_or(now);
            if let Some(kind) = before.news(now, t) {
                news.add(slot, kind)
            }
        }
    }
}
impl News {
    fn add(&mut self, slot: &Slot, kind: &str) {
        self.number += 1;
        if self.ring.len() == RING {
            self.ring.pop_front();
        }
        self.ring.push_back(Line {
            number: self.number,
            slot: slot.id.clone(),
            text: json!({"chat":slot.id,"title":slot.title,"kind":kind}).to_string(),
        })
    }
}
impl crate::remote::Remote {
    /// Where a chat is on the shared page, for the message that Telegram or Discord brings to
    /// the phone. The address opens nothing by itself: the device must have been let in. A chat
    /// that one device keeps for itself gets none.
    pub(crate) fn link_of(&self, tab: u64) -> String {
        let link = || {
            let host = self.host.as_ref()?;
            let state = self.live.hub.as_ref()?.0.lock().ok()?;
            let slot = state.slots.iter().find(|p| p.tab == tab)?;
            let open = !state.closed && slot.owner.is_none();
            open.then(|| address(&host.url, &slot.id))
        };
        link().unwrap_or_default()
    }
}
/// With a space before it, to be put behind the words of a message.
fn address(page: &str, slot: &str) -> String {
    format!(" {}/#chat={slot}", page.trim_end_matches('/'))
}
/// The news of the chats that a device may see, for as long as it is let in. After a break
/// the browser says itself which one it had last.
pub(super) fn listen(state: &State, shared: Arc<Mutex<State>>, token: &str, last: &str) -> Page {
    let newest = state.news.number;
    let mut after = last.parse().ok().filter(|n| *n <= newest).unwrap_or(newest);
    let token = token.to_owned();
    Page::Events(Box::new(move || {
        let mut s = shared.lock().ok()?;
        let d = s.devices.get_mut(&token).filter(|d| !d.over())?;
        // It stays in for as long as this stream is open, and then for the usual while.
        d.news = d.news.map(|_| Instant::now());
        let id = d.id.clone();
        let mut frames = String::new();
        for line in s.news.ring.iter().filter(|line| line.number > after) {
            let shown = s
                .slots
                .iter()
                .any(|p| p.id == line.slot && p.visible_to(&id));
            if shown {
                frames.push_str(&format!("id: {}\ndata: {}\n\n", line.number, line.text))
            }
        }
        after = s.news.number;
        Some(frames)
    }))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{call, pair, room};
    use super::*;
    use crate::worker::Request;
    use huddlemux_core::stream::{Ask, Question};

    #[test]
    fn a_message_leads_to_the_chat_only_while_it_is_shared() {
        assert_eq!(
            address("https://pc.ornek.ts.net:8743/", "ab12"),
            " https://pc.ornek.ts.net:8743/#chat=ab12"
        );
        let app = App::new().0;
        assert_eq!(app.remote.link_of(app.tabs[0].id), "");
    }
    #[test]
    fn a_page_in_the_background_hears_the_kind_and_the_title_only() {
        let (hub, id, mut tab) = room(Connection::Claude);
        tab.title = "Testler".into();
        let mut app = App::new().0;
        app.tabs = vec![tab];
        hub.sync(&app);
        let (token, csrf) = pair(&hub, Rights::default());
        let Page::Events(mut news) = call(&hub, "news/now", &token, "", Value::Null) else {
            panic!()
        };
        assert_eq!(news().as_deref(), Some(""), "nothing old is told");
        let t = |app: &mut App, busy: bool, ask: Option<Ask>| {
            let t = &mut app.tabs[0];
            (t.busy, t.turn) = (busy, 7);
            t.pending = ask
                .map(|ask| Request::of(12, 7, 6, ask, None))
                .into_iter()
                .collect();
            hub.sync(app)
        };
        t(&mut app, true, None);
        assert_eq!(news().as_deref(), Some(""));
        t(
            &mut app,
            true,
            Some(Ask::new("Bash", r#"{"command":"GİZLİ"}"#)),
        );
        let told = news().unwrap();
        let line: Value = serde_json::from_str(told.split_once("data: ").unwrap().1).unwrap();
        assert_eq!(
            line,
            json!({"chat":id,"title":"Testler","kind":"İzin bekliyor"})
        );
        // The same request is told once.
        t(
            &mut app,
            true,
            Some(Ask::new("Bash", r#"{"command":"GİZLİ"}"#)),
        );
        assert_eq!(news().as_deref(), Some(""));
        t(&mut app, true, None);
        let question = Question {
            free: true,
            ..Question::new("a", "", "GİZLİ SORU")
        };
        let question = Ask::with_questions("Soru", vec![question]);
        t(&mut app, true, Some(question));
        let told = news().unwrap();
        assert!(told.contains("Sana soruyor") && !told.contains("GİZLİ"));
        t(&mut app, false, None);
        assert!(news().unwrap().contains(READY));
        // Whoever has stopped it knows that.
        t(&mut app, true, None);
        app.tabs[0].cancelled = true;
        t(&mut app, false, None);
        assert_eq!(news().as_deref(), Some(""));
        // It ends with the access, and a page of somebody else gets none.
        assert!(matches!(
            call(&hub, "news/now", "x", &csrf, Value::Null),
            Page::Denied
        ));
        hub.0.lock().unwrap().devices.clear();
        assert!(news().is_none());
    }
}
