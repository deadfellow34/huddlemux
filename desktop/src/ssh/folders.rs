//! The folders of a computer that have chats and are not open for Ortak yet. The
//! connection itself neither names nor opens them. Only a press leads to a second
//! command over SSH (once.rs), which a key that is restricted over there cannot give.
use super::{
    chats::{tells, version},
    computers::folder,
    once::{self, Order},
    *,
};
use crate::{
    fit,
    kit::{Look, heading, notice, press, sheet},
    navigation::entry,
    sidebar::order::when,
    theme::Ink,
    view::{El, glyph, small},
};
use huddlemux_core::{editors::plain, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    widget::{Row, column, container, row},
};

/// More than any host sends.
const MOST: usize = 256;
const UNREAD: &str = "Klasör listesi okunamadı. Yeniden dene.";
pub(super) const MEANS: &str = "Bu hesaba SSH ile Huddlemux’tan giren her cihaz oradaki sohbetleri görür ve yazmayı açarsa asistan çalıştırabilir. Geri almak için orada, klasörde huddlemux remote remove çalıştır.";

struct Folder {
    id: String,
    /// As it was sent, to be compared.
    dir: String,
    chats: u64,
    last: i64,
    /// Its id for the connection once it is open.
    project: Option<String>,
}
impl Folder {
    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            id: Some(get(v, "id")).filter(|id| once::sound(id))?,
            dir: v["dir"].as_str().filter(|dir| !dir.is_empty())?.into(),
            chats: number(v, "chats"),
            last: v["last"].as_i64()?,
            project: Some(get(v, "project")).filter(|id| safe_id(id)),
        })
    }
}
fn list(v: &Value) -> Result<Vec<Folder>, String> {
    let rows = v["folders"].as_array().ok_or(UNREAD)?;
    Ok(rows.iter().take(MOST).filter_map(Folder::read).collect())
}
#[derive(Default)]
pub struct Folders {
    /// The computer that was looked at, and what it has. None before the first look.
    of: String,
    all: Option<Vec<Folder>>,
    /// The command that runs, None while there is none.
    stop: Option<Cancel>,
    turn: u64,
    /// The folders that are opened by it. It only looks when there are none.
    opens: Vec<String>,
    /// These are opened after a yes. In this window it is given once.
    doubt: Vec<String>,
    sure: bool,
    /// Look when the computer is reached. The press was in the list of chats.
    soon: bool,
    error: String,
}
#[derive(Clone)]
pub enum Event {
    /// From the list of chats to the projects, to look there.
    Come,
    Look,
    Stop,
    Ask(Vec<String>),
    Sure(bool),
    Told(u64, Result<Value, String>),
}
impl Folders {
    /// Nobody waits any more. What was found stays.
    pub(super) fn rest(&mut self) {
        self.turn += 1;
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Release)
        }
        self.opens.clear();
        self.doubt.clear();
        self.error.clear();
        self.soon = false
    }
    /// Says no to what is asked, if something is.
    pub(crate) fn unask(&mut self) -> bool {
        !std::mem::take(&mut self.doubt).is_empty()
    }
    /// The user has said yes to that once in this window.
    pub(super) fn agreed(&self) -> bool {
        self.sure
    }
    pub(super) fn agree(&mut self) {
        self.sure = true
    }
    /// The closed folders that are known of a computer: the id and the path of each.
    pub(super) fn closed_names(&self, computer: &str) -> impl Iterator<Item = (&str, &str)> {
        let all = self.closed(computer).into_iter().flatten();
        all.map(|f| (f.id.as_str(), f.dir.as_str()))
    }
    fn closed(&self, computer: &str) -> Option<Vec<&Folder>> {
        let all = self.all.as_ref().filter(|_| self.of == computer)?;
        Some(all.iter().filter(|f| f.project.is_none()).collect())
    }
}
/// Folders that are open now stand among the projects without a new connection.
fn join(hello: &mut Value, all: &[Folder]) {
    let Some(projects) = hello["projects"].as_array_mut() else {
        return;
    };
    for f in all.iter().rev() {
        if let Some(id) = &f.project
            && !projects.iter().any(|p| p["id"] == *id)
        {
            projects.insert(0, json!({"id":id,"dir":f.dir}))
        }
    }
}
/// The same with the answer as it came.
#[cfg(all(test, unix))]
pub(super) fn joined(hello: &mut Value, answer: &Value) {
    join(hello, &list(answer).unwrap())
}
impl App {
    pub(super) fn folders_event(&mut self, event: Event) -> Task<Msg> {
        let s = &mut self.ssh;
        match event {
            Event::Come => {
                let Some(link) = self.ssh_link() else {
                    return Task::none();
                };
                let come = self.ssh_event(Ui::Projects(link.profile.clone()));
                self.ssh.folders.soon = self.ssh.testing;
                return come;
            }
            Event::Look => return self.ssh_order(Order::Folders),
            Event::Stop => s.folders.rest(),
            Event::Ask(ids) if s.folders.sure => return self.ssh_order(Order::Allow(ids)),
            Event::Ask(ids) => s.folders.doubt = ids,
            Event::Sure(false) => s.folders.doubt.clear(),
            Event::Sure(true) => {
                let ids = std::mem::take(&mut s.folders.doubt);
                if !ids.is_empty() {
                    s.folders.sure = true;
                    return self.ssh_order(Order::Allow(ids));
                }
            }
            Event::Told(turn, answer) if turn == s.folders.turn => return self.ssh_told(answer),
            Event::Told(..) => {}
        }
        Task::none()
    }
    /// The computer was reached, and the user chooses a project there.
    pub(super) fn ssh_reached(&mut self) -> Task<Msg> {
        let s = &mut self.ssh;
        // Some may have been opened over there in the meantime.
        if s.folders.of == s.form.id() {
            for f in s.folders.all.iter_mut().flatten() {
                let mut projects = items(&s.hello["projects"]).iter();
                let open = projects.find(|p| p["dir"] == f.dir);
                f.project = open.map(|p| get(p, "id"))
            }
        }
        let s = &mut self.ssh;
        let soon = std::mem::take(&mut s.folders.soon);
        // With no folder open there is nothing else to do there.
        let bare = items(&s.hello["projects"]).is_empty();
        match tells(&s.hello) && (soon || bare) {
            true => self.ssh_order(Order::Folders),
            false => Task::none(),
        }
    }
    fn ssh_order(&mut self, order: Order) -> Task<Msg> {
        let s = &mut self.ssh;
        // Only where the computer answers, and one after the other.
        if s.hello.is_null() || s.folders.stop.is_some() {
            return Task::none();
        }
        let profile = s.form.clone();
        let f = &mut s.folders;
        f.rest();
        if f.of != profile.id() {
            f.of = profile.id();
            f.all = None
        }
        if let Order::Allow(ids) = &order {
            f.opens.clone_from(ids)
        }
        let stop = Cancel::default();
        f.stop = Some(stop.clone());
        let turn = f.turn;
        blocking(
            move || once::run(&profile, &order, &stop),
            move |r| message(Ui::Folders(Event::Told(turn, r))),
        )
    }
    fn ssh_told(&mut self, answer: Result<Value, String>) -> Task<Msg> {
        let old = self.old_there();
        let s = &mut self.ssh;
        let f = &mut s.folders;
        f.stop = None;
        let opens = std::mem::take(&mut f.opens);
        let opened = !opens.is_empty();
        let bare = items(&s.hello["projects"]).is_empty();
        let mut only = None;
        match answer.and_then(|v| list(&v)) {
            Ok(all) => {
                join(&mut s.hello, &all);
                if let ([id], true) = (opens.as_slice(), bare) {
                    let new = all.iter().find(|f| f.id == *id);
                    only = new.and_then(|f| f.project.clone())
                }
                f.all = Some(all)
            }
            Err(e) => {
                f.error = match transport::outdated(&e) {
                    true => old,
                    false => e,
                };
                // The list may be an old one. The next press looks anew.
                if opened {
                    f.all = None
                }
            }
        }
        // The only folder of that computer was opened to work in it.
        if let Some(id) = only {
            return self.ssh_event(Ui::Select(id));
        }
        // The list of chats knows the new folders as well.
        let mut links = s.links.iter().filter(|_| opened);
        let link = links.find(|(_, l)| l.profile.id() == f.of && !l.pipe.closed());
        match link.map(|(space, _)| space.clone()) {
            Some(space) => self.ssh_look(&space),
            None => Task::none(),
        }
    }
    /// The last line of the list of chats: that there is more, and the way to it.
    pub(super) fn more_folders<'a>(&self, link: &Link, c: Ink) -> El<'a> {
        let more = self.ssh.folders.closed(&link.profile.id());
        let words = match more.map_or(0, |more| more.len()) {
            // Nobody has looked, or a chat has begun in a new folder since then.
            0 => "Başka klasör aç…".into(),
            n => format!("{n} klasör daha var. Klasör aç…"),
        };
        let come = message(Ui::Folders(Event::Come));
        entry("folder-plus", words, come, false, c)
    }
    /// Below the projects that are open.
    pub(super) fn other_folders(&self, c: Ink) -> El<'_> {
        let s = &self.ssh;
        let f = &s.folders;
        let act = |title, look, event| {
            let free = !s.testing && f.stop.is_none();
            press(title, look, free.then(|| message(Ui::Folders(event))))
        };
        let line = |words: &str, act: Option<El<'static>>| {
            let words = container(small(words.to_owned(), c.muted)).width(Fill);
            row![words, act].spacing(12).align_y(Center)
        };
        let title = heading("Sohbeti olan diğer klasörler", c);
        if !tells(&s.hello) {
            return column![title, line(&self.old_there(), None)]
                .spacing(8)
                .into();
        }
        let closed = f.closed(&s.form.id());
        let looks = f.stop.is_some() && f.opens.is_empty();
        let state = if looks {
            let stop = press(
                "İptal",
                Look::Outline,
                Some(message(Ui::Folders(Event::Stop))),
            );
            let words = "Sohbeti olan klasörler aranıyor. Geçmiş uzunsa biraz sürer.";
            Some(line(words, Some(stop)))
        } else if closed.as_ref().is_some_and(Vec::is_empty) {
            let words = match items(&s.hello["projects"]).is_empty() {
                true => "Orada henüz sohbeti olan bir klasör yok.",
                false => "Sohbeti olan bütün klasörler açık.",
            };
            Some(line(words, None))
        } else if closed.is_none() {
            let look = act("Klasörleri göster", Look::Outline, Event::Look);
            let words = "Açık olmayan klasörlerdeki sohbetler listede görünmez. Hangileri olduğuna buradan bakabilirsin.";
            Some(line(words, Some(look)))
        } else {
            None
        };
        // What was found gets old as long as the window is open.
        let again = (closed.is_some() && f.doubt.is_empty())
            .then(|| act("Yeniden bak", Look::Outline, Event::Look));
        let closed = closed.unwrap_or_default();
        let every = closed.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        let all = (every.len() > 1 && f.doubt.is_empty())
            .then(|| act("Hepsini aç", Look::Outline, Event::Ask(every)));
        let title = row![container(title).width(Fill), again, all];
        let title = title.spacing(8).align_y(Center);
        let error = (!f.error.is_empty()).then(|| notice("warn", c.gold, f.error.as_str(), c));
        let now = time::now();
        let rows = closed.iter().map(|x| self.closed_folder(x, now, c));
        let list = (!closed.is_empty()).then(|| sheet(rows, Padding::from([8, 14]), c));
        column![title, error, state, self.folder_doubt(&closed, c), list]
            .spacing(8)
            .into()
    }
    /// What to do where the program knows only one project at a time.
    fn old_there(&self) -> String {
        let version = version(&self.ssh.hello);
        // The offer to update it stands above.
        let knows = super::work::features(&self.ssh.hello);
        if self.ssh.install.updates(&version, &knows) {
            return "Onu güncelleyince diğer klasörler burada listelenir ve açılır.".into();
        }
        format!(
            "Orada Huddlemux {version} var. Diğer klasörler, orada Huddlemux’u güncelleyince burada listelenir ve açılır. O zamana kadar orada, klasörde huddlemux remote allow çalıştır."
        )
    }
    fn folder_doubt<'a>(&self, closed: &[&Folder], c: Ink) -> Option<El<'a>> {
        let ids = &self.ssh.folders.doubt;
        let what = match ids.as_slice() {
            [] => return None,
            [id] => {
                let one = closed.iter().find(|f| f.id == *id)?;
                format!("“{}” açılsın mı?", clean(folder(&one.dir)))
            }
            all => format!("{} klasör açılsın mı?", all.len()),
        };
        let act = |title, look, yes| {
            let msg = message(Ui::Folders(Event::Sure(yes)));
            press(title, look, Some(msg))
        };
        let acts = Row::new()
            .push(act("Vazgeç", Look::Outline, false))
            .push(act("Aç", Look::Primary, true));
        let acts = container(acts.spacing(8)).align_right(Fill);
        let asked = notice("shield", c.gold, format!("{what} {MEANS}"), c);
        Some(column![asked, acts].spacing(8).into())
    }
    fn closed_folder<'a>(&self, x: &Folder, now: i64, c: Ink) -> El<'a> {
        let f = &self.ssh.folders;
        let dir = plain(&clean(&x.dir));
        let name = fit::own(folder(&dir).to_owned())
            .size(14.)
            .color(c.fg)
            .width(Fill);
        let words = column![name, fit::own(dir).size(12.).color(c.muted).width(Fill)];
        let about = format!("{} sohbet · {}", x.chats, when(x.last, now));
        let opens = f.opens.contains(&x.id);
        let free = f.stop.is_none() && f.doubt.is_empty() && !self.ssh.testing;
        let ask = Event::Ask(vec![x.id.clone()]);
        let open = press(
            if opens { "Açılıyor…" } else { "Aç" },
            Look::Outline,
            free.then(|| message(Ui::Folders(ask))),
        );
        row![
            glyph("folder", c.muted, 18.),
            words.spacing(2).width(Fill),
            small(about, c.muted),
            open
        ]
        .spacing(12)
        .align_y(Center)
        .into()
    }
}

