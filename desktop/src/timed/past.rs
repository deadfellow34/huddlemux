//! What became of the timed messages: when each went out, how it ended, the answer and its chat.
use super::{
    Act, Timed, Window,
    left::{SURE, Sure},
    there::is_there,
};
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    jobs::Of,
    kit::{Look, lamp, notice, press, press_small},
    navigation::tool,
    stored,
    theme::Ink,
    toast::Toast,
    view::{El, cut, glyph, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Task,
    widget::{Column, button, column, row},
};
use serde_json::{Value, json};

const FILE: &str = "desktop-timed-past";
const KEPT: usize = 200;
/// So much of an answer is kept, in letters.
const TOLD: usize = 2000;

#[derive(Default)]
pub struct Past {
    pub(super) all: Vec<Value>,
}
/// How the message of a list ended.
#[derive(Clone, Debug, PartialEq)]
pub struct End {
    pub state: &'static str,
    pub words: String,
}
pub(super) fn word<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name].as_str().unwrap_or("")
}
fn number(v: &Value) -> u64 {
    v["id"].as_u64().unwrap_or(0)
}

impl App {
    pub(super) fn past_edit(
        &self,
        change: impl FnOnce(&mut Vec<Value>) + Send + 'static,
    ) -> Task<Msg> {
        let change = move |all: &mut Vec<Value>| {
            change(all);
            let old = all.len().saturating_sub(KEPT);
            all.drain(..old);
            Vec::new()
        };
        self.past_edit_then(change, |read| Act::PastRead(read).into())
    }
    pub(super) fn past_edit_then(
        &self,
        change: impl FnOnce(&mut Vec<Value>) -> Vec<Value> + Send + 'static,
        done: impl Fn(Result<stored::Both, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        stored::edit(FILE, &self.timed.past.all, change, done)
    }
    /// One went out, or could not. `tab` is its chat.
    pub(super) fn past_adds(&mut self, order: &Timed, begun: Result<u64, String>) -> Task<Msg> {
        let id = stored::number(&self.timed.past.all);
        let (space, computer) = order.far.clone().unwrap_or_default();
        let now = time::now();
        let mut new = json!({
            "id":id,"title":cut(order.text.trim(), 200),"dir":order.dir,"space":space,
            "computer":computer,"key":"","at":now,"end":0,"state":"runs","words":""
        });
        match begun {
            Ok(tab) => self.job(Of::Timed, id, tab),
            Err(why) => {
                (new["state"], new["end"], new["words"]) = (json!("failed"), json!(now), json!(why))
            }
        }
        self.past_edit(move |all| all.push(new))
    }
    pub(crate) fn past_change(
        &self,
        id: u64,
        change: impl FnOnce(&mut Value) + Send + 'static,
    ) -> Task<Msg> {
        self.past_edit(move |all| {
            if let Some(v) = all.iter_mut().find(|v| number(v) == id) {
                change(v)
            }
        })
    }
    pub(crate) fn past_ends(&self, id: u64, end: End) -> Task<Msg> {
        let now = time::now();
        self.past_change(id, move |v| {
            v["state"] = json!(end.state);
            v["words"] = json!(cut(end.words.trim(), TOLD));
            v["end"] = json!(now)
        })
    }
    pub(super) fn past_go(&mut self, id: u64) -> Task<Msg> {
        let Some(v) = self.past_rows().find(|v| number(v) == id) else {
            return Task::none();
        };
        let words = match word(v, "computer") {
            "" => "Bu işin sohbeti listede yok.".to_owned(),
            name => format!("Sohbet listede yok. Önce {name} bilgisayarına bağlan."),
        };
        match self.opens_key(word(v, "key")) {
            Some(open) => {
                self.timed.open = None;
                self.update(open)
            }
            None => self.toast(Toast::error(words)),
        }
    }
    pub(super) fn past_rows(&self) -> impl Iterator<Item = &Value> {
        self.timed.past.all.iter().chain(self.there_runs())
    }
    fn past_state(&self, v: &Value, c: Ink) -> (&'static str, Color) {
        match word(v, "state") {
            "done" => ("Bitti", c.success),
            "failed" => ("Olmadı", c.red),
            "stopped" => ("Durduruldu", c.gold),
            // The window that followed it was closed, or it is another one.
            _ if is_there(v) => ("Sürüyor", c.gold),
            _ if !self.follows(Of::Timed, number(v)) => ("Sonucu sohbetinde", c.muted),
            _ => ("Sürüyor", c.gold),
        }
    }
    fn past_row<'a>(&'a self, v: &'a Value, open: bool, c: Ink) -> El<'a> {
        let id = number(v);
        let (state, tone) = self.past_state(v, c);
        let at = v["at"].as_i64().unwrap_or(0);
        let took = v["end"].as_i64().unwrap_or(0) - at;
        let took = (took > 0).then(|| format!(" · {} sürdü", time::duration(took)));
        let there = match word(v, "computer") {
            "" => String::new(),
            name => format!(" · {name}"),
        };
        let about = format!(
            "{state} · {} {}{}{there}",
            time::calendar(at),
            time::clock(at),
            took.unwrap_or_default()
        );
        let title = word(v, "title").lines().next().unwrap_or("");
        let words = column![
            crate::fit::own(title.to_owned())
                .size(13.5)
                .color(c.fg)
                .width(Fill),
            small(about, c.muted)
        ];
        let face = row![lamp(tone), words.spacing(3)]
            .spacing(10)
            .align_y(Center);
        let face = button(face)
            .width(Fill)
            .padding([6, 8])
            .style(move |theme, status| crate::theme::control(theme, status, open))
            .on_press(Act::Show(id).into());
        let more = open.then(|| {
            let words = match word(v, "words") {
                "" => crate::lang::say("Yanıt burada kayıtlı değil."),
                words => words.into(),
            };
            let chat = (!word(v, "key").is_empty())
                .then(|| press_small("Sohbeti aç", Look::Outline, Some(Act::PastGo(id).into())));
            column![
                crate::lang::own(words)
                    .size(13)
                    .line_height(1.5)
                    .color(c.fg),
                chat
            ]
            .spacing(8)
            .padding([4, 26])
        });
        column![face, more].spacing(4).into()
    }
    pub(super) fn past_page(&self, open: Option<u64>, wrong: Option<&str>, c: Ink) -> El<'_> {
        let mut all: Vec<_> = self.past_rows().collect();
        all.sort_by_key(|v| std::cmp::Reverse(v["at"].as_i64()));
        let none = all.is_empty().then(|| {
            let words = "Henüz çalışan bir iş olmadı. Çalışanlar sonuçlarıyla burada durur.";
            small(words, c.muted)
        });
        let clear = (!all.is_empty()).then(|| Act::Clear.into());
        let clear = match self.timed.sure {
            Some(Sure::Past) => press(SURE, Look::Danger, clear),
            _ => press("Geçmişi temizle", Look::Outline, clear),
        };
        let rows = all
            .into_iter()
            .map(|v| self.past_row(v, open == Some(number(v)), c));
        self.dialog(
            Dialog {
                sign: glyph("clock", c.fg, 18.),
                title: "Çalışan işlerin geçmişi".into(),
                body: column![
                    none,
                    wrong.map(|why| notice("warn", c.gold, why, c)),
                    Column::with_children(rows).spacing(4)
                ],
                bar: row![
                    tool("back", "İşler", Act::Back.into(), c),
                    clear,
                    press("Kapat", Look::Outline, Some(Act::Leave.into()))
                ],
                width: 620.,
                leave: Act::Leave.into(),
            },
            c,
        )
    }
    pub(super) fn past_open(&mut self) -> Task<Msg> {
        self.timed.open = Some(Window::Past(None, None));
        Task::batch([self.there_look(), self.past_edit(|_| ())])
    }
}
