//! What the browser says, and what that means for the window.
use super::{Blocked, Card, Hand, Live, News, WISH, Why, address::Address};
use crate::{
    app::{App, Msg},
    toast::Toast,
};
use iced::{Task, widget::image::Handle};
use std::time::Instant;

impl Blocked {
    pub fn words(self) -> &'static str {
        match self {
            Self::Window => "Sayfa yeni pencere açmak istedi, engellendi.",
            Self::Download => {
                "Sayfa dosya indirmek istedi, engellendi. Tarayıcıda açıp indirebilirsin."
            }
            Self::Program => "Sayfa başka bir program açmak istedi, engellendi.",
            Self::Files => "Dosya seçme önizlemede çalışmıyor. Bunun için sayfayı tarayıcıda aç.",
        }
    }
}
/// Why a page did not come: what is said, and what can be done.
pub(super) fn trouble(word: &str, place: &str) -> (String, &'static str) {
    let has = |part: &str| word.contains(part);
    match () {
        _ if has("CONNECTION_REFUSED") => (
            format!("{place} yanıt vermiyor"),
            "Sunucu çalışmıyor olabilir. Çalıştırıp yeniden dene.",
        ),
        _ if has("CONNECTION_RESET") || has("EMPTY_RESPONSE") || has("CONNECTION_CLOSED") => (
            format!("{place} bağlantıyı kapattı"),
            "Sunucunun çıktısına bak, sonra yeniden dene.",
        ),
        _ if has("SSL") || has("INVALID_RESPONSE") || has("INVALID_HTTP") => (
            format!("{place} beklenen yanıtı vermedi"),
            "Adresin başındaki http veya https yanlış olabilir.",
        ),
        _ if has("CERT") => (
            format!("{place} için sertifika güvenilir değil"),
            "Güveniyorsan sayfayı tarayıcıda aç.",
        ),
        _ if has("NAME_NOT_RESOLVED") => (
            format!("{place} bulunamadı"),
            "Adresi ve internet bağlantını kontrol et.",
        ),
        _ if has("INTERNET_DISCONNECTED") => (
            "İnternet bağlantısı yok".into(),
            "Bu bilgisayardaki sayfalar yine açılır.",
        ),
        _ if has("TIMED_OUT") => (
            format!("{place} zamanında yanıt vermedi"),
            "Sunucu meşgul olabilir. Biraz sonra yeniden dene.",
        ),
        _ if has("UNSAFE_PORT") => (
            "Tarayıcı bu porta izin vermiyor".into(),
            "Sunucuyu başka bir portta çalıştır.",
        ),
        _ => ("Sayfa açılamadı".into(), "Yeniden dene veya tarayıcıda aç."),
    }
}
impl App {
    pub(super) fn preview_heard(&mut self, news: News) -> Task<Msg> {
        let p = &mut self.extra.preview;
        match news {
            News::Picture => {
                let new = p.engine.as_ref().and_then(super::Engine::picture);
                // A page of the chat before this one may still be on its way.
                if !p.live.url.is_empty() {
                    p.picture = new.or(p.picture.take())
                }
            }
            News::Place { url, back, forward } => {
                (p.live.back, p.live.forward) = (back, forward);
                if let Ok(address) = Address::read(&url)
                    && !p.live.url.is_empty()
                {
                    if !p.writes {
                        p.typed = address.short().into()
                    }
                    if let Some(chat) = p.chat {
                        p.pages.insert(chat, url.clone());
                    }
                    p.live.url = url
                }
            }
            News::Loads(on) => p.live.loads = on,
            News::Fresh => {
                let old = std::mem::take(&mut p.live);
                p.live = Live {
                    url: old.url,
                    back: old.back,
                    forward: old.forward,
                    loads: old.loads,
                    blocked: old.blocked,
                    ..Live::default()
                };
                if matches!(p.card, Some(Card::Faults)) {
                    p.card = None
                }
            }
            News::Failed(word) => {
                p.live.loads = false;
                p.live.failed = Some(word)
            }
            News::Leaves(url) => {
                let new = Address::read(&url).ok();
                if p.live.leaves != new {
                    (p.live.leaves, p.live.asked) = (new, Some(Instant::now()))
                }
            }
            News::Blocked(what) => p.live.blocked = Some(what),
            News::Faults(new) => p.live.faults.join(new),
            News::Asks(choice, words) => p.live.asks = Some((choice, words)),
            News::Asked => p.live.asks = None,
            News::Hand(hand) => p.live.hand = hand,
            News::Over(over) => p.live.over = over.filter(|_| p.picks),
            News::Taken(own, picture) => {
                (p.picks, p.live.over) = (false, None);
                let picture = picture.map(|picture| {
                    let (w, h) = picture.dimensions();
                    let seen = Handle::from_rgba(w, h, picture.as_raw().clone());
                    (picture, seen)
                });
                p.card = Some(Card::Element {
                    own: *own,
                    picture,
                    wish: String::new(),
                });
                return crate::layer::take(WISH);
            }
            News::Shot(picture) => return self.preview_shot(picture),
            News::Copied(words) => return iced::clipboard::write(words),
            News::Crashed => {
                (p.live.crashed, p.live.loads, p.picks) = (true, false, false);
                p.live.hand = Hand::Arrow
            }
            News::Ended(why) => {
                p.engine = None;
                p.ended = Some(why);
                (p.live.loads, p.picks, p.live.asks) = (false, false, None);
                if why != Why::Rested {
                    p.picture = None
                }
            }
        }
        Task::none()
    }
    fn preview_shot(&mut self, picture: Option<std::sync::Arc<image::RgbaImage>>) -> Task<Msg> {
        let why = self.no_adding().map(|why| format!("{why}."));
        if let Some(why) = why.or_else(|| self.no_pictures()) {
            return self.toast(Toast::error(why));
        }
        let chat = self.current().id;
        match picture {
            Some(picture) => self.preview_keeps(chat, Some(picture)),
            None => self.toast(Toast::error("Ekran görüntüsü alınamadı. Yeniden dene.")),
        }
    }
}
