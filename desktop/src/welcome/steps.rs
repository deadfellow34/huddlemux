//! The steps of the welcome page, in their order. One more is one more entry here: its
//! question, what it draws, and what the last page says about it.
use super::{begin, chats, daily, end, helpers, look};
use crate::{
    app::{App, Msg},
    theme::Ink,
    view::El,
};
use iced::Task;

pub(super) struct Step {
    /// In the settings file, so it never changes.
    pub key: &'static str,
    /// In the row of steps and on the last page.
    pub name: &'static str,
    pub title: &'static str,
    pub words: &'static str,
    pub view: for<'a> fn(&'a App, Ink) -> El<'a>,
    /// What counts now, in a few words.
    pub said: fn(&App) -> String,
    /// What the step has to ask for when it comes into view.
    pub enter: fn(&mut App) -> Task<Msg>,
}
fn nothing(_: &mut App) -> Task<Msg> {
    Task::none()
}
pub(super) const STEPS: &[Step] = &[
    Step {
        key: "look",
        name: "Görünüm",
        title: "Huddlemux’a hoş geldin",
        words: "Birkaç soruyla kendine göre ayarla. Seçtiğin her şey hemen uygulanır ve sonra değiştirilebilir.",
        view: look::view,
        said: look::said,
        enter: nothing,
    },
    Step {
        key: "assistants",
        name: "Asistanlar",
        title: "Hangi asistanlarla çalışacaksın?",
        words: "Huddlemux bilgisayarındaki programlarla çalışır. Hesabın ve ödemen programın kendisinde kalır.",
        view: helpers::view,
        said: helpers::said,
        enter: helpers::enter,
    },
    Step {
        key: "model",
        name: "Model",
        title: "Yeni sohbetler neyle başlasın?",
        words: "Asistan, model ve çaba düzeyi. Her sohbette mesaj kutusunun altından değiştirebilirsin.",
        view: begin::view_model,
        said: begin::said_model,
        enter: nothing,
    },
    Step {
        key: "mode",
        name: "Yetki",
        title: "Asistan sana sormadan ne yapabilsin?",
        words: "Yeni sohbetler bu yetkiyle başlar, SSH ile açtıkların da. Açık sohbetler değişmez.",
        view: begin::view_mode,
        said: begin::said_mode,
        enter: nothing,
    },
    Step {
        key: "agents",
        name: "Alt ajanlar",
        title: "Aynı anda kaç alt ajan çalışsın?",
        words: "Asistan büyük işleri alt ajanlara böler. İş hızlanır, ama her biri ayrı bellek ve kota kullanır.",
        view: helpers::view_agents,
        said: helpers::said_agents,
        enter: nothing,
    },
    Step {
        key: "chats",
        name: "Eski sohbetler",
        title: "Eski sohbetler ne kadar kalsın?",
        words: "Claude Code 30 gün dokunulmayan sohbetleri kendiliğinden siler. Bunu burada değiştirebilirsin.",
        view: chats::view,
        said: chats::said,
        enter: chats::enter,
    },
    Step {
        key: "daily",
        name: "Alışkanlıklar",
        title: "Günlük kullanım",
        words: "Bildirimler, bellek ve küçük alışkanlıklar.",
        view: daily::view,
        said: daily::said,
        enter: nothing,
    },
    Step {
        key: "end",
        name: "Bitti",
        title: "Her şey hazır",
        words: "Seçtiklerinin hepsi Ayarlar’da durur: Genel, Görünüm, Sohbet ve Eski sohbetler.",
        view: end::view,
        said: |_| String::new(),
        enter: nothing,
    },
];
/// The place of a step that the settings name. One that is not known any more is the first.
pub(super) fn at(key: &str) -> usize {
    STEPS.iter().position(|step| step.key == key).unwrap_or(0)
}
