//! The window tracks receipts by host-generated project scope and a fresh ID
//! per send/steer. Never retry an uncertain send. Older hosts keep their path.
use super::*;
use crate::{
    kit::{Look, press_small},
    theme::Ink,
    view::{El, cut, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, container, row, scrollable},
};
use std::time::Duration;

#[derive(Clone)]
pub enum Action {
    Toggle,
    Open,
    Close,
    Attach(String),
    Result(u64, u64, String, Result<Value, String>),
}

#[derive(Default)]
pub(crate) struct Delivery {
    pub(super) enabled: bool,
    run: String,
    pub(super) recover: Option<crate::worker::Message>,
    latest: String,
    stage: &'static str,
    next: Option<Instant>,
    retries: u8,
    pub(super) runs: Option<Vec<Value>>,
    pending: Option<String>,
}
const SENDING: &str = "↑ Gönderiliyor";
const UNKNOWN: &str = "! Teslim doğrulanamadı";
const WAIT: &str = "✓ Sunucu aldı · ajan bekleniyor";
const OK: &str = "✓✓ Ajan kabul etti";

fn valid(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
}
impl Delivery {
    pub(super) fn issue(&mut self, req: &mut Value, persistent: bool) -> Result<(), String> {
        use huddlemux_core::remote::random_code;
        let id = format!("{}{}", random_code()?, &random_code()?[..8]);
        if req["op"] == "send" {
            self.run.clone_from(&id);
            self.recover = None;
            req["persistent"] = json!(persistent && self.enabled);
        }
        req["delivery_id"] = json!(id);
        self.latest = id;
        self.stage = SENDING;
        self.retries = 0;
        self.next = None;
        Ok(())
    }
    pub(super) fn matches(&self, v: &Value) -> bool {
        !self.latest.is_empty() && v["delivery_id"] == self.latest
    }
    pub(super) fn for_run(&self, v: &Value) -> bool {
        self.matches(v) && self.run == self.latest
    }
    pub(super) fn pending_send(&self) -> bool {
        self.stage == SENDING && self.latest == self.run
    }
    pub(super) fn revoke(&mut self) {
        self.enabled = false;
        self.pending = None;
        self.runs = None;
    }
    pub(super) fn tracked(&self) -> bool {
        !self.run.is_empty()
    }
    pub(super) fn rejoin(&mut self) -> Self {
        let mut d = std::mem::take(self);
        d.pending = None;
        d.runs = None;
        d.retries = 0;
        if !d.latest.is_empty() {
            d.next = Some(Instant::now());
        }
        d
    }
    pub(super) fn acknowledged(&mut self, ok: bool) {
        if !self.latest.is_empty() {
            self.stage = if ok { WAIT } else { UNKNOWN };
            self.next = Some(Instant::now() + Duration::from_secs(1));
        }
    }
    pub(super) fn accepted(&mut self) {
        if !self.latest.is_empty() {
            self.stage = OK;
            self.next = None;
        }
    }
    pub(super) fn due(&mut self) -> Option<Value> {
        if self.next.is_some_and(|n| n <= Instant::now()) {
            self.next = None;
            Some(json!({"op":"receipt","delivery_id":self.latest}))
        } else {
            None
        }
    }
    // A read can be retried, but the original send must never be replayed.
    pub(super) fn receipt_error(&mut self, busy: bool) -> Option<crate::worker::Message> {
        if self.stage == OK || self.latest.is_empty() {
            return None;
        }
        if self.retries < 3 {
            self.next = Some(Instant::now() + Duration::from_secs(1 << self.retries));
            self.retries += 1;
            return None;
        }
        self.stage = UNKNOWN;
        self.next = None;
        if !busy && self.latest == self.run {
            self.recover.take()
        } else {
            None
        }
    }
    pub(super) fn received(&mut self, v: &Value, busy: bool) {
        if !self.matches(v) {
            return;
        }
        let accepted = v["delivery"] == "accepted";
        if self.stage == OK && !accepted {
            return;
        }
        if accepted && self.for_run(v) {
            self.recover = None;
        }
        self.stage = match v["delivery"].as_str() {
            Some("accepted") => OK,
            Some("received") if busy || v["state"] == "running" => WAIT,
            Some("received") => "✓ Sunucu aldı",
            Some("failed") => "! Teslim başarısız",
            _ => UNKNOWN,
        };
        self.next = (self.stage == WAIT && busy).then(|| Instant::now() + Duration::from_secs(10));
        if self.next.is_some() {
            self.retries = 0;
        }
    }
    pub(super) fn finished(&mut self) {
        if self.recover.is_some() && self.run == self.latest && self.next.is_none() {
            self.next = Some(Instant::now());
        }
    }
    pub(super) fn label(&self) -> &'static str {
        self.stage
    }
}

