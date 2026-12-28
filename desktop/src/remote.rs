//! Independent of the local composer and its command router. Only the wire
//! protocol can address the remote project. No local jobs use peer-supplied paths.
use crate::{
    app::{App, Doc, Msg, blocking},
    platform,
};
use huddlemux_core::remote::{Client, DENIED, Host, Reply, Request, Session, endpoint};
use iced::{
    Task,
    widget::{operation, scrollable, text_editor},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
mod view;

/// The words may still be typed, so the other computer is asked this much later.
const PAUSE: Duration = Duration::from_millis(300);
/// The fields of the form for a code.
const ADDRESS: &str = "remote-address";
const CODE: &str = "remote-code";
type PageData = Arc<Mutex<(Reply, Vec<Doc>)>>;
type ResultData = Result<PageData, String>;

/// This shared view lays out the entire page at once. Prepare its replies on
/// the client worker, leaving plain user bubbles and folded recaps unparsed.
fn prepare(mut reply: Reply) -> PageData {
    let docs = std::mem::take(&mut reply.messages)
        .into_iter()
        .map(|message| {
            let d = Doc::from_message(message);
            if !d.user {
                for p in &d.pieces {
                    let _ = p.items(&d.raw);
                }
            }
            d
        })
        .collect();
    Arc::new(Mutex::new((reply, docs)))
}
/// A synchronous exchange on a background worker. The transport owns
/// authentication, framing and deadlines. Session extensions stay SSH-only.
pub(crate) trait Channel {
    type Input;
    type Output;
    fn exchange(&self, request: Self::Input) -> Result<Self::Output, String>;
}
impl Channel for Client {
    type Input = Request;
    type Output = Reply;
    fn exchange(&self, req: Request) -> Result<Reply, String> {
        self.call(&req)
    }
}
#[derive(Clone)]
pub enum Ui {
    Address(String),
    Code(String),
    Connect,
    Disconnect,
    Opened(Result<(), String>),
    Query(String),
    /// Nothing more was typed for a moment.
    Typed(u64),
    List,
    Open(u64),
    Older,
    Load,
    Draft(text_editor::Action),
    Send,
    Poll,
    Cancel,
    Copy(usize),
    CopyCode(usize, usize),
    /// Shows or hides the summary of a full context.
    Unfold(usize),
    Arrived(u64, Request, ResultData),
    Stopped(u64, Result<(), String>),
    Browser(crate::share::panel::Control),
    Follow(bool),
    Latest,
    Refresh,
}
impl std::fmt::Debug for Ui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Remote")
    }
}
#[derive(Default)]
pub struct Remote {
    pub host: Option<Arc<Host>>,
    pub live: crate::share::Sharing,
    loaded: bool,
    pub address: String,
    pub code: String,
    client: Option<Client>,
    pub online: bool,
    pub query: String,
    /// Counts the changes of `query`.
    typed: u64,
    pub sessions: Vec<Session>,
    selected: Option<Session>,
    drafts: HashMap<u64, text_editor::Content>,
    draft: text_editor::Content,
    docs: Vec<Doc>,
    before: String,
    writable: bool,
    revision: u64,
    offset: usize,
    pub running: bool,
    waiting: bool,
    follow: bool,
    receiving: bool,
    seq: u64,
    pub notice: String,
    pub error: String,
    /// The field of the form that `error` is about, by its name.
    flaw: Option<&'static str>,
}
impl Remote {
    /// A field that was wrong is typed in again.
    fn unmark(&mut self) {
        if self.flaw.take().is_some() {
            self.error.clear()
        }
    }
    /// The form cannot be used; the cursor goes to the field that is wrong.
    fn refuse(&mut self) -> Task<Msg> {
        let address = self.address.trim().trim_end_matches('/');
        let (field, words) = match endpoint(address) {
            Err(_) => (
                ADDRESS,
                "Adresi paylaşan bilgisayarda yazdığı gibi gir, https:// ile başlar ve bir port ile biter.",
            ),
            Ok(_) => (CODE, "Paylaşım kodu 24 haneli olmalı."),
        };
        self.flaw = Some(field);
        self.error = words.into();
        operation::focus(field)
    }
    pub fn hosted(&self) -> bool {
        match &self.host {
            Some(host) => host.active(),
            None => self.shared_at().is_some(),
        }
    }
    /// Which page is in view: the form, the list or one of the chats.
    pub(crate) fn place(&self) -> u64 {
        match &self.selected {
            _ if !self.online => 0,
            None => 1,
            Some(s) => 1 + s.key,
        }
    }
    fn choose(&mut self, next: Option<Session>) {
        if let Some(old) = self.selected.take() {
            self.drafts.insert(old.key, std::mem::take(&mut self.draft));
        }
        if let Some(row) = &next {
            self.draft = self.drafts.remove(&row.key).unwrap_or_default();
        }
        self.loaded = false;
        self.selected = next;
        self.docs.clear();
        self.follow = true;
        self.running = false;
        self.receiving = false;
        self.before.clear();
        self.waiting = false;
        self.revision = 0;
        self.offset = 0;
        self.seq += 1;
    }
    fn request(&mut self, request: Request) -> Task<Msg> {
        let Some(peer) = self.client.clone() else {
            return Task::none();
        };
        if self.waiting {
            return Task::none();
        }
        self.seq += 1;
        self.waiting = true;
        self.error.clear();
        let seq = self.seq;
        let req = request.clone();
        blocking(
            move || peer.exchange(req).map(prepare),
            move |r| Msg::Peer(Ui::Arrived(seq, request.clone(), r)),
        )
    }
    fn receive(&mut self, req: Request, result: ResultData) -> Task<Msg> {
        self.waiting = false;
        let Ok(data) = result else {
            self.error = result.err().unwrap_or_default();
            self.running = false;
            self.notice.clear();
            if !self.online {
                self.client = None;
                if self.error == DENIED {
                    self.flaw = Some(CODE);
                    self.error = "Kod veya Tailscale hesabı kabul edilmedi. Paylaşan bilgisayardaki kodu yeniden yaz. İki bilgisayarda da aynı Tailscale hesabı açık olmalı.".into();
                    return operation::focus(CODE);
                }
            }
            return Task::none();
        };
        let (reply, mut docs) = std::mem::take(&mut *data.lock().expect("reply"));
        self.notice = reply.notice;
        self.writable = reply.writable;
        match req {
            Request::List(_) => {
                self.online = true;
                self.sessions = reply.sessions;
                self.code.clear();
                if self.sessions.is_empty() {
                    self.notice = "Sohbet bulunamadı.".into()
                }
                return Task::none();
            }
            Request::Read(_, cursor) => {
                self.before = reply.older;
                if !cursor.is_empty() {
                    docs.append(&mut self.docs);
                    self.docs = docs;
                    return Task::none();
                }
                self.docs = docs;
                self.loaded = true;
                self.receiving = false;
            }
            Request::Send(_, _, text) => {
                if self.draft.text() == text {
                    self.draft = text_editor::Content::new()
                }
                self.docs.push(Doc::new(true, text));
                self.receiving = false;
                self.follow = true;
            }
            Request::Load(..) => {
                self.receiving = false;
            }
            Request::Poll(..) => {
                if !docs.is_empty() {
                    self.docs = docs;
                }
                if !reply.delta.is_empty() {
                    if self.receiving
                        && let Some(d) = self.docs.last_mut()
                    {
                        d.append(&reply.delta)
                    } else {
                        // The log can have a part of this answer already. All of it comes now.
                        while let Some(d) = self.docs.last()
                            && !d.user
                            && reply.delta.contains(d.raw.trim())
                        {
                            self.docs.pop();
                        }
                        self.docs.push(Doc::new(false, reply.delta));
                        self.receiving = true
                    }
                }
            }
            Request::Cancel(..) => {}
        }
        self.running = reply.active;
        self.offset = reply.offset;
        self.revision = reply.revision;
        if self.follow {
            return end();
        }
        Task::none()
    }
}
#[cfg(any(test, feature = "visual-test"))]
impl Remote {
    /// Online with a long session list, or (`open`) inside the first session
    /// with enough messages to overflow the history. Layout tests only.
    pub(crate) fn fixture(&mut self, open: bool) {
        const SESSIONS: u64 = 24;
        const MESSAGES: usize = 12;
        self.online = true;
        self.address = "https://pc.test-lab.ts.net:8743".into();
        self.sessions = (1..=SESSIONS)
            .map(|key| Session {
                key,
                title: format!("Konuşma {key}"),
                connection: ["Codex · ChatGPT", "Claude Code"][key as usize % 2].into(),
                project: "/home/test/proje".into(),
                ..Default::default()
            })
            .collect();
        self.choose(open.then(|| self.sessions[0].clone()));
        if open {
            self.writable = true;
            self.loaded = true;
            self.docs = (0..MESSAGES)
                .map(|i| {
                    let line = "Uzun bir uzak yanıt satırı, kaydırma çubuğu için. ";
                    Doc::new(i % 2 == 0, format!("İleti {i}\n\n{}", line.repeat(6)))
                })
                .collect();
        }
    }
}
fn end() -> Task<Msg> {
    operation::scroll_to(
        "remote-history",
        scrollable::AbsoluteOffset { x: 0., y: 0. },
    )
}
impl App {
    pub fn peer(&mut self, msg: Ui) -> Task<Msg> {
        let r = &mut self.remote;
        let key = r.selected.as_ref().map_or(0, |s| s.key);
        match msg {
            Ui::Address(s) => {
                r.unmark();
                r.address = s
            }
            Ui::Code(s) => {
                r.unmark();
                r.code = s
            }
            Ui::Query(s) => {
                r.query = s;
                r.typed += 1;
                let n = r.typed;
                let rest = async { tokio::time::sleep(PAUSE).await };
                return Task::perform(rest, move |()| Msg::Peer(Ui::Typed(n)));
            }
            // A chat that was opened in the meantime stays open.
            Ui::Typed(n) if n == r.typed && r.online && r.selected.is_none() => {
                return self.peer(Ui::List);
            }
            Ui::Connect if !r.waiting => {
                r.unmark();
                match Client::new(&r.address, &r.code, platform::transport()) {
                    Ok(client) => r.client = Some(client),
                    Err(_) => return r.refuse(),
                }
                r.notice = "Bağlanıyor…".into();
                return r.request(Request::List(String::new()));
            }
            Ui::Opened(Err(e)) => r.error = e,
            Ui::Disconnect => {
                r.choose(None);
                r.query.clear();
                r.sessions.clear();
                r.drafts.clear();
                r.online = false;
                r.client = None;
                r.code.clear();
                r.notice.clear();
                r.unmark();
                r.error.clear();
            }
            Ui::List => {
                r.typed += 1;
                r.choose(None);
                return r.request(Request::List(r.query.clone()));
            }
            Ui::Open(k) => {
                if let Some(s) = r.sessions.iter().find(|s| s.key == k).cloned() {
                    r.choose(Some(s));
                    return Task::batch([
                        r.request(Request::Read(k, String::new())),
                        operation::focus("remote-draft"),
                    ]);
                }
            }
            Ui::Refresh if key > 0 && !r.waiting => {
                return r.request(Request::Read(key, String::new()));
            }
            Ui::Older if !r.before.is_empty() && !r.running => {
                return r.request(Request::Read(key, r.before.clone()));
            }
            Ui::Load if r.loaded && !r.running && r.writable => {
                return r.request(Request::Load(key, r.revision));
            }
            Ui::Draft(action) => r.draft.perform(action),
            Ui::Send if key > 0 && r.loaded && !r.running && !r.waiting && r.writable => {
                let text = r.draft.text();
                if text.trim().is_empty() {
                    return Task::none();
                }
                if text.len() > 96 * 1024 {
                    r.error = "Mesaj çok uzun. En çok 96 KiB gönderilebilir.".into();
                    return Task::none();
                }
                return r.request(Request::Send(key, r.revision, text));
            }
            Ui::Poll if r.running && !r.waiting => {
                return r.request(Request::Poll(key, r.revision, r.offset));
            }
            Ui::Cancel if r.running => {
                if let Some(peer) = r.client.clone() {
                    let (seq, rev) = (r.seq, r.revision);
                    r.notice = "Durduruluyor…".into();
                    return blocking(
                        move || peer.exchange(Request::Cancel(key, rev)).map(|_| ()),
                        move |v| Msg::Peer(Ui::Stopped(seq, v)),
                    );
                }
            }
            Ui::Stopped(n, Err(e)) if r.seq == n => r.error = e,
            Ui::Arrived(n, req, result) if r.seq == n => return r.receive(req, result),
            Ui::Copy(i) => {
                if let Some(doc) = r.docs.get(i) {
                    return iced::clipboard::write(doc.raw.clone());
                }
            }
            Ui::CopyCode(i, j) => {
                if let Some((_, code)) = r.docs.get(i).and_then(|d| d.code(j)) {
                    return iced::clipboard::write(code.to_owned());
                }
            }
            Ui::Unfold(i) => {
                if let Some(doc) = r.docs.get_mut(i) {
                    doc.open = !doc.open
                }
            }
            Ui::Follow(f) => r.follow = f,
            Ui::Latest => {
                r.follow = true;
                return end();
            }
            Ui::Browser(control) => return self.share_control(control),
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn add(r: &mut Remote, text: &str) {
        r.draft
            .perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                Arc::new(text.into()),
            )));
    }
    fn data(reply: Reply) -> ResultData {
        Ok(prepare(reply))
    }
    #[test]
    fn the_list_is_asked_for_after_the_last_key() {
        let mut app = App::new().0;
        let address = "https://pc.test-lab.ts.net:8743";
        let code = "0123456789abcdef01234567";
        app.remote.fixture(false);
        app.remote.client = Some(Client::new(address, code, platform::transport()).unwrap());
        // The tasks ask over the network, so none of them is run here. This
        // tells whether one was made.
        let asks = |app: &mut App, what| {
            app.remote.waiting = false;
            let _ = app.update(Msg::Peer(what));
            app.remote.waiting
        };
        assert!(!asks(&mut app, Ui::Query("k".into())));
        assert!(!asks(&mut app, Ui::Query("ka".into())));
        assert!(!asks(&mut app, Ui::Typed(1)), "there was one more key");
        assert!(asks(&mut app, Ui::Typed(2)));
        // Enter does not wait, and then nothing is asked twice.
        assert!(!asks(&mut app, Ui::Query("kar".into())));
        let typed = app.remote.typed;
        assert!(asks(&mut app, Ui::List));
        assert!(!asks(&mut app, Ui::Typed(typed)));
        // It does not lead away from a chat.
        assert!(!asks(&mut app, Ui::Query("karg".into())));
        let typed = app.remote.typed;
        assert!(asks(&mut app, Ui::Open(1)));
        assert!(!asks(&mut app, Ui::Typed(typed)));
        assert_eq!(app.remote.selected.as_ref().map(|s| s.key), Some(1));
    }
    #[test]
    fn navigating_does_not_mix_drafts_or_stale_replies() {
        let (mut app, _) = App::new();
        let session = |key| {
            Some(Session {
                key,
                ..Default::default()
            })
        };
        app.remote.choose(session(1));
        add(&mut app.remote, "İlk taslak");
        let cursor = app.remote.draft.cursor();
        let seq = app.remote.seq;
        app.remote.choose(session(2));
        add(&mut app.remote, "İkinci taslak");
        let late = Ui::Arrived(
            seq,
            Request::Poll(1, 1, 0),
            data(Reply {
                delta: "eski".into(),
                ..Default::default()
            }),
        );
        let _ = app.update(Msg::Peer(late));
        assert!(app.remote.docs.is_empty());
        assert_eq!(app.remote.draft.text(), "İkinci taslak");
        app.remote.choose(session(1));
        assert_eq!(app.remote.draft.text(), "İlk taslak");
        assert_eq!(app.remote.draft.cursor(), cursor);
        let _ = app.update(Msg::Peer(Ui::Disconnect));
        assert!(app.remote.drafts.is_empty());
        assert!(app.remote.draft.text().is_empty());
    }
    #[test]
    fn streamed_turn_preserves_the_next_draft() {
        let mut r = Remote::default();
        r.choose(Some(Session {
            key: 1,
            ..Default::default()
        }));
        add(&mut r, "Sıradaki");
        let _ = r.receive(
            Request::Send(1, 0, "önceki".into()),
            data(Reply {
                active: true,
                revision: 1,
                ..Default::default()
            }),
        );
        for chunk in ["Türkçe", " metin"] {
            let _ = r.receive(
                Request::Poll(1, 1, r.offset),
                data(Reply {
                    delta: chunk.into(),
                    revision: 1,
                    ..Default::default()
                }),
            );
        }
        assert_eq!(r.docs.len(), 2);
        assert_eq!(r.docs[1].raw, "Türkçe metin");
        assert_eq!(r.draft.text(), "Sıradaki");
    }
    #[test]
    fn an_answer_that_is_read_again_while_it_comes_stands_there_once() {
        let mut r = Remote::default();
        r.choose(Some(Session {
            key: 1,
            ..Default::default()
        }));
        let row = |user, text: &str| huddlemux_core::chat::Message {
            user,
            text: text.into(),
            ..Default::default()
        };
        let _ = r.receive(
            Request::Read(1, String::new()),
            data(Reply {
                messages: vec![
                    row(true, "ilk"),
                    row(false, "Eski yanıt"),
                    row(true, "soru"),
                    row(false, "Bakıyorum."),
                ],
                active: true,
                revision: 1,
                ..Default::default()
            }),
        );
        for chunk in ["Bakıyorum.\n\nBuldum", " onu."] {
            let _ = r.receive(
                Request::Poll(1, 1, r.offset),
                data(Reply {
                    delta: chunk.into(),
                    active: true,
                    revision: 1,
                    ..Default::default()
                }),
            );
        }
        let all: Vec<_> = r.docs.iter().map(|d| d.raw.as_str()).collect();
        assert_eq!(
            all,
            ["ilk", "Eski yanıt", "soru", "Bakıyorum.\n\nBuldum onu."]
        );
    }
    #[test]
    fn host_scope_requires_an_explicit_choice() {
        let r = Remote::default();
        assert!(r.live.selected.is_empty() && r.host.is_none());
        assert!(!format!("{:?}", Ui::Code("secret".into())).contains("secret"));
    }
}
