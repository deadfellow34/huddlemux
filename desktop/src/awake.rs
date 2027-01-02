//! Keeps the computer from going to sleep while an answer or a task runs on
//! it, or an answer over SSH that ends with the connection. The screen may go dark, and closing the lid is stronger than this.
use crate::{
    app::App,
    kit::{setting, switch},
    preferences::Set,
    theme::Ink,
    view::El,
};
#[cfg(windows)]
use std::sync::mpsc;

/// Whether this system is asked for it.
pub const fn offered() -> bool {
    cfg!(any(windows, test, feature = "visual-test"))
}

#[derive(Default)]
pub struct Awake {
    on: bool,
    #[cfg(windows)]
    asks: Option<mpsc::Sender<bool>>,
}
impl Awake {
    fn hold(&mut self, on: bool) {
        if self.on == on {
            return;
        }
        self.on = on;
        #[cfg(windows)]
        self.ask(on)
    }
    /// Windows keeps the wish for the thread that had it and forgets it with
    /// that thread, so one thread asks for all of them.
    #[cfg(windows)]
    fn ask(&mut self, on: bool) {
        if self.asks.as_ref().is_some_and(|asks| asks.send(on).is_ok()) {
            return;
        }
        let (asks, wishes) = mpsc::channel();
        let keep = move || wishes.into_iter().for_each(state);
        let name = std::thread::Builder::new().name("awake".into());
        self.asks = name.spawn(keep).ok().map(|_| asks);
        if let Some(asks) = &self.asks {
            let _ = asks.send(on);
        }
    }
}
#[cfg(windows)]
fn state(awake: bool) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    /// It holds until the next call, and the computer is needed, not the screen.
    const CONTINUOUS: u32 = 0x8000_0000;
    const SYSTEM: u32 = 1;
    let flags = if awake {
        CONTINUOUS | SYSTEM
    } else {
        CONTINUOUS
    };
    // SAFETY: a number goes in and a number comes back.
    unsafe {
        SetThreadExecutionState(flags);
    }
}

impl App {
    /// Something runs on this computer that needs nobody just now, or on another one for as
    /// long as this one is connected to it.
    fn works_here(&self) -> bool {
        use crate::{app::Tab, ssh::Target};
        let after = |t: &Tab| t.goes_on_after() || t.runs_apart() || t.soon_done();
        let works = |t: &Tab| t.busy || t.helpers() > 0 || after(t);
        let ours = |t: &Tab| t.ssh.as_ref().is_none_or(Target::needs_connection);
        let answers = |t: &Tab| ours(t) && works(t) && !t.waiting();
        self.list.active > 0 || self.tabs.iter().any(answers)
    }
    /// After every change: the wish is given back as soon as nothing runs.
    pub(crate) fn stay_awake(&mut self) {
        let on = self.prefs.awake && self.works_here();
        self.awake.hold(on)
    }
    pub(crate) fn awake_setting(&self, c: Ink) -> El<'_> {
        let on = self.prefs.awake;
        setting(
            "Çalışırken bilgisayar uyumasın",
            "Burada bir yanıt veya görev sürerken. SSH ile açtığın bilgisayardaki yanıtlar bağlantısız da sürüyorsa sayılmaz. Ekran kararabilir, kapağı kapatınca bilgisayar yine uyur.",
            switch(on, Set::Awake(!on).into(), c),
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Msg,
        worker::{Command, Handle, Request},
    };

    fn asks(a: &mut App) {
        let (id, turn) = (a.current().id, a.current().turn);
        let ask = Request::new(id, turn, 1, "Bash".into(), r#"{"command":"ls"}"#.into());
        a.tab().pending.push(ask);
        let _ = a.update(Msg::Tick);
    }

    #[test]
    fn the_computer_stays_awake_only_while_something_runs_here() {
        let (mut a, _) = App::new();
        a.tab().chat.cwd = std::env::temp_dir();
        let (worker, _inbox) = Handle::idle();
        a.tab().worker = Some(worker);
        let _ = a.update(Msg::Tick);
        assert!(!a.awake.on);
        let _ = a.dispatch(Command::Send("Merhaba".into()), None);
        let _ = a.update(Msg::Tick);
        assert!(a.current().busy && a.awake.on);
        // It waits for the user, who may be gone for the night.
        asks(&mut a);
        assert!(!a.awake.on);
        a.tab().pending.clear();
        let _ = a.update(Msg::Tick);
        assert!(a.awake.on);
        let _ = a.update(Set::Awake(false).into());
        assert!(!a.awake.on);
        let _ = a.update(Set::Awake(true).into());
        assert!(a.awake.on);
        a.tab().busy = false;
        let _ = a.update(Msg::Tick);
        assert!(!a.awake.on);
        // A sub-agent goes on after the answer.
        let row = r#"{"number":1,"role":"","title":"a","model":"","status":"Çalışıyor","tokens":1,"tools":1,"ms":10,"history":[]}"#;
        let row = huddlemux_core::json::parse(row.as_bytes()).unwrap();
        let row = huddlemux_core::agents::Agent::decode(&row).unwrap();
        a.tab().docs.last_mut().unwrap().agents(vec![row]);
        let _ = a.update(Msg::Tick);
        assert!(a.awake.on);
        a.tab().docs.last_mut().unwrap().agents(Vec::new());
        let _ = a.update(Msg::Tick);
        assert!(!a.awake.on);
        // A task in the background, whatever the chats do.
        a.list.active = 1;
        let _ = a.update(Msg::Minute);
        assert!(a.awake.on);
    }
    #[test]
    fn work_on_another_computer_keeps_this_one_awake_only_when_it_ends_with_the_connection() {
        let (mut a, _) = App::new();
        a.far("Atölye", "/proje".into());
        let mut look = |change: &mut dyn FnMut(&mut App)| {
            change(&mut a);
            let _ = a.update(Msg::Minute);
            a.awake.on
        };
        assert!(!look(&mut |_| ()), "nothing runs");
        assert!(look(&mut |a| a.tab().busy = true));
        // It waits for the user.
        assert!(!look(&mut |a| {
            let (id, turn) = (a.current().id, a.current().turn);
            let ask = Request::new(id, turn, 1, "Bash".into(), r#"{"command":"ls"}"#.into());
            a.tab().pending.push(ask)
        }));
        assert!(look(&mut |a| a.tab().pending.clear()));
        // A terminal over there needs no connection, and a lost one has nothing left to end.
        assert!(!look(
            &mut |a| a.tab().ssh.as_mut().unwrap().terminal = "t1".into()
        ));
        assert!(look(&mut |a| a
            .tab()
            .ssh
            .as_mut()
            .unwrap()
            .terminal
            .clear()));
        assert!(!look(&mut |a| a.tab().ssh.as_mut().unwrap().lost = true));
        assert!(look(&mut |a| a.tab().ssh.as_mut().unwrap().lost = false));
        // Such an answer goes on without this computer.
        assert!(!look(&mut |a| a.tab().ssh.as_mut().unwrap().runs_alone()));
        assert!(look(&mut |a| {
            let s = a.tab().ssh.as_mut().unwrap();
            s.delivery = Default::default()
        }));
        assert!(!look(&mut |a| a.tab().busy = false));
    }
    #[test]
    fn the_choice_survives_a_restart() {
        use crate::platform::Prefs;
        assert!(Prefs::parse(b"{}").awake);
        let (mut a, _) = App::new();
        let _ = a.update(Set::Awake(false).into());
        assert!(!Prefs::parse(a.prefs.encode().as_bytes()).awake);
    }
}
