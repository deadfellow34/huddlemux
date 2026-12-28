//! A computer in a window of its own. The window is another run of this program
//! that is only told which of the saved computers it is for. So the window in
//! which the user was stays as it is, and either of them can be closed alone.
use super::{Access, Profile, Ui, devices, message, way};
use crate::{
    app::{App, Msg, blocking},
    fit::fit,
    kit::{Look, badge, press},
    post::{LOOK, Post, leave},
    preferences::{SCROLL_GAP, SCROLLBAR},
    theme::{Ink, surface, weight},
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::{editors, system};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{column, container, row},
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

/// `--ssh <id>` is the window of a saved computer. With `--projects` the user
/// chooses the project there before anything else.
const FLAG: &str = "--ssh";
const PROJECTS: &str = "--projects";
/// How long a new window is watched for a bad start. When there is one already,
/// the new run has called it and is over by then.
const WATCH: Duration = Duration::from_secs(4);
const PATIENCE: Duration = Duration::from_secs(3);
/// Exit codes of a run that opens no window.
const SILENT: i32 = 1;
const UNKNOWN: i32 = 2;
const CALLED: i32 = 3;
/// Widest the steps get, with the lane of their scroller.
const WIDTH: f32 = way::WIDTH + SCROLLBAR + SCROLL_GAP;

/// What a window has that is there for one computer.
pub(crate) struct Own {
    pub profile: Profile,
    projects: bool,
    /// How other runs find it, by the id of the computer. None in tests and pictures,
    /// where nobody looks for it.
    post: Option<Post>,
}
/// Hears whether the project is to be chosen.
fn hear(post: &mut Post) -> Task<Msg> {
    post.listen(|words| message(Ui::Called(words == PROJECTS)))
}

/// The id of the computer that a run is for, and whether the project is chosen first.
fn asked<'a>(first: Option<&str>, rest: &'a [String]) -> Option<(&'a str, bool)> {
    let id = rest.first().filter(|_| first == Some(FLAG))?;
    Some((id, rest.iter().skip(1).any(|a| a == PROJECTS)))
}
/// The window that this run is for, None for the usual one. An error is the exit
/// code: the window is there already, or nobody knows the computer.
pub(crate) fn arrive(first: Option<&str>, rest: &[String]) -> Option<Result<Own, i32>> {
    let (id, projects) = asked(first, rest)?;
    let all = devices::read().unwrap_or_default();
    Some(match (system::own(), known(all, id)) {
        (Ok(home), Some(profile)) => enter(&home, profile, projects, PATIENCE),
        _ => Err(UNKNOWN),
    })
}
/// Only a saved computer can be asked for, never an address.
fn known(all: Vec<Profile>, id: &str) -> Option<Profile> {
    all.into_iter().find(|p| p.id() == id)
}
/// The place for a window of this computer. An error is the id under which there is one: it
/// may have been opened before the address was corrected, and still hold what was written.
fn place(home: &Path, profile: &Profile) -> Result<Post, String> {
    let id = profile.id();
    let Some(post) = Post::take(home, &id) else {
        return Err(id);
    };
    let mut before = profile.before.iter();
    let there = before.find(|old| Post::take(home, old).is_none());
    there.map_or(Ok(post), |old| Err(old.clone()))
}
fn enter(home: &Path, profile: Profile, projects: bool, wait: Duration) -> Result<Own, i32> {
    system::private(&home.join("locks")).map_err(|_| SILENT)?;
    let until = Instant::now() + wait;
    let mut called: Option<PathBuf> = None;
    loop {
        // It has heard that, and may need the place at the new address now.
        if called.as_ref().is_some_and(|call| !call.exists()) {
            return Err(CALLED);
        }
        // It may be free in a moment, when that window is just being closed.
        let id = match place(home, &profile) {
            Ok(post) => {
                return Ok(Own {
                    profile,
                    projects,
                    post: Some(post),
                });
            }
            Err(id) => id,
        };
        if called.is_none() {
            // Windows refuses while somebody has the file open. Then it is the next time.
            let call = Post::call(home, &id);
            let words = if projects { PROJECTS } else { "" };
            called = leave(&call, words).then_some(call)
        }
        if Instant::now() >= until {
            if let Some(call) = called {
                let _ = fs::remove_file(call);
            }
            return Err(SILENT);
        }
        thread::sleep(LOOK / 8)
    }
}
/// Opens the window of a saved computer. False: it was open and comes to the front.
fn open(id: &str, projects: bool) -> Result<bool, String> {
    // Tests and pictures start nothing.
    if cfg!(any(test, feature = "visual-test")) {
        return Ok(true);
    }
    let program = env::current_exe().map_err(|e| e.to_string())?;
    let home = system::own()?;
    let mut run = Command::new(program);
    // The keys of this computer are not for the other one.
    system::local(&mut run, &home);
    run.arg(FLAG).arg(id);
    if projects {
        run.arg(PROJECTS);
    }
    match editors::launch(&mut run, WATCH)?.and_then(|status| status.code()) {
        // It runs, or the user has closed it again already.
        None | Some(0) => Ok(true),
        Some(CALLED) => Ok(false),
        Some(code) => Err(format!("Çıkış kodu {code}.")),
    }
}

