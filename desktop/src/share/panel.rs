//! What the user does on the page that shares this computer.
use super::*;
use crate::{
    app::{Msg, blocking},
    remote::Ui,
    toast::Toast,
};
use huddlemux_core::remote::{Host, Plan, prepare};
use iced::Task;
#[derive(Default)]
pub struct Sharing {
    pub selected: Vec<u64>,
    pub hub: Option<Arc<Hub>>,
    pub(super) plan: Option<Plan>,
    /// What is being waited for.
    pub(super) working: Option<&'static str>,
    pub(super) login: String,
    pub(super) review: Option<u64>,
    /// The device whose rights are in view.
    pub(super) device: Option<String>,
    /// The chats are being chosen anew while the devices stay.
    pub(super) changing: bool,
    /// Why it ended without the user.
    ended: Option<&'static str>,
    /// The requests that were in view or told already.
    seen: Vec<String>,
    /// Takes the place of a real share in tests and pictures.
    #[cfg(any(test, feature = "visual-test"))]
    pub(super) sample: Option<super::samples::Sample>,
}
impl Sharing {
    /// The account and the address that were checked, before the start.
    pub(super) fn offer(&self) -> Option<(&str, &str)> {
        #[cfg(any(test, feature = "visual-test"))]
        if let Some(sample) = &self.sample {
            return (!sample.open).then_some((sample.login, sample.url));
        }
        let plan = self.plan.as_ref()?;
        Some((&plan.login, &plan.url))
    }
    /// The chats to share are being chosen.
    pub(crate) fn chooses(&self) -> bool {
        self.working.is_some() || self.offer().is_some()
    }
    /// The requests that wait for a yes.
    pub(super) fn asks(&self) -> Vec<String> {
        let Some(hub) = &self.hub else {
            return Vec::new();
        };
        let s = hub.0.lock().unwrap();
        s.waiting().map(|p| p.id.clone()).collect()
    }
    /// How many devices are in.
    pub(crate) fn devices(&self) -> usize {
        let hub = self.hub.as_ref();
        hub.map_or(0, |hub| hub.0.lock().unwrap().devices.len())
    }
    /// Somebody waits to be let in.
    pub fn asked(&self) -> bool {
        !self.asks().is_empty()
    }
    pub fn clear(&mut self) {
        if let Some(h) = self.hub.take() {
            h.revoke()
        }
        *self = Self::default()
    }
}
#[derive(Clone)]
pub enum Control {
    Prepare,
    Prepared(Result<Plan, String>),
    Toggle(u64),
    /// Opens the choice of the chats while they are shared, or closes it.
    Change,
    /// Shares a chat from now on, or no longer.
    Share(u64),
    Review(u64),
    Widen(u64, String, Vec<String>),
    Start,
    Started(Result<Arc<Host>, String>),
    Open,
    Stop,
    Stopped(bool),
    Decide(String, bool),
    Remove(String),
    Grant(String, Right),
    /// Shows the rights of a device that is in, or puts them away.
    Device(String),
    Allow(String, Right),
}
pub(super) fn msg(v: Control) -> Msg {
    Msg::Peer(Ui::Browser(v))
}
impl App {
    pub fn share_control(&mut self, v: Control) -> Task<Msg> {
        use Control::*;
        let r = &mut self.remote;
        let ui = &mut r.live;
        match v {
            Prepare if ui.working.is_none() && r.host.is_none() => {
                let dir = self.tabs[self.active].chat.cwd.clone();
                r.error.clear();
                r.notice.clear();
                ui.working = Some("Tailscale denetleniyor…");
                return blocking(move || prepare(dir), |p| msg(Prepared(p)));
            }
            Prepared(p) => {
                ui.working = None;
                match p {
                    Ok(plan) => {
                        ui.login = plan.login.clone();
                        ui.plan = Some(plan)
                    }
                    Err(e) => r.error = e,
                }
            }
            Toggle(id) if ui.offer().is_some() && ui.working.is_none() => {
                if ui.selected.contains(&id) {
                    ui.selected.retain(|i| *i != id)
                } else {
                    ui.selected.push(id)
                }
            }
            Start if ui.working.is_none() && ui.plan.is_some() && r.host.is_none() => {
                match Hub::new(&self.tabs, &ui.selected, &self.prefs) {
                    Ok(h) => {
                        let h = Arc::new(h);
                        ui.hub = Some(h.clone());
                        ui.working = Some("Paylaşım açılıyor…");
                        r.error.clear();
                        let plan = ui.plan.take().unwrap();
                        return blocking(
                            move || Host::shared(plan, h).map(Arc::new),
                            |v| msg(Started(v)),
                        );
                    }
                    Err(e) => r.error = e,
                }
            }
            Started(res) => {
                ui.working = None;
                match res {
                    Ok(h) => r.host = Some(h),
                    Err(e) => {
                        ui.clear();
                        r.error = e
                    }
                }
            }
            Stop if ui.working.is_none() => {
                ui.clear();
                if let Some(h) = r.host.take() {
                    h.stop();
                    ui.working = Some("Paylaşım kapatılıyor…");
                    return blocking(
                        move || Arc::try_unwrap(h).is_ok_and(Host::close_verified),
                        |ok| msg(Stopped(ok)),
                    );
                }
            }
            Stopped(clean) => {
                ui.working = None;
                let why = ui.ended.take().unwrap_or("Paylaşım durdu.");
                if clean {
                    r.notice = format!("{why} Bu bilgisayardaki sohbetler ve görevler sürüyor.")
                } else {
                    r.error = "Paylaşım kapandı, ama Tailscale’deki kuralın kalktığı doğrulanamadı. Terminalde tailscale serve status ile denetle.".into()
                }
            }
            Open => {
                if let Some(h) = &r.host {
                    let url = h.url.clone();
                    return blocking(
                        move || crate::platform::open_target(url.into()),
                        |result| Msg::Peer(Ui::Opened(result)),
                    );
                }
            }
            Change => {
                r.error.clear();
                ui.review = None;
                ui.changing = !ui.changing
            }
            Share(id) => {
                let t = self.tabs.iter().find(|t| t.id == id);
                if let (Some(t), Some(hub)) = (t, &ui.hub) {
                    r.error = hub.toggle(t, &self.prefs).err().unwrap_or_default()
                }
            }
            Review(id) => ui.review = (ui.review != Some(id)).then_some(id),
            Widen(id, owner, devices) if ui.changing && ui.review == Some(id) => {
                if let Some(h) = &ui.hub {
                    r.error = h.widen(id, &owner, &devices).err().unwrap_or_default();
                    ui.review = None;
                }
            }
            Grant(id, right) => {
                if let Some(h) = &ui.hub {
                    let mut s = h.0.lock().unwrap();
                    s.expire();
                    if let Some(p) = s
                        .pending
                        .values_mut()
                        .find(|p| p.id == id && p.approved.is_none())
                    {
                        p.proposed.flip(right);
                    }
                }
            }
            Device(id) => ui.device = (ui.device.as_ref() != Some(&id)).then_some(id),
            Allow(id, right) => {
                if let Some(h) = &ui.hub {
                    let mut s = h.0.lock().unwrap();
                    if let Some(d) = s.devices.values_mut().find(|d| d.id == id) {
                        d.rights.flip(right);
                        // A page reads its rights together with the chat.
                        for slot in &mut s.slots {
                            slot.publish("reset", Value::Null)
                        }
                    }
                }
            }
            Decide(id, yes) => {
                if let Some(h) = &ui.hub {
                    let mut s = h.0.lock().unwrap();
                    s.expire();
                    if yes {
                        if let Some(p) = s
                            .pending
                            .values_mut()
                            .find(|p| p.id == id && p.approved.is_none())
                        {
                            p.approved = Some(p.proposed)
                        }
                    } else {
                        s.pending.retain(|_, p| p.id != id)
                    }
                }
            }
            Remove(id) => {
                if let Some(h) = &ui.hub {
                    let mut s = h.0.lock().unwrap();
                    s.devices.retain(|_, p| !id.is_empty() && p.id != id);
                    if id.is_empty() {
                        s.pending.clear()
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }
    /// The page about the share is in view.
    fn share_watched(&self) -> bool {
        self.page == crate::app::Page::Remote && self.ssh.access == crate::ssh::Access::Share
    }
    /// The share came to its end by itself, which is told wherever the user is.
    pub(crate) fn share_over(&mut self) -> Task<Msg> {
        let late = self
            .remote
            .host
            .as_ref()
            .is_some_and(|h| h.left().is_zero());
        let why = if late {
            "Paylaşım 8\u{a0}saat dolunca kapandı."
        } else {
            "Tailscale bağlantısı kesilince paylaşım kapandı."
        };
        let task = self.share_control(Control::Stop);
        self.remote.live.ended = Some(why);
        if !self.share_watched() {
            let page = crate::ssh::page(crate::ssh::Access::Share);
            let _ = self.toast(Toast::waiting(why).action("Göster", page));
        }
        task
    }
    /// Tells of a device that asks to be let in while the page is not in view:
    /// its code is good for two minutes only.
    pub(crate) fn share_asked(&mut self) {
        let watched = self.share_watched();
        let asks = self.remote.live.asks();
        let ui = &mut self.remote.live;
        let new = asks.iter().any(|id| !ui.seen.contains(id));
        ui.seen = asks;
        if new && !watched {
            let page = crate::ssh::page(crate::ssh::Access::Share);
            let words = "Bir cihaz sohbetlerini görmek istiyor.";
            let _ = self.toast(Toast::waiting(words).action("Göster", page));
        }
    }
}

#[cfg(feature = "visual-test")]
impl App {
    pub fn browser_fixture(&mut self, dir: &std::path::Path) -> Task<Msg> {
        use Control::*;
        use std::fs;
        assert!(self.remote.error.is_empty(), "{}", self.remote.error);
        if dir.join("quit").is_file() {
            if self.remote.live.working.is_some() {
                return Task::none();
            }
            if self.remote.host.is_some() {
                return self.share_control(Stop);
            }
            assert!(self.remote.notice.contains("durdu"));
            return self.update(Msg::Quit);
        }
        if self.remote.live.working.is_some() {
            return Task::none();
        }
        if self.remote.host.is_none() {
            if self.remote.live.plan.is_none() {
                let home = PathBuf::from(std::env::var_os("HOME").unwrap());
                assert!(home.join("bin/tailscale").is_file());
                assert!(
                    std::env::var("PATH")
                        .unwrap()
                        .starts_with(home.to_str().unwrap())
                );
                let _ = self.update(Msg::New(Connection::OpenAI));
                self.tab()
                    .add_doc(crate::app::Doc::new(true, "İlk ileti".into()));
                self.tab().draft = iced::widget::text_editor::Content::with_text("Yerel taslak");
                self.page = crate::app::Page::Remote;
                return self.share_control(Prepare);
            }
            let _ = self.share_control(Toggle(self.current().id));
            return self.share_control(Start);
        }
        let hub = self.remote.live.hub.as_ref().unwrap().clone();
        let pending = hub
            .0
            .lock()
            .unwrap()
            .pending
            .values()
            .find(|p| p.approved.is_none())
            .map(|p| (p.id.clone(), p.code.clone()));
        if let Some((id, code)) = pending {
            fs::write(dir.join("compare"), code).unwrap();
            if fs::remove_file(dir.join("accept")).is_ok() {
                let _ = self.share_control(Grant(id.clone(), Right::Write));
                let _ = self.share_control(Grant(id.clone(), Right::Cancel));
                return self.share_control(Decide(id, true));
            }
        }
        assert_eq!(self.current().draft.text(), "Yerel taslak");
        if fs::remove_file(dir.join("rights")).is_ok() {
            let state = hub.0.lock().unwrap();
            let ids: Vec<_> = state.devices.values().map(|d| d.id.clone()).collect();
            drop(state);
            for id in ids {
                let _ = self.share_control(Allow(id, Right::Write));
            }
        }
        if fs::remove_file(dir.join("revoke")).is_ok() {
            return self.share_control(Remove(String::new()));
        }
        if fs::remove_file(dir.join("screen")).is_ok() {
            return crate::visual::shot(self, "pairing");
        }
        Task::none()
    }
}
