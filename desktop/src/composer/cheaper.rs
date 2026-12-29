//! A cheaper model for light work: while the message is written, a line over the box offers
//! one. Which work is light is told by a few words of the message, nobody is asked for it.
use super::{
    menu::Choice,
    queue::{drawer, small_main, small_press},
};
use crate::{
    app::{App, Msg, Tab, focus},
    extra,
    kit::{setting, switch},
    preferences::Set,
    theme::Ink,
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::{archive::fold, hud::estimate, model::Tokens};
use iced::{Alignment::Center, Length::Fill, Task, widget::row};

/// A message with more letters than this is seldom light.
const SHORT: usize = 500;
/// A chat that is longer would be read again from its beginning by another model, and that
/// costs more than it saves.
const FRESH: u64 = 30_000;
/// It has to cost at most this part of the other.
const PART: f64 = 0.5;
/// What such work begins with, and what makes it heavy again. Without the dots and hooks of
/// the letters, as `plain` writes them.
const LIGHT: [&str; 28] = [
    "acikla",
    "anlat",
    "ne demek",
    "nedir",
    "ne ise yarar",
    "cevir",
    "tercume",
    "ozetle",
    "ozet cikar",
    "listele",
    "yazim hata",
    "imla",
    "yeniden adlandir",
    "adini degistir",
    "commit mesaj",
    "yorum ekle",
    "yorum satir",
    "bicimlendir",
    "sadelestir",
    "basitlestir",
    "explain",
    "translate",
    "summarize",
    "rename",
    "typo",
    "what is",
    "what does",
    "list the",
];
const HEAVY: [&str; 31] = [
    "tasarla",
    "mimari",
    "guvenlik",
    "refactor",
    "yeniden yaz",
    "bastan yaz",
    "hata ayikla",
    "calismiyor",
    "bozul",
    "neden",
    "performans",
    "optimiz",
    "hizlandir",
    "tasi",
    "gelistir",
    "entegre",
    "algoritma",
    "test yaz",
    "butun proje",
    "tum proje",
    "incele",
    "arastir",
    "planla",
    "karsilastir",
    "design",
    "architect",
    "security",
    "debug",
    "migrate",
    "implement",
    "review",
];

#[derive(Clone, Debug)]
pub enum Act {
    /// Goes on with this model in this chat.
    Take(String),
    Leave,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Cheaper(act).into()
    }
}
/// A letter without its dots and hooks, for people often write without them.
fn plain(c: char) -> char {
    match c {
        'ç' => 'c',
        'ğ' => 'g',
        'ı' => 'i',
        'ö' => 'o',
        'ş' => 's',
        'ü' => 'u',
        c => c,
    }
}
fn light(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > SHORT || text.contains("```") {
        return false;
    }
    let text: String = fold(text).chars().map(plain).collect();
    // A word can go on, but it has to begin so: "tasi" is not in "hatasi".
    let begins = |word: &&str| {
        text.match_indices(*word).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            before.is_none_or(|c| !c.is_alphanumeric())
        })
    };
    LIGHT.iter().any(begins) && !HEAVY.iter().any(begins)
}
/// What a common message costs with this model.
fn price(id: &str) -> Option<f64> {
    let id = match id {
        "opus" => "claude-opus-5-6",
        "sonnet" => "claude-sonnet-5-6",
        "haiku" => "claude-haiku-5-5",
        "fable" => "claude-fable-5-2",
        id => id,
    };
    let common = Tokens {
        input: 50_000,
        output: 3_000,
        read: 40_000,
        write: 0,
        total: 53_000,
        hour: 0,
    };
    estimate(id, common)
}
/// The cheapest of them, and how many times cheaper it is.
fn cheapest<'a>(now: &str, all: impl Iterator<Item = &'a str>) -> Option<(&'a str, u32)> {
    let now = price(now)?;
    let all = all.filter_map(|id| Some((id, price(id)?)));
    let (id, cost) = all.min_by(|a, b| a.1.total_cmp(&b.1))?;
    (cost <= now * PART).then(|| (id, (now / cost).round() as u32))
}
fn id(row: &Choice) -> Option<&str> {
    match &row.msg {
        Msg::Pick(_, id) if !row.off => Some(id),
        _ => None,
    }
}