impl App {
    /// This window is there for another computer. Nothing of this one is in it.
    pub(crate) fn is_far(&self) -> bool {
        self.ssh.own.is_some()
    }
    /// The other computer was not reached yet, or no project was chosen there.
    pub(crate) fn arriving(&self) -> bool {
        self.is_far() && self.current().ssh.is_none()
    }
    /// The first thing that such a window does.
    pub(crate) fn ssh_enter(&mut self, mut own: Own) -> Task<Msg> {
        let calls = own.post.as_mut().map_or_else(Task::none, hear);
        let (profile, direct) = (own.profile.clone(), !own.projects);
        self.scanning = false;
        self.ssh.profiles = vec![profile.clone()];
        self.ssh.own = Some(own);
        Task::batch([calls, self.ssh_test(Some(profile), direct)])
    }
    /// Whether the chats of that computer belong into this window.
    pub(super) fn ssh_stays(&self, id: &str) -> bool {
        let s = &self.ssh;
        match &s.own {
            Some(own) => own.profile.id() == id,
            // Another window could not be opened, so it is here.
            None => s.here.as_deref() == Some(id) || s.links.values().any(|l| l.profile.id() == id),
        }
    }
    /// The computer of this window may have got another address. The next run looks for the
    /// window, and for what is kept in it, under that one.
    pub(super) fn ssh_moved(&mut self) -> Task<Msg> {
        let Some(own) = &mut self.ssh.own else {
            return Task::none();
        };
        let id = own.profile.id();
        let Some(post) = own.post.as_mut().filter(|post| post.id != id) else {
            return Task::none();
        };
        // When there is a window for that address already, each of them stays what it is.
        let Some(next) = Post::take(&post.home, &id) else {
            return Task::none();
        };
        *post = next;
        let calls = hear(post);
        Task::batch([calls, self.keep_moves(&id)])
    }
    pub(super) fn ssh_window(&mut self, profile: Profile, projects: bool) -> Task<Msg> {
        self.projects = false;
        self.popup = None;
        // Pressed twice: the first press is still being answered.
        if !self.ssh.opening.insert(profile.id()) {
            return Task::none();
        }
        let words = format!("{} yeni pencerede açılıyor.", profile.place());
        let told = self.toast(Toast::new(words));
        let id = profile.id();
        let opened = blocking(
            move || open(&id, projects),
            move |done| message(Ui::Opened(profile.clone(), projects, done)),
        );
        Task::batch([told, opened])
    }
    /// The new window is there, or it cannot be opened: then it goes on in this one.
    pub(super) fn ssh_opened(
        &mut self,
        profile: Profile,
        projects: bool,
        done: Result<bool, String>,
    ) -> Task<Msg> {
        let place = profile.place();
        self.ssh.opening.remove(&profile.id());
        match done {
            Ok(true) => Task::none(),
            Ok(false) => {
                let words = format!("{place} penceresi zaten açıktı, öne getirildi.");
                self.toast(Toast::new(words))
            }
            // This window is for its own computer only.
            Err(_) if self.is_far() => {
                let words = format!(
                    "{place} için yeni pencere açılamadı. Huddlemux’u kapatıp açtıktan sonra yeniden dene."
                );
                self.toast(Toast::error(words))
            }
            Err(_) => {
                self.ssh.here = Some(profile.id());
                let connect = self.ssh_test(Some(profile), !projects);
                let words = format!(
                    "Yeni pencere açılamadı, {place} bu pencerede açılıyor. Soldaki “Bu bilgisayara dön” ile geri gelirsin."
                );
                Task::batch([connect, self.toast(Toast::error(words))])
            }
        }
    }
    /// Somebody wanted to open this window a second time. The address may have been corrected
    /// just before that, so the list is read first.
    pub(super) fn ssh_called(&mut self, projects: bool) -> Task<Msg> {
        let turn = self.ssh.turn();
        let list = blocking(devices::read, move |list| {
            message(Ui::Comes(projects, turn, list.ok()))
        });
        Task::batch([self.come_forward(), list])
    }
    /// The user wanted to be connected to the computer, so that is what happens now.
    pub(super) fn ssh_comes(
        &mut self,
        projects: bool,
        turn: u64,
        list: Option<Vec<Profile>>,
    ) -> Task<Msg> {
        let trying = self.ssh.trying();
        let list = list.map(|list| self.ssh_event(Ui::Profiles(turn, list)));
        let list = list.unwrap_or_else(Task::none);
        let s = &self.ssh;
        let Some(own) = &s.own else {
            return list;
        };
        let id = own.profile.id();
        let mut links = s.links.iter().filter(|(_, l)| l.profile.id() == id);
        let there = trying.as_ref() == Some(&id) || links.any(|(space, _)| self.ssh_serves(space));
        if there && !projects {
            return list;
        }
        // The list has the project that was chosen last.
        let own = s.saved(&id).unwrap_or(&own.profile).clone();
        Task::batch([list, self.ssh_test(Some(own), !projects)])
    }
    /// The whole window until a project of the other computer is open.
    pub(crate) fn arrival(&self, c: Ink) -> El<'_> {
        let s = &self.ssh;
        let Some(there) = self.there() else {
            return small("", c.muted);
        };
        let name = fit(there.place())
            .size(20.)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let name = row![name, badge("SSH", c.copper)]
            .spacing(10)
            .align_y(Center);
        let about = match there.name == there.place() {
            true => there.address(),
            false => format!("{} · {}", there.name, there.address()),
        };
        // The steps are there for what went wrong and for the choice of a project.
        let opens = s.testing && (s.direct || s.hello.is_null());
        let steps = !opens && (!s.hello.is_null() || s.access == Access::Ssh);
        let page: El = if steps {
            let head = column![name, small(about, c.muted)].spacing(4);
            let head = row![glyph("server", c.copper, 26.), head].spacing(14);
            let page = column![head.align_y(Center), self.way_page(c)].spacing(24);
            container(container(page).max_width(WIDTH))
                .center_x(Fill)
                .height(Fill)
                .padding(Padding::from([0, 24]).top(32))
                .into()
        } else {
            let (words, title, ui) = match s.testing {
                true => ("Bağlanıyor…", "İptal", Ui::Abort),
                false => ("Bağlı değil", "Bağlan", Ui::Test(Some(there.clone()))),
            };
            let act = press(title, Look::Outline, Some(message(ui)));
            let page = column![
                glyph("server", c.copper, 34.),
                name,
                small(about, c.muted),
                container(small(words, c.fg)).padding(Padding::ZERO.top(10)),
                act
            ];
            container(page.spacing(8).align_x(Center))
                .center(Fill)
                .padding(24)
                .into()
        };
        container(page)
            .width(Fill)
            .height(Fill)
            .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.).color(c.fg))
            .into()
    }
}

