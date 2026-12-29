//! How much of the chat the assistant keeps in mind, and what goes into the message besides its words: messages of the chat, a piece of code, a page
//! of the web, a file of another project.
use super::prelude::*;
use crate::suite::{
    context::{Action, PAGE, messages, size as picked},
    hub::Place,
    intel_ui::IntelAct,
    pro_ui::SymbolStatus,
    xray::estimate,
};
use huddlemux_core::symbols::SymbolHit;
use iced::widget::column;

const CODE: u8 = 0;
const WEB: u8 = 1;
const CHAT: u8 = 2;
const OTHER: u8 = 3;
/// Where `/context` opens.
pub(in crate::suite) const SIZE: u8 = 4;

impl App {
    pub(in crate::suite) fn context_page(&self, c: Ink) -> Page<'_> {
        let now = self.extra.suite.pro.ctx_tab;
        let tab = |title, n| (title, now == n, Act::CtxTab(n).into());
        let tabs = segmented(
            [
                tab("Boyut", SIZE),
                tab("Bu sohbet", CHAT),
                tab("Koddan", CODE),
                tab("Web sayfası", WEB),
                tab("Başka proje", OTHER),
            ],
            c,
        );
        let page = match now {
            CODE => self.code_page(c),
            WEB => self.web_page(c),
            OTHER => self.other_page(c),
            SIZE => Page::new(column![self.size_part(c)]),
            _ => self.chat_page(c),
        };
        page.top(tabs)
    }

    fn chat_page(&self, c: Ink) -> Page<'_> {
        let t = self.current();
        let id = t.id;
        let event = move |a| Act::Context(id, a).into();
        let shown = PAGE + t.context_pick.more;
        let mut all: Vec<_> = messages(t).rev().take(shown + 1).collect();
        let more = all.len() > shown;
        all.truncate(shown);
        if all.is_empty() {
            let words = "Bu sohbette henüz seçilecek mesaj yok.";
            return Page::new(column![nothing("chat", words, None, c)]);
        }
        let list = all.into_iter().map(|doc| {
            let on = t.context_pick.keys.contains(&doc.key);
            let who = if doc.user { "Sen" } else { "Asistan" };
            let long = estimate(doc.raw.len());
            let note = format!("{} · {}", crate::lang::say(who), crate::lang::say(&long));
            let first = crate::view::cut(&doc.raw, 110).replace('\n', " ");
            let toggle = switch(on, event(Action::Toggle(doc.key)), c);
            Item::own(first).own_note(note, c).end(toggle).view(c)
        });
        let more =
            more.then(|| press_small("Daha eski mesajlar", Look::Plain, Some(event(Action::More))));
        let (count, bytes) = picked(t);
        let fits = self.context_excerpt().is_some();
        let words = match count {
            0 => "Seçtiğin mesajlar alıntı olarak yazdığın mesaja eklenir. Sohbetin kendisi değişmez.".to_owned(),
            n => format!("{n} mesaj seçildi, {}", estimate(bytes)),
        };
        let wrong = (count > 0 && !fits).then(|| {
            told(
                "info",
                c.gold,
                "Seçtiklerin tek mesaja sığmıyor. Birkaçını çıkar.",
                None,
                c,
            )
        });
        let list = part("Mesajlar", None, list, c);
        let file = Some(Act::Go(Place::Files).into());
        let add = (fits && !t.waiting()).then(|| event(Action::Apply));
        Page::new(column![hint(words, c), wrong, list, more])
            .action(press("Dosya seç", Look::Raised, file))
            .action(press("Mesaja ekle", Look::Primary, add))
    }
    fn code_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pro;
        let key = self.panel_key(&self.extra.suite.sym_request);
        let search = field("İşlev veya sınıf adı", &p.sym_query)
            .on_input(|s| Act::SymQuery(s).into())
            .on_submit(Act::SymSearch.into());
        let search = crate::kit::searching(search, c);
        let hits = p.sym_hits.iter().take(if key.is_some() { 25 } else { 0 });
        let hits: Vec<_> = hits.map(|hit| found(hit, key.unwrap_or(0), c)).collect();
        let list = match (&p.sym_status, hits.is_empty()) {
            (SymbolStatus::Failed(why), _) => {
                let again = press_small("Yeniden dene", Look::Outline, Some(Act::SymSearch.into()));
                trouble(why.clone(), Some(again), c)
            }
            (SymbolStatus::Searching, _) => waits("Kodda aranıyor…", c),
            (_, false) => part("Bulunanlar", None, hits, c),
            (SymbolStatus::Idle, true) => {
                let words = "Bir işlevin veya sınıfın adını yaz ve Enter’a bas. Dosyanın tamamı yerine yalnızca o bölüm mesaja eklenir.";
                nothing("search", words, None, c)
            }
            (_, true) => nothing(
                "search",
                "Bu adla bir işlev veya sınıf bulunamadı.",
                None,
                c,
            ),
        };
        let cut = matches!(p.sym_status, SymbolStatus::Part)
            .then(|| hint("Proje çok büyük, bir kısmı aranamadı. Adı daha tam yaz.", c));
        let find = press("Ara", Look::Primary, Some(Act::SymSearch.into()));
        Page::new(column![search, list, cut]).action(find)
    }

    fn web_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pro;
        let url = field("https://…", &p.web_url)
            .on_input(|s| Act::WebUrl(s).into())
            .on_submit(Act::WebFetch.into());
        let url = form([Some(labelled("Sayfanın adresi", url, None, c))], c);
        let seen = !p.web_preview.is_empty() && !p.web_busy;
        let answer = if p.web_busy {
            waits("Sayfa okunuyor…", c)
        } else if !p.wrong.is_empty() {
            trouble(p.wrong.clone(), None, c)
        } else if seen {
            let words = crate::view::cut(&p.web_preview, 6000);
            output(words, self.tool_height() * 0.62, c)
        } else {
            let words = "Bir belge sayfasının adresini yaz. Menüler ve reklamlar atılır, yalnızca metni mesaja eklenir.";
            nothing("globe", words, None, c)
        };
        let ready = !p.web_busy && !p.web_url.trim().is_empty();
        let look = if seen { Look::Raised } else { Look::Primary };
        let add = || press("Mesaja ekle", Look::Primary, Some(Act::WebInject.into()));
        Page::new(column![url, answer])
            .action(press(
                "Sayfayı getir",
                look,
                ready.then(|| Act::WebFetch.into()),
            ))
            .maybe(seen.then(add))
    }

    /// A file or a folder outside of this project, which is only read.
    fn other_page(&self, c: Ink) -> Page<'_> {
        let st = &self.extra.suite.intel;
        let msg = |act| Msg::from(Act::Intel(act));
        let path = field("Örnek: /home/ada/diğer-proje/src/app.ts", &st.graft_path)
            .on_input(move |s| msg(IntelAct::GraftPath(s)))
            .on_submit(msg(IntelAct::GraftRead));
        let title = match self.is_far() {
            true => "Uzak bilgisayardaki dosya veya klasör",
            false => "Bu bilgisayardaki dosya veya klasör",
        };
        let path = form([Some(labelled(title, path, None, c))], c);
        let seen = !st.graft_preview.is_empty();
        let answer = if !st.wrong.is_empty() {
            trouble(st.wrong.clone(), None, c)
        } else if st.asked > 0 {
            waits("Dosya okunuyor…", c)
        } else if seen {
            output(st.graft_preview.clone(), self.tool_height() * 0.62, c)
        } else {
            let words = "Başka bir projedeki dosyayı örnek olarak gösterebilirsin. Dosyanın başı, klasörün içindekilerin listesi eklenir.";
            nothing("folder", words, None, c)
        };
        let read = (!st.graft_path.trim().is_empty()).then(|| msg(IntelAct::GraftRead));
        let look = if seen { Look::Raised } else { Look::Primary };
        let add = || {
            press(
                "Mesaja ekle",
                Look::Primary,
                Some(msg(IntelAct::GraftInsert)),
            )
        };
        Page::new(column![path, answer])
            .action(press("Oku", look, read))
            .maybe(seen.then(add))
    }
}

fn found<'a>(hit: &SymbolHit, key: u64, c: Ink) -> El<'a> {
    let add = Act::SymInject(key, hit.path.clone(), hit.line).into();
    Item::code(crate::view::cut(&hit.signature, 110))
        .own_note(format!("{}:{}", hit.path, hit.line), c)
        .act(press_small("Mesaja ekle", Look::Outline, Some(add)))
        .view(c)
}