fn event(a: Action) -> Msg {
    message(Ui::Delivery(a))
}
impl App {
    pub(super) fn delivery_event(&mut self, action: Action) -> Task<Msg> {
        let tab_id = self.current().id;
        let owner_id = match &action {
            Action::Result(_, id, ..) => *id,
            _ => tab_id,
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == owner_id) else {
            return Task::none();
        };
        let Some(s) = &tab.ssh else {
            return Task::none();
        };
        let space = s.space.clone();
        let Some(link) = self
            .ssh
            .links
            .get(&space)
            .filter(|l| l.knows("persistent-v1") && l.write && !l.pipe.closed())
        else {
            return Task::none();
        };
        let gen_id = link.generation;
        let root = link.root.clone();
        let pipe = link.pipe.clone();
        let busy = tab.busy;
        if let Action::Result(g, id, request, result) = action {
            if g != gen_id {
                return Task::none();
            }
            let Some(owner) = self
                .tabs
                .iter_mut()
                .find(|t| t.id == id && t.ssh.as_ref().is_some_and(|s| s.space == space))
            else {
                return Task::none();
            };
            let d = &mut owner.ssh.as_mut().unwrap().delivery;
            if d.pending.as_ref() != Some(&request) {
                return Task::none();
            }
            d.pending = None;
            let v = match result {
                Ok(v) => v,
                Err(e) => return self.toast(Toast::error(e)),
            };
            if request.is_empty() {
                d.runs = Some(
                    items(&v["runs"])
                        .iter()
                        .filter(|r| valid(&get(r, "delivery_id")))
                        .take(64)
                        .cloned()
                        .collect(),
                );
                return Task::none();
            }
            d.runs = None;
            d.retries = 0;
            let key = number(&v, "key");
            let revision = number(&v, "revision");
            let Some(conn) = provider(&get(&v, "provider")) else {
                return self.ssh_unsupported();
            };
            if key == 0 || revision == 0 || v["active"] != true {
                return self.ssh_unsupported();
            }
            if let Some(t) = self.tabs.iter().find(|t| {
                t.busy
                    && t.ssh.as_ref().is_some_and(|s| {
                        s.space == space && (s.key == key || s.delivery.run == request)
                    })
            }) {
                return if tab_id == id {
                    self.update(Msg::Focus(t.id))
                } else {
                    Task::none()
                };
            }
            // A separate live view preserves existing drafts and scrollback.
            let focus = tab_id == id;
            let id = self.ssh_tab(&space, conn, Some(&v));
            let t = self.tabs.last_mut().unwrap();
            let target = t.ssh.as_mut().unwrap();
            target.revision = revision;
            target.delivery.run = request.clone();
            target.delivery.latest = request;
            target.delivery.acknowledged(true);
            t.turn += 1;
            t.busy = true;
            t.title = "Uzak görev".into();
            t.steps_begin();
            t.begin_turn("Uzak görev".into(), None, None);
            let pulse = self.ssh_pulse();
            if focus {
                return Task::batch([self.update(Msg::Focus(id)), pulse]);
            }
            return pulse;
        }
        let d = &mut self.tab().ssh.as_mut().unwrap().delivery;
        let req = match action {
            Action::Toggle if !busy => {
                d.enabled = !d.enabled;
                return Task::none();
            }
            Action::Close => {
                d.pending = None;
                d.runs = None;
                d.retries = 0;
                return Task::none();
            }
            Action::Open if d.pending.is_none() => String::new(),
            Action::Attach(id)
                if d.pending.is_none()
                    && valid(&id)
                    && d.runs
                        .as_ref()
                        .is_some_and(|rows| rows.iter().any(|v| v["delivery_id"] == id)) =>
            {
                id
            }
            _ => return Task::none(),
        };
        d.pending = Some(req.clone());
        let query = if req.is_empty() {
            json!({"op":"runs","project":root})
        } else {
            json!({"op":"attach","project":root,"delivery_id":req})
        };
        blocking(
            move || pipe.exchange(query).map(|(_, v)| v),
            move |res| event(Action::Result(gen_id, tab_id, req.clone(), res)),
        )
    }

