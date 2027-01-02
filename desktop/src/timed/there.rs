//! Timed messages that the computer of an SSH project sends by itself, so that no window has
//! to be connected to it then.
use super::{
    Act, Form, Window,
    left::{SURE, Sure},
    past::word,
    when::{self, How},
};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    kit::{Look, press_small, switch},
    navigation::tool,
    ssh::list::note_key,
    theme::Ink,
    view::{El, short_name, small},
};
use huddlemux_core::{
    json,
    remote::bridge::keeper::{FEATURE, Order, REVISIONS, Run, STALE_ORDER},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{button, column, row, text_editor::Content},
};
use serde_json::{Value, json};

pub(super) const UPDATE: &str =
    "Zamanlanmış işleri değiştirmek için uzak bilgisayardaki Huddlemux’u güncelle.";
type Listed = Result<(Vec<Order>, Vec<Run>), String>;

/// What the open project over there has, as it was told last.
#[derive(Default)]
pub struct There {
    space: String,
    orders: Vec<Order>,
    runs: Vec<Value>,
}
#[derive(Clone, Debug)]
pub enum To {
    /// The messages and runs of this project.
    Told(String, Listed),
    Saved(String, u64, Listed),
    Change(u64),
    On(u64, u64, bool),
    Drop(u64, u64),
}
impl From<To> for Msg {
    fn from(to: To) -> Self {
        Act::There(to).into()
    }
}
fn put(order: &Order) -> Value {
    json!({
        "id":order.id,"revision":order.revision,"provider":order.provider,"text":order.text,"edits":order.edits,
        "at":order.at,"days":order.days,"once":order.once,"on":order.on
    })
}

fn read(v: Value) -> Listed {
    const BAD: &str = "Zamanlanmış işler okunamadı.";
    let text = v.to_string();
    let v = json::parse(text.as_bytes()).ok_or(BAD)?;
    let (json::Value::Array(orders), json::Value::Array(runs)) = (&v["orders"], &v["runs"]) else {
        return Err(BAD.into());
    };
    let orders = orders
        .iter()
        .map(Order::read)
        .collect::<Option<_>>()
        .ok_or(BAD)?;
    let runs = runs
        .iter()
        .map(Run::read)
        .collect::<Option<_>>()
        .ok_or(BAD)?;
    Ok((orders, runs))
}