#[cfg(any(test, feature = "visual-test"))]
impl Own {
    /// The window of this computer in a folder of its own. None: there is one already.
    #[cfg(test)]
    pub(super) fn in_home(home: &Path, profile: Profile) -> Option<Self> {
        enter(home, profile, false, LOOK / 8).ok()
    }
    /// A window for this computer that nobody can call.
    pub(crate) fn sample(profile: Profile) -> Self {
        Self {
            profile,
            projects: false,
            post: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{chats, transport::Pipe},
        *,
    };
    use crate::{post, shared::tests::Home};
    use serde_json::json;

    fn answer(call: &Path) -> Option<bool> {
        post::answer(call).map(|words| words == PROJECTS)
    }
    fn office() -> Profile {
        Profile {
            name: "Ofis".into(),
            host: "192.168.1.20".into(),
            user: "deniz".into(),
            ..Profile::default()
        }
    }
    #[test]
    fn a_run_is_only_for_a_computer_that_is_saved() {
        let run = |line: &str| {
            let mut words = line.split_whitespace().map(str::to_owned);
            let first = words.next();
            let rest: Vec<_> = words.collect();
            asked(first.as_deref(), &rest).map(|(id, projects)| (id.to_owned(), projects))
        };
        let id = "deniz@192.168.1.20:22";
        assert_eq!(run(&format!("--ssh {id}")), Some((id.into(), false)));
        assert_eq!(
            run(&format!("--ssh {id} --projects")),
            Some((id.into(), true))
        );
        assert_eq!(run("--ssh"), None);
        assert_eq!(run(&format!("--other {id}")), None);
        assert!(known(vec![office()], id).is_some());
        for odd in ["-oProxyCommand=x", "deniz@192.168.1.20", "başkası@ev:22"] {
            assert!(known(vec![office()], odd).is_none(), "{odd}");
        }
    }
    #[test]
    fn a_second_run_calls_the_window_that_is_there() {
        let home = Home::new("window");
        let wait = LOOK * 10;
        let first = enter(&home.0, office(), false, wait).ok().unwrap();
        let mut other = office();
        other.port = "2222".into();
        assert!(enter(&home.0, other, false, wait).is_ok(), "another one");
        let (dir, call) = (home.0.clone(), Post::call(&home.0, &office().id()));
        let second = thread::spawn(move || enter(&dir, office(), true, wait).err());
        let since = Instant::now();
        let heard = loop {
            if let Some(projects) = answer(&call) {
                break projects;
            }
            assert!(since.elapsed() < wait, "nobody called");
            thread::sleep(LOOK / 20)
        };
        assert!(heard, "the project is to be chosen");
        assert_eq!(second.join().unwrap(), Some(CALLED));
        // Nobody answers: that is told, and the call does not stay.
        let third = enter(&home.0, office(), false, LOOK / 4).err();
        let call = Post::call(&home.0, &office().id());
        assert_eq!((third, call.exists()), (Some(SILENT), false));
        // It is being closed at this moment: the new one takes its place.
        let dir = home.0.clone();
        let fourth = thread::spawn(move || enter(&dir, office(), false, wait).is_ok());
        thread::sleep(LOOK / 4);
        drop(first);
        assert!(fourth.join().unwrap());
    }
    #[test]
    fn a_window_whose_computer_has_moved_is_found_at_the_new_address() {
        let home = Home::new("moved");
        let (mut a, _) = App::new();
        let own = enter(&home.0, office(), false, LOOK).ok().unwrap();
        let _ = a.ssh_enter(own);
        let mut new = office();
        new.host = "192.168.1.30".into();
        let moves = |a: &mut App, to: &Profile| {
            a.ssh.own.as_mut().unwrap().profile = to.clone();
            let _ = a.ssh_moved();
        };
        let free = |p: Profile| enter(&home.0, p, false, LOOK / 8).err();
        moves(&mut a, &new);
        assert_eq!((free(new.clone()), free(office())), (Some(SILENT), None));
        // Somebody else is at the address: both windows stay what they are.
        let other = enter(&home.0, office(), false, LOOK).ok().unwrap();
        moves(&mut a, &office());
        drop(other);
        assert_eq!((free(new), free(office())), (Some(SILENT), None));
    }
    #[test]
    fn a_field_that_lets_go_of_the_caret_does_not_end_the_connecting() {
        let home = Home::new("escape");
        let (mut a, _) = App::new();
        let own = enter(&home.0, office(), false, LOOK).ok().unwrap();
        let _ = a.ssh_enter(own);
        let tries = a.ssh.generation;
        assert!(a.arriving());
        let _ = a.update(Msg::Mild(Box::new(Msg::Escape)));
        assert_eq!(a.ssh.generation, tries);
        let _ = a.update(Msg::Escape);
        assert_ne!(a.ssh.generation, tries);
    }
    /// It still shows what was written there, and it comes along when it is called.
    #[test]
    fn a_window_from_before_a_correction_is_called_and_no_second_one_opens() {
        let home = Home::new("former");
        let wait = LOOK * 10;
        let first = enter(&home.0, office(), false, wait).ok().unwrap();
        let new = Profile {
            host: "192.168.1.30".into(),
            before: vec!["deniz@ofis:22".into(), office().id()],
            ..office()
        };
        let (dir, to) = (home.0.clone(), new.clone());
        let second = thread::spawn(move || enter(&dir, to, true, wait).err());
        let call = Post::call(&home.0, &office().id());
        let since = Instant::now();
        while answer(&call).is_none_or(|projects| !projects) {
            assert!(since.elapsed() < wait, "nobody called");
            thread::sleep(LOOK / 20)
        }
        assert_eq!(second.join().unwrap(), Some(CALLED));
        // Nobody answers: that is told, and the call does not stay.
        let third = enter(&home.0, new.clone(), false, LOOK / 4).err();
        assert_eq!((third, call.exists()), (Some(SILENT), false));
        // With a window at the new address, that one is meant.
        let other = Profile {
            before: Vec::new(),
            ..new.clone()
        };
        let other = enter(&home.0, other, false, wait).ok().unwrap();
        let call = Post::call(&home.0, &new.id());
        let (dir, to) = (home.0.clone(), new.clone());
        let fourth = thread::spawn(move || enter(&dir, to, false, wait).err());
        while answer(&call).is_none() {
            assert!(since.elapsed() < wait * 2, "nobody called");
            thread::sleep(LOOK / 20)
        }
        assert_eq!(fourth.join().unwrap(), Some(CALLED));
        drop((first, other));
        assert!(enter(&home.0, new, false, wait).is_ok());
    }
    /// Whether the task leads to the start of another window.
    fn opens(task: Task<Msg>) -> bool {
        use iced::futures::StreamExt;
        use iced_runtime::{Action, task::into_stream};
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let mut stream = into_stream(task).unwrap();
        let opened = async {
            while let Some(action) = stream.next().await {
                if let Action::Output(Msg::Ssh(ui)) = action
                    && matches!(*ui, Ui::Opened(..))
                {
                    return true;
                }
            }
            false
        };
        runtime.block_on(async {
            let opened = tokio::time::timeout(LOOK * 5, opened);
            opened.await.unwrap_or(false)
        })
    }
    /// A window listens for calls without an end, and nothing may wait for that.
    #[test]
    fn a_new_computer_gets_its_window_while_this_one_moves() {
        let home = Home::new("moves");
        let (mut a, _) = App::new();
        let own = enter(&home.0, office(), false, LOOK).ok().unwrap();
        let _ = a.ssh_enter(own);
        a.ssh.abort();
        let mut new = office();
        new.host = "192.168.1.30".into();
        // The new address is taken at first, and free later.
        let other = enter(&home.0, new.clone(), false, LOOK).ok().unwrap();
        let _ = a.update(message(Ui::Edit(office())));
        let _ = a.update(message(Ui::Field(super::super::HOST, new.host.clone())));
        let _ = a.update(message(Ui::Save));
        drop(other);
        let home_pc = Profile {
            host: "ev".into(),
            ..office()
        };
        let task = a.ssh_chosen(home_pc, serde_json::json!([]));
        assert!(opens(task));
        assert_eq!(enter(&home.0, new, false, LOOK / 8).err(), Some(SILENT));
    }
    /// The address was corrected, so the window listens at a new place from now on.
    #[test]
    fn the_other_chats_are_asked_for_although_the_window_listens_on() {
        use iced::futures::StreamExt;
        use iced_runtime::{Action, task::into_stream};
        let home = Home::new("listens");
        let (mut a, _) = App::new();
        let own = enter(&home.0, office(), false, LOOK).ok().unwrap();
        let _ = a.ssh_enter(own);
        a.ssh.abort();
        a.ssh.edit = Some(office().id());
        a.ssh.form.host = "192.168.1.30".into();
        a.ssh.hello = json!({"projects":[{"id":"not","dir":"/notlar"}],"features":["chats"]});
        a.ssh.candidate = Some(Pipe::to(|_| Ok(json!({}))));
        let data = json!({"dir":"/notlar","providers":[],"list":{"sessions":[]}});
        let turn = a.ssh.generation;
        let task = a.ssh_event(Ui::Selected(turn, "not".into(), Ok(data)));
        let own = a.ssh.own.as_ref().unwrap();
        assert!(own.post.as_ref().unwrap().id.contains("192.168.1.30"));
        let listed = |action: &Action<Msg>| {
            matches!(action, Action::Output(Msg::Ssh(ui))
                if matches!(&**ui, Ui::Chats(chats::Event::Listed(..))))
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let heard = runtime.block_on(async {
            let mut stream = into_stream(task).unwrap();
            let hears = async {
                while let Some(action) = stream.next().await {
                    if listed(&action) {
                        return true;
                    }
                }
                false
            };
            tokio::time::timeout(PATIENCE, hears).await
        });
        assert_eq!(heard, Ok(true));
    }
}