#[cfg(any(test, feature = "visual-test"))]
impl App {
    /// A computer was reached whose Ortak can open folders. `looked`: these were found.
    pub(crate) fn ssh_closed(&mut self, looked: bool) {
        self.ssh_hello();
        self.ssh.hello["version"] = json!("0.12.0");
        self.ssh.hello["features"] = json!(["chats"]);
        self.ssh.testing = false;
        if !looked {
            return;
        }
        let now = time::now();
        let row = |id: u64, dir: &str, chats: u64, days: i64| {
            let last = now - days * time::DAY - 300;
            json!({"id":format!("{id:016x}"),"dir":dir,"chats":chats,"last":last,"open":false,"project":""})
        };
        let folders = json!({"v":1,"folders":[
            row(1, "/home/deniz/projeler/web-sitesi", 31, 0),
            row(2, "/home/deniz/projeler/ortak", 12, 1),
            row(3, "/home/deniz/betikler/yedekleme", 1, 40),
        ]});
        let _ = self.folders_event(Event::Look);
        let turn = self.ssh.folders.turn;
        let _ = self.folders_event(Event::Told(turn, Ok(folders)));
    }
    /// All that were found there are open.
    #[cfg(feature = "visual-test")]
    pub(crate) fn ssh_all_open(&mut self) {
        let f = &mut self.ssh.folders;
        f.rest();
        f.all = Some(Vec::new())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Window;

    fn has(texts: &[String], words: &str) -> bool {
        texts.iter().any(|t| t.contains(words))
    }
    fn at_projects() -> App {
        let mut a = App::new().0;
        a.ssh_saved();
        let ofis = a.ssh.profiles[0].clone();
        let _ = a.ssh_test(Some(ofis), false);
        let _ = a.update(page(Access::Ssh));
        a.ssh.form = a.ssh.profiles[0].clone();
        a
    }
    fn tell(a: &mut App, answer: Result<Value, String>) {
        let turn = a.ssh.folders.turn;
        let _ = a.folders_event(Event::Told(turn, answer));
    }
    /// The folders as the host answers them, with the second one open.
    fn opened() -> Value {
        let id = "b".repeat(24);
        let row = |n: u64, dir: &str, project: &str| json!({"id":format!("{n:016x}"),"dir":dir,"chats":1,"last":1,"project":project});
        json!({"v":1,"folders":[row(1, "/ev/bir", ""), row(2, "/ev/iki", &id)]})
    }

    #[test]
    fn a_folder_of_windows_is_shown_the_way_people_write_it() {
        let mut a = at_projects();
        a.ssh_closed(false);
        let _ = a.folders_event(Event::Look);
        let row = json!({"id":format!("{:016x}", 1),"dir":r"\\?\C:\Users\ali\proje","chats":1,"last":1,"project":""});
        tell(&mut a, Ok(json!({"v":1,"folders":[row]})));
        a.ssh.hello["projects"] = json!([{"id":"c".repeat(24),"dir":r"\\?\C:\Users\ali\kargo"}]);
        let texts = Window::of(iced::Size::new(1000., 1400.)).texts(&a);
        for dir in [r"C:\Users\ali\proje", r"C:\Users\ali\kargo"] {
            assert!(texts.iter().any(|t| t == dir), "{dir}: {texts:?}");
        }
        assert!(!has(&texts, r"\\?\"));
    }
    #[test]
    fn folders_with_chats_are_only_looked_for_after_a_press() {
        let mut a = at_projects();
        let mut w = Window::new();
        a.ssh_closed(false);
        let texts = w.texts(&a);
        assert!(has(&texts, "Sohbeti olan diğer klasörler") && !has(&texts, "web-sitesi"));
        assert!(a.ssh.folders.stop.is_none());
        w.settle_on(&mut a, "Klasörleri göster");
        assert!(a.ssh.folders.stop.is_some());
        assert!(has(&w.texts(&a), "aranıyor"));
        // The open ones can still be chosen, and the look can be given up.
        assert_eq!(w.clicked(&a, "kargo-takip").len(), 1);
        let stop = a.ssh.folders.stop.clone().unwrap();
        w.settle_on(&mut a, "İptal");
        assert!(stop.load(Ordering::Acquire) && !has(&w.texts(&a), "aranıyor"));
    }
    #[test]
    fn a_folder_is_opened_after_one_yes_and_stands_among_the_projects() {
        let mut a = at_projects();
        let mut w = Window::of(iced::Size::new(1000., 1400.));
        a.ssh_closed(true);
        let texts = w.texts(&a);
        for words in ["web-sitesi", "31 sohbet", "12 sohbet · 1g", "Hepsini aç"] {
            assert!(has(&texts, words), "{words}: {texts:?}")
        }
        let ask = |a: &mut App, n: u64| {
            let _ = a.folders_event(Event::Ask(vec![format!("{n:016x}")]));
        };
        ask(&mut a, 1);
        let texts = w.texts(&a);
        assert!(has(&texts, "“web-sitesi” açılsın mı?") && has(&texts, "huddlemux remote remove"));
        assert!(a.ssh.folders.stop.is_none(), "not before the yes");
        // Escape is a no.
        let _ = a.update(Msg::Escape);
        assert!(a.ssh.folders.doubt.is_empty() && a.page == Page::Remote);
        ask(&mut a, 2);
        let _ = a.folders_event(Event::Sure(true));
        assert!(has(&w.texts(&a), "Açılıyor…"));
        tell(&mut a, Ok(opened()));
        let projects = items(&a.ssh.hello["projects"]);
        assert_eq!(
            (projects.len(), &projects[0]["dir"]),
            (4, &json!("/ev/iki"))
        );
        let sent = w.clicked(&a, "iki");
        assert!(matches!(sent.as_slice(), [Msg::Ssh(ui)]
            if matches!(&**ui, Ui::Select(id) if *id == "b".repeat(24))));
        // The next one is not asked for again.
        ask(&mut a, 1);
        assert!(a.ssh.folders.doubt.is_empty() && a.ssh.folders.stop.is_some());
        tell(&mut a, Err("Olmadı.".into()));
        let texts = w.texts(&a);
        assert!(has(&texts, "Olmadı.") && has(&texts, "Klasörleri göster"));
    }
    #[test]
    fn a_computer_with_no_open_folder_is_looked_through_at_once() {
        let mut a = at_projects();
        let mut w = Window::of(iced::Size::new(1000., 1400.));
        a.ssh_closed(false);
        a.ssh.hello["projects"] = json!([]);
        let _ = a.ssh_reached();
        assert!(a.ssh.folders.stop.is_some());
        let texts = w.texts(&a);
        assert!(has(&texts, "henüz açık bir klasör yok") && has(&texts, "aranıyor"));
        tell(
            &mut a,
            Ok(json!({"v":1,"folders":[
                {"id":format!("{:016x}", 2),"dir":"/ev/iki","chats":1,"last":1,"project":""}
            ]})),
        );
        // One press and one yes lead into the only folder.
        a.ssh.candidate = Some(Pipe::to(|_| Err("Yok.".into())));
        w.click(&mut a, "Aç");
        assert!(has(&w.texts(&a), "“iki” açılsın mı?") && !a.ssh.testing);
        let _ = a.folders_event(Event::Sure(true));
        tell(&mut a, Ok(opened()));
        assert!(a.ssh.testing && has(&w.texts(&a), "Proje açılıyor…"));
        // Where nobody has ever written, there is nothing to open from here.
        a.ssh.testing = false;
        a.ssh.hello["projects"] = json!([]);
        a.ssh.folders.all = None;
        let _ = a.ssh_reached();
        tell(&mut a, Ok(json!({"v":1,"folders":[]})));
        let texts = w.texts(&a);
        assert!(has(&texts, "henüz sohbeti olan bir klasör yok") && has(&texts, "huddlemux ssh"));
    }
    #[test]
    fn an_older_program_is_named_and_not_asked() {
        let mut a = at_projects();
        a.ssh_hello();
        let texts = Window::new().texts(&a);
        assert!(has(&texts, "Orada Huddlemux 0.9.3 var.") && has(&texts, "huddlemux remote allow"));
        assert!(!has(&texts, "Klasörleri göster"));
        a.ssh.folders.soon = true;
        let _ = a.ssh_reached();
        assert!(a.ssh.folders.stop.is_none());
    }
    #[test]
    fn the_list_of_chats_ends_with_the_way_to_more_folders() {
        let mut a = App::new().0;
        a.left = true;
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        let mut w = Window::new();
        w.settle_on(&mut a, "Başka klasör aç…");
        assert!(a.ssh.testing && a.ssh.folders.soon && a.page == Page::Remote);
        // It looks at once: the press has said so.
        a.ssh_closed(false);
        let _ = a.ssh_reached();
        assert!(a.ssh.folders.stop.is_some());
        tell(&mut a, Ok(opened()));
        a.page = Page::Chat;
        assert!(has(&w.texts(&a), "1 klasör daha var. Klasör aç…"));
        a.ssh.hello["projects"] = json!([{"id":"x","dir":"/ev/bir"},{"id":"y","dir":"/ev/iki"}]);
        let _ = a.ssh_reached();
        let texts = w.texts(&a);
        assert!(!has(&texts, "Klasör aç…") && has(&texts, "Başka klasör aç…"));
        // A chat that begins in a new folder later is found by another look.
        (a.page, a.ssh.access) = (Page::Remote, Access::Ssh);
        assert!(has(&w.texts(&a), "Sohbeti olan bütün klasörler açık."));
        w.settle_on(&mut a, "Yeniden bak");
        assert!(a.ssh.folders.stop.is_some());
        tell(&mut a, Ok(opened()));
        assert!(has(&w.texts(&a), "1 sohbet"));
    }
}
