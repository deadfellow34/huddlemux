//! The same for a chat on another computer: its Ortak copies the session there. An older
//! one is not asked, and quotes go along instead.
use super::{Act, Point};
use crate::{
    app::{App, Msg, Tab, blocking},
    remote::Channel,
    worker::Output,
};
use huddlemux_core::{fork::Fork, remote::bridge::branch::FEATURE, stream::Event};
use iced::Task;
use serde_json::{Value, json};

const OLDER: &str = "Uzak bilgisayardaki Huddlemux bir sohbeti ortasından ayıramıyor. Orada Huddlemux’u güncelle ya da eski sohbette aynı mesajdan yeniden başla, o zaman alıntılar gider. Taslağın duruyor.";

impl Tab {
    /// The request for a new chat says where it begins.
    pub(crate) fn names_origin(&self, new: &mut Value) {
        if let Some(from) = &self.chat.fork {
            (new["from"], new["at"]) = (json!(from.id), json!(from.at))
        }
    }
    /// Where the turn over there can be cut.
    pub(crate) fn marked_there(&mut self, v: &Value) {
        if v["cut"] == true {
            self.apply_output(Output::Notice(Event::Mark(None)))
        }
        let id = self.chat.id.as_deref().unwrap_or_default();
        if let Some(mark) = v["mark"].as_str().and_then(|at| Fork::new(id, Some(at))) {
            self.apply_output(Output::Notice(Event::Mark(Some(mark))))
        }
    }
}
impl App {
    fn copies_there(&self) -> bool {
        self.ssh_link().is_some_and(|l| l.write && l.knows(FEATURE))
    }
    /// Why the first message of a copy cannot go to the other computer. One that does not
    /// know what a copy is would begin an empty chat.
    pub(crate) fn no_copy_there(&self) -> Option<&'static str> {
        let chat = &self.current().chat;
        let copy = chat.fork.is_some() && chat.id.is_none();
        let known = self.ssh_link().is_none_or(|l| l.knows(FEATURE));
        (copy && !known).then_some(OLDER)
    }
    /// None when it need not be asked.
    pub(super) fn ask_there(&self, point: Point, from: &Fork) -> Option<Task<Msg>> {
        let link = self.ssh_link().filter(|_| self.copies_there())?;
        let pipe = link.pipe.clone();
        let bin = self.current().chat.connection.provider().bin();
        let ask = json!({
            "op": FEATURE, "project": link.root, "provider": bin, "from": from.id, "at": from.at
        });
        let can = move || pipe.exchange(ask).is_ok_and(|(_, v)| v["can"] == true);
        Some(blocking(can, move |can| Act::Checked(point, can).into()))
    }
}