impl App {
    fn cheaper(&self) -> Option<(String, u32)> {
        let t = self.current();
        let fresh = t.docs.is_empty() || t.state.context.is_some_and(|n| n < FRESH);
        let quiet = t.busy || t.waiting() || self.extra.dear.contains(&t.id);
        if !self.prefs.cheaper || quiet || !fresh || !light(&t.draft.text()) {
            return None;
        }
        let now = self.runs_with(t)?;
        let rows = match t.ssh.is_some() {
            true => self.ssh_models(),
            false => self.models(&t.next_chat()),
        };
        let (id, times) = cheapest(&now, rows.iter().filter_map(id))?;
        Some((id.to_owned(), times))
    }
    /// The model of the next message, also when nobody chose one here.
    fn runs_with(&self, t: &Tab) -> Option<String> {
        let own = t.model_id().map(str::to_owned);
        own.or_else(|| {
            t.ssh
                .is_none()
                .then(|| self.library.catalog.current(&t.chat).id)
        })
    }
    pub(crate) fn cheaper_act(&mut self, act: Act) -> Task<Msg> {
        let id = self.current().id;
        self.extra.dear.insert(id);
        let Act::Take(model) = act else {
            return focus();
        };
        let old = self.current().chat.model.clone();
        let old = old.unwrap_or_else(|| "auto".into());
        let name = crate::titles::model(&model);
        let pick = match self.current().ssh.is_some() {
            true => self.ssh_pick("model".into(), model),
            // The next new chat still begins with what the user is used to.
            false => {
                let catalog = self.library.catalog.clone();
                self.tab().pick("model", &model, &catalog);
                focus()
            }
        };
        let back = Msg::Pick("model".into(), old);
        let toast = Toast::new(format!("Bu sohbet {name} ile sürüyor.")).action("Geri al", back);
        Task::batch([pick, self.toast(toast)])
    }
    pub(super) fn cheaper_line(&self, c: Ink) -> Option<El<'_>> {
        let (id, times) = self.cheaper()?;
        let words = format!(
            "Bu iş için {} yeter, yaklaşık {times} kat ucuz.",
            crate::titles::model(&id)
        );
        let line = row![
            glyph("info", c.muted, 14.),
            crate::fit::fit(words).size(13.).color(c.fg).width(Fill),
            small("Yalnızca bu sohbet", c.muted),
            small_main("Kullan", Act::Take(id).into()),
            small_press("Kalsın", Act::Leave.into())
        ];
        Some(drawer(line.spacing(8).align_y(Center).padding([3, 6]), c))
    }
    pub(crate) fn cheaper_setting(&self, c: Ink) -> El<'_> {
        let on = self.prefs.cheaper;
        setting(
            "Hafif işte daha ucuz model öner",
            "Çeviri, özet, açıklama gibi işlerde mesaj kutusunun üstünde bir satır çıkar. Kendiliğinden bir şey değişmez.",
            switch(on, Set::Cheaper(!on).into(), c),
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Window;
    use iced::widget::text_editor::Content;

    #[test]
    fn light_work_is_told_from_heavy_work() {
        for text in [
            "Bu fonksiyonu açıkla",
            "README’yi İngilizceye çevir",
            "yazım hatası var, düzelt",
        ] {
            assert!(light(text), "{text}")
        }
        for text in [
            "",
            "Mimarisini açıkla ve yeniden tasarla",
            "Giriş çalışmıyor, nedenini açıkla",
            "Ödeme sayfasını ekle",
            "Hatayı düzelt",
        ] {
            assert!(!light(text), "{text}")
        }
        assert!(!light(&"açıkla ".repeat(200)))
    }
    #[test]
    fn only_a_much_cheaper_model_is_offered() {
        let all = ["opus", "sonnet", "haiku", "unknown"];
        let (id, times) = cheapest("claude-fable-5-2", all.into_iter()).unwrap();
        assert!(id == "haiku" && times > 10);
        assert!(cheapest("haiku", all.into_iter()).is_none());
        assert!(cheapest("unknown", all.into_iter()).is_none());
    }
    #[test]
    fn the_line_changes_the_model_of_this_chat_here_and_over_ssh() {
        for far in [false, true] {
            let mut a = App::new().0;
            if far {
                a.ssh_saved();
                a.far("Ofis", std::env::temp_dir());
                let space = a.current().ssh.as_ref().unwrap().space.clone();
                let link = a.ssh.links.get_mut(&space).unwrap();
                link.providers = serde_json::json!([{"bin":"claude","installed":true,
                    "models":[{"name":"opus","levels":""},{"name":"haiku","levels":""}]}])
            }
            a.tab().chat.connection = huddlemux_core::connection::Connection::Claude;
            a.tab().chat.model = Some("opus".into());
            let usual = a.prefs.usual.clone();
            a.tab().draft = Content::with_text("Bu dosyayı açıkla");
            let sees = |a: &App| {
                Window::new()
                    .texts(a)
                    .iter()
                    .any(|t| t.contains("kat ucuz"))
            };
            assert!(sees(&a), "far: {far}");
            let _ = a.update(Act::Take("haiku".into()).into());
            assert_eq!(a.current().chat.model.as_deref(), Some("haiku"));
            assert!(a.prefs.usual == usual && !sees(&a));
            a.extra.dear.clear();
            let _ = a.update(Msg::Pick("model".into(), "opus".into()));
            assert!(sees(&a));
            let _ = a.update(Act::Leave.into());
            assert!(!sees(&a));
            a.extra.dear.clear();
            a.prefs.cheaper = false;
            assert!(!sees(&a))
        }
    }
}