impl App {
    fn there_space(&self) -> Option<String> {
        self.far_place().map(|(space, ..)| space)
    }
    /// The computer of the open project can send by itself.
    pub(super) fn sends_there(&self) -> bool {
        let link = self.ssh_link().filter(|l| !l.pipe.closed());
        link.is_some_and(|l| l.knows(FEATURE))
    }
    pub(super) fn versioned_orders(&self) -> bool {
        self.ssh_link().is_some_and(|link| link.knows(REVISIONS))
    }
    pub(super) fn there_ask(&self, ask: Value) -> Task<Msg> {
        self.send_order(ask, None)
    }
    fn send_order(&self, ask: Value, ticket: Option<u64>) -> Task<Msg> {
        let Some(space) = self.there_space().filter(|_| self.sends_there()) else {
            if let Some(ticket) = ticket {
                return Task::done(
                    To::Saved(String::new(), ticket, Err("Bağlantı kapandı.".into())).into(),
                );
            }
            return Task::none();
        };
        let mut ask = ask;
        ask["op"] = json!(FEATURE);
        self.far_ask(self.current().id, ask, move |told| {
            let told = told.and_then(read);
            match ticket {
                Some(ticket) => To::Saved(space.clone(), ticket, told).into(),
                None => To::Told(space.clone(), told).into(),
            }
        })
    }
    pub(super) fn there_look(&self) -> Task<Msg> {
        self.there_ask(json!({"action":"list"}))
    }
    pub(super) fn there_keep(&self, order: &Order, ticket: Option<u64>) -> Task<Msg> {
        self.send_order(json!({"action":"put","order":put(order)}), ticket)
    }
    fn there_order(&self, id: u64) -> Option<&Order> {
        self.there_orders().find(|o| o.id == id)
    }
    /// Those of the open project only.
    pub(super) fn there_orders(&self) -> impl Iterator<Item = &Order> {
        let own = self.there_space().as_ref() == Some(&self.timed.there.space);
        self.timed.there.orders.iter().filter(move |_| own)
    }
    pub(super) fn there_runs(&self) -> impl Iterator<Item = &Value> {
        let own = self.there_space().as_ref() == Some(&self.timed.there.space);
        self.timed.there.runs.iter().filter(move |_| own)
    }
    pub(super) fn there_act(&mut self, to: To) -> Task<Msg> {
        match to {
            To::Saved(space, ticket, result) => {
                let wrong = result.as_ref().err().map(String::as_str);
                if let Some(told) = self.timed_saved(ticket, wrong) {
                    return told;
                }
                return self.there_act(To::Told(space, result));
            }
            To::Told(space, _) if self.there_space().as_ref() != Some(&space) => {}
            To::Told(space, Ok((orders, runs))) => {
                let name = self.far_place().map(|p| p.2).unwrap_or_default();
                let runs = runs.into_iter().map(|run| {
                    let conn = crate::ssh::provider(&run.provider);
                    let key = conn.and_then(|conn| note_key(&space, conn, &run.session));
                    json!({
                        "id":run.id,"title":run.title,"at":run.at,"end":run.end,
                        "state":run.state,"words":run.words,"computer":name,"there":true,
                        "key":key.unwrap_or_default()
                    })
                });
                let runs = runs.collect();
                self.timed.there = There {
                    space,
                    orders,
                    runs,
                }
            }
            To::Told(_, Err(why)) => match &mut self.timed.open {
                Some(Window::List(wrong) | Window::Past(_, wrong)) => *wrong = Some(why),
                _ => return self.toast(crate::toast::Toast::error(why)),
            },
            To::Change(id) => {
                let Some(order) = self.there_order(id).cloned() else {
                    return Task::none();
                };
                let Some((space, dir, name)) = self.far_place() else {
                    return Task::none();
                };
                let conn = crate::ssh::provider(&order.provider);
                let form = Form {
                    first: None,
                    old: Some(id),
                    original: None,
                    remote: Some((order.revision, order.on)),
                    saving: None,
                    dir,
                    far: Some((space, name)),
                    connection: conn.unwrap_or(huddlemux_core::connection::Connection::Codex),
                    text: Content::with_text(&order.text),
                    at: format!("{:02}:{:02}", order.at / 60, order.at % 60),
                    how: How::of(order.days, order.once),
                    days: order.days,
                    there: true,
                    edits: order.edits,
                    wrong: None,
                };
                self.timed.open = Some(form.opens())
            }
            To::On(..) | To::Drop(..) if !self.versioned_orders() => {
                return self.toast(crate::toast::Toast::error(UPDATE));
            }
            To::On(id, revision, on) => {
                let Some(mut order) = self
                    .there_order(id)
                    .cloned()
                    .filter(|o| o.revision == revision)
                else {
                    return self.toast(crate::toast::Toast::error(STALE_ORDER));
                };
                order.on = on;
                return self.there_keep(&order, None);
            }
            To::Drop(id, revision) => {
                if self.there_order(id).is_none_or(|o| o.revision != revision) {
                    return self.toast(crate::toast::Toast::error(STALE_ORDER));
                }
                if !self.timed_sure(Sure::Order(id, revision)) {
                    return Task::none();
                }
                return self.there_ask(json!({"action":"drop","order":id,"revision":revision}));
            }
        }
        Task::none()
    }
    pub(super) fn there_rows(&self, c: Ink) -> Vec<El<'_>> {
        let rows = self.there_orders().map(|o| {
            let who = crate::ssh::provider(&o.provider).map_or("", short_name);
            let about = format!(
                "{} · {who} · uzakta kendisi çalışır{}",
                when::there(o),
                match crate::ssh::provider(&o.provider) {
                    _ if o.edits => "",
                    // Nothing tells what such an agent does without asking.
                    Some(who) if who.profile().is_some() => " · izin istekleri reddedilir",
                    _ => " · yalnızca okur",
                }
            );
            let title = o.text.trim().lines().next().unwrap_or("");
            let words = column![
                crate::fit::own(title.to_owned())
                    .size(13.5)
                    .color(c.fg)
                    .width(Fill),
                small(about, c.muted)
            ];
            let face = button(words.spacing(3))
                .width(Fill)
                .padding([6, 8])
                .style(|theme, status| crate::theme::control(theme, status, false))
                .on_press(To::Change(o.id).into());
            let drop = To::Drop(o.id, o.revision).into();
            let asks = self.timed.sure == Some(Sure::Order(o.id, o.revision));
            row![
                face,
                switch(o.on, To::On(o.id, o.revision, !o.on).into(), c),
                match asks {
                    true => press_small(SURE, Look::Danger, Some(drop)),
                    false => tool("close", "Sil", drop, c),
                }
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        });
        rows.collect()
    }
    /// Who sends it, and what it may do then. Only for a project over SSH.
    pub(super) fn there_choice<'a>(&'a self, f: &'a Form, c: Ink) -> Option<El<'a>> {
        f.far.as_ref()?;
        let line = |words: &'a str, on: bool, msg: Msg| {
            row![
                text(words).size(13.5).color(c.fg).width(Fill),
                switch(on, msg, c)
            ]
            .align_y(Center)
        };
        if !self.sends_there() {
            let words = "Bu iş ancak sen bağlıyken çalışır. Bağlı değilken de çalışması için uzak bilgisayardaki Huddlemux’u güncelle.";
            return f.old.is_none().then(|| small(words, c.muted));
        }
        // One that is kept here stays here.
        let whose = f.old.is_none().then(|| {
            let words = "Ben bağlı değilken de çalışsın";
            line(words, f.there, Act::Where(!f.there).into())
        });
        let edits = f.there.then(|| {
            let words = "Projedeki dosyaları değiştirebilsin";
            line(words, f.edits, Act::Edits(!f.edits).into())
        });
        let about = f.there.then(|| {
            let words = "Uzak bilgisayar açık olmalı; saat onun saatidir. İzin isteklerini yanıtlayacak kimse olmadığı için hepsi reddedilir. Günlük harcama sınırın orada uygulanmaz. O bilgisayar yeniden başlarsa bir kez bağlanman gerekir.";
            small(words, c.muted)
        });
        Some(column![whose, edits, about].spacing(10).into())
    }
}
/// Whether a run is one of the other computer.
pub(super) fn is_there(v: &Value) -> bool {
    v["there"] == true && !word(v, "state").is_empty()
}