    pub(super) fn delivery_panel(&self, c: Ink) -> Option<El<'_>> {
        let s = self.current().ssh.as_ref()?;
        let d = &s.delivery;
        let rows = d.runs.as_ref()?;
        let mut list = column![].spacing(6);
        if rows.is_empty() {
            list = list.push(small("Çalışan uzak görev yok.", c.muted))
        }
        for run in rows {
            let id = get(run, "delivery_id");
            let session = get(run, "session");
            let title = format!(
                "{} · {} · {}",
                get(run, "provider"),
                cut(&session, 24),
                &id[..8]
            );
            list = list.push(
                row![
                    container(small(title, c.fg)).width(Fill),
                    press_small(
                        "Bağlan",
                        Look::Outline,
                        d.pending.is_none().then(|| event(Action::Attach(id)))
                    )
                ]
                .align_y(Center),
            );
        }
        Some(column![
            small("Açıkken bu sekmedeki yeni görevler bağlantı kesilse de sürer. Yazma iznini kapatmak bağlı işleri durdurur.",c.muted),
            row![
                press_small(if d.enabled {"Kalıcı oturumları kapat"}else{"Kalıcı oturumları aç"}, Look::Outline,(!self.current().busy).then(||event(Action::Toggle))),
                press_small("Yenile",Look::Outline,d.pending.is_none().then(||event(Action::Open))),
                press_small("Kapat",Look::Outline,Some(event(Action::Close)))
            ].spacing(6),
            container(scrollable(list)).max_height(120.)
        ].spacing(6).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnected_run_keeps_its_draft_until_acceptance_or_recovery() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .features
            .push("delivery-v1".into());
        let _ = a.ssh_dispatch(Command::Send("original draft".into()), None);
        let t = a.current();
        let (id, turn) = (t.id, t.turn);
        let target = t.ssh.as_ref().unwrap();
        let space = target.space.clone();
        let ticket = target.delivery.run.clone();
        assert!(valid(&ticket));
        let _ = a.ssh_reply(0, &space, id, turn, Op::Run, Err("lost".into()));
        moved::rejoin(a.tab(), &space, &[]);
        a.tab().docs.clear();
        let receipt = |status: &str| Ok((1, json!({"delivery_id":ticket,"delivery":status})));
        let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, receipt("received"));
        assert!(a.current().draft.text().is_empty());
        assert!(a.current().ssh.as_ref().unwrap().delivery.recover.is_some());
        for _ in 0..2 {
            let _ = a.ssh_reply(0, &space, id, turn, Op::Receipt, receipt("unknown"));
        }
        assert_eq!(a.current().draft.text().trim(), "original draft");
        assert!(!a.current().busy);
    }
    #[test]
    fn failed_receipt_reads_retry_only_the_receipt_then_recover_once() {
        let mut d = Delivery::default();
        d.issue(&mut json!({"op":"send"}), false).unwrap();
        d.recover = Some("draft".into());
        for _ in 0..3 {
            assert!(d.receipt_error(false).is_none());
            assert!(d.next.is_some());
            d.next = Some(Instant::now());
            assert_eq!(d.due().unwrap()["op"], "receipt");
        }
        assert_eq!(d.receipt_error(false).unwrap().text, "draft");
        assert!(d.next.is_none());
        assert!(d.receipt_error(false).is_none());
    }
    #[test]
    fn receipt_is_bound_to_the_latest_message_and_steer_has_its_own_id() {
        let mut d = Delivery::default();
        let mut send = json!({"op":"send"});
        d.issue(&mut send, true).unwrap();
        assert_eq!(send["persistent"], false);
        assert!(valid(&get(&send, "delivery_id")));
        let mut steer = json!({"op":"steer"});
        d.issue(&mut steer, true).unwrap();
        assert_ne!(send["delivery_id"], steer["delivery_id"]);
        assert!(steer["persistent"].is_null());
        d.acknowledged(true);
        send["delivery"] = json!("accepted");
        d.received(&send, true);
        assert_eq!(d.label(), WAIT);
        let mut d = d.rejoin();
        assert_eq!(d.due().unwrap()["delivery_id"], steer["delivery_id"]);
        steer["delivery"] = json!("accepted");
        d.received(&steer, false);
        assert_eq!(d.label(), OK);
        assert!(d.due().is_none());
    }
    #[test]
    fn persistent_opt_in_requires_a_writable_host_with_the_capability() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        let _ = a.delivery_event(Action::Toggle);
        assert!(!a.current().ssh.as_ref().unwrap().delivery.enabled);
        let link = a.ssh.links.values_mut().next().unwrap();
        link.features.push("persistent-v1".into());
        link.write = false;
        let _ = a.delivery_event(Action::Toggle);
        assert!(!a.current().ssh.as_ref().unwrap().delivery.enabled);
        a.ssh.links.values_mut().next().unwrap().write = true;
        let _ = a.delivery_event(Action::Toggle);
        let d = &mut a.tab().ssh.as_mut().unwrap().delivery;
        assert!(d.enabled);
        let mut req = json!({"op":"send"});
        d.issue(&mut req, true).unwrap();
        assert_eq!(req["persistent"], true);
        d.issue(&mut req, false).unwrap();
        assert_eq!(req["persistent"], false);
    }
    #[test]
    fn attach_uses_host_key_and_revision_and_leaves_existing_draft_alone() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/site".into());
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .features
            .push("persistent-v1".into());
        let id = a.current().id;
        let ticket = "0".repeat(32);
        a.tab().draft = iced::widget::text_editor::Content::with_text("draft");
        a.tab().ssh.as_mut().unwrap().delivery.pending = Some(ticket.clone());
        let v = json!({"active":true,"provider":"claude","session":"s1","revision":2,"key":15});
        let _ = a.delivery_event(Action::Result(1, id, ticket.clone(), Ok(v.clone())));
        assert_eq!(a.current().id, id);
        let _ = a.delivery_event(Action::Result(0, id, ticket, Ok(v)));
        let s = a.current().ssh.as_ref().unwrap();
        assert_eq!((s.key, s.revision, s.offset), (15, 2, 0));
        assert!(a.current().busy);
        assert_eq!(
            a.tabs
                .iter()
                .find(|t| t.id == id)
                .unwrap()
                .draft
                .text()
                .trim(),
            "draft"
        );
    }
}
