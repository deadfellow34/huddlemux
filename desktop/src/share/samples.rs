//! A share without Tailscale, for tests and pictures. The chats, the requests
//! and the devices are real ones; only the address is made up.
use super::*;

pub(super) struct Sample {
    pub url: &'static str,
    pub login: &'static str,
    /// Started already.
    pub open: bool,
    /// The seconds until it ends by itself.
    pub left: u64,
}
const URL: &str = "https://masaustu.test-lab.ts.net:8743";
const LOGIN: &str = "deniz@example.com";

impl App {
    /// Everything was checked, the chats are still to be chosen.
    pub(crate) fn share_offer(&mut self) {
        self.remote.live.sample = Some(Sample {
            url: URL,
            login: LOGIN,
            open: false,
            left: 0,
        })
    }
    /// The chats that are open here are shared.
    pub(crate) fn share_open(&mut self) {
        let ids: Vec<_> = self.tabs.iter().map(|t| t.id).collect();
        let hub = Hub::new(&self.tabs, &ids, &self.prefs).expect("chats to share");
        let ui = &mut self.remote.live;
        ui.hub = Some(Arc::new(hub));
        ui.login = LOGIN.into();
        ui.sample = Some(Sample {
            url: URL,
            login: LOGIN,
            open: true,
            left: 27_640,
        })
    }
    /// A phone asks to be let in, `ago` seconds before now.
    pub(crate) fn share_ask(&mut self, id: &str, code: &str, ago: u64) {
        let hub = self.remote.live.hub.as_ref().expect("an open share");
        let ask = Pending {
            id: id.into(),
            code: code.into(),
            at: Instant::now() - Duration::from_secs(ago),
            proposed: Rights::default(),
            approved: None,
            kind: "iPhone",
        };
        hub.0.lock().unwrap().pending.insert(id.into(), ask);
    }
    /// A device that is in, last heard of `ago` seconds before now.
    pub(crate) fn share_device(&mut self, id: &str, rights: Rights, ago: u64) {
        let hub = self.remote.live.hub.as_ref().expect("an open share");
        let device = Device {
            id: id.into(),
            csrf: String::new(),
            at: Instant::now(),
            last: Instant::now() - Duration::from_secs(ago),
            rights,
            kind: if rights.write {
                "Android"
            } else {
                "Mac veya iPad"
            },
            news: None,
        };
        hub.0.lock().unwrap().devices.insert(id.into(), device);
    }
}
