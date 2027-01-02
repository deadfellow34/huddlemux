//! The menu at the name of the project: the projects of the computer in view, a field that
//! finds one of them or takes the path of another folder, and what else there is to do with
//! that computer. The chat in view stays until the chosen project is there.
use super::{
    computers::folder,
    folders::MEANS,
    once::{self, Order},
    *,
};
use crate::{
    fit,
    kit::{Look, field, notice, press, searching},
    layer::focusable,
    layout::ROW,
    navigation::{card, entry},
    theme::{Ink, control},
    view::{El, icon, line, small},
};
use huddlemux_core::{editors::plain, remote::folders::PATHS};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    advanced::widget::Id,
    widget::{Column, button, column, container, row, tooltip},
};

const FIELD: &str = "places-field";
const WIDTH: f32 = 340.;
/// More projects are found by their name.
const SHOWN: usize = 40;

/// Where the name was pressed, so that the menu stands there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    List,
    Head,
    Start,
}
impl Anchor {
    pub(crate) fn name(self) -> Id {
        Id::new(match self {
            Self::List => "places-list",
            Self::Head => "places-head",
            Self::Start => "places-start",
        })
    }
}
/// A folder that is not open yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Path(String),
    /// One of the list of closed folders, by its id there, and its name.
    Closed(String, String),
}
#[derive(Clone)]
pub enum Act {
    Open(Anchor),
    Query(String),
    /// What Enter does: the first project that is found, or the folder that was typed.
    Enter,
    /// Shows the last chat of a project, or a new one where there is none.
    Go(String),
    /// Begins a chat in it.
    Begin(String),
    Wish(Wish),
    Sure(bool),
    Stop,
    Told(u64, Result<Value, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        message(Ui::Places(act))
    }
}
#[derive(Default)]
pub(crate) struct Places {
    query: String,
    doubt: Option<Wish>,
    stop: Option<Cancel>,
    turn: u64,
    error: String,
}
impl Places {
    /// Nobody waits for the folder any more.
    fn rest(&mut self) {
        self.turn += 1;
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Release)
        }
        self.doubt = None;
        self.error.clear()
    }
}

/// How the field begins for a path. One more Enter must not open everything there.
fn only_home(typed: &str) -> bool {
    typed.trim_end_matches(['/', '\\']) == "~"
}
impl App {
    pub(super) fn places_act(&mut self, act: Act) -> Task<Msg> {
        let s = &mut self.ssh.places;
        match act {
            Act::Open(anchor) => return self.open_places(anchor),
            Act::Query(text) => {
                s.query = text
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(4096)
                    .collect();
                s.error.clear();
                s.doubt = None
            }
            Act::Enter => {
                let typed = s.query.trim().to_owned();
                if only_home(&typed) {
                    return Task::none();
                }
                if once::path_like(&typed) {
                    return self.places_act(Act::Wish(Wish::Path(typed)));
                }
                if let Some((id, _)) = self.found_places().into_iter().next() {
                    return self.places_act(Act::Go(id));
                }
            }
            Act::Go(project) => {
                self.projects = false;
                return self.ssh_go(&project, false);
            }
            Act::Begin(project) => {
                self.projects = false;
                return self.ssh_go(&project, true);
            }
            Act::Wish(wish) if self.ssh.folders.agreed() => return self.open_folder(wish),
            Act::Wish(wish) => {
                s.error.clear();
                s.doubt = Some(wish)
            }
            Act::Sure(yes) => {
                if let Some(wish) = s.doubt.take().filter(|_| yes) {
                    self.ssh.folders.agree();
                    return self.open_folder(wish);
                }
            }
            Act::Stop => s.rest(),
            Act::Told(turn, answer) if turn == s.turn => return self.folder_told(answer),
            Act::Told(..) => {}
        }
        Task::none()
    }
    /// The same press closes it again.
    pub(crate) fn open_places(&mut self, anchor: Anchor) -> Task<Msg> {
        self.menu = None;
        self.close_popup();
        self.projects = !self.projects;
        if !self.projects {
            return Task::none();
        }
        let s = &mut self.ssh.places;
        s.rest();
        s.query.clear();
        self.popup_at = None;
        let place = crate::beside::find(anchor.name()).map(Msg::PopupAt);
        Task::batch([place, operation::focus(FIELD)])
    }
    fn open_folder(&mut self, wish: Wish) -> Task<Msg> {
        let Some(profile) = self.ssh_link().map(|l| l.profile.clone()) else {
            return Task::none();
        };
        let s = &mut self.ssh.places;
        if s.stop.is_some() {
            return Task::none();
        }
        s.rest();
        let stop = Cancel::default();
        s.stop = Some(stop.clone());
        let turn = s.turn;
        let order = match wish {
            Wish::Path(path) => Order::Path(path),
            Wish::Closed(id, _) => Order::Allow(vec![id]),
        };
        // The answer names every folder of the order's list; ours is the one that is wanted.
        let wanted = match &order {
            Order::Allow(ids) => ids.first().cloned(),
            _ => None,
        };
        blocking(
            move || once::run(&profile, &order, &stop).and_then(|v| opened(&v, wanted.as_deref())),
            move |r| Act::Told(turn, r).into(),
        )
    }
    fn folder_told(&mut self, answer: Result<Value, String>) -> Task<Msg> {
        let s = &mut self.ssh.places;
        s.stop = None;
        match answer {
            Ok(id) => {
                let project = id.as_str().unwrap_or_default().to_owned();
                self.projects = false;
                self.ssh_go(&project, false)
            }
            Err(e) => {
                s.error = e;
                Task::none()
            }
        }
    }
    /// Goes to a project of the computer in view, on a connection of its own.
    fn ssh_go(&mut self, project: &str, begin: bool) -> Task<Msg> {
        let Some(link) = self.ssh_link() else {
            return Task::none();
        };
        let mut profile = link.profile.clone();
        profile.last = project.to_owned();
        let space = format!("{}#{project}", profile.id());
        let there = |t: &&Tab| t.ssh.as_ref().is_some_and(|s| s.space == space);
        let link = self.ssh.links.get(&space).filter(|l| !l.pipe.closed());
        if let Some(link) = link {
            let last = self.tabs.iter().rev().filter(there);
            let mut last = last.filter(|t| !begin || t.welcome());
            if let Some(id) = last.next().map(|t| t.id) {
                return self.update(Msg::Focus(id));
            }
            let conn = link.first_assistant();
            let id = self.ssh_tab(&space, conn, None);
            return self.update(Msg::Focus(id));
        }
        self.ssh_reach(profile, None, None)
    }
    /// The open projects of the computer: the one in view first, then those used last.
    fn far_projects(&self) -> Vec<(String, String)> {
        let Some(link) = self.ssh_link() else {
            return Vec::new();
        };
        let mut all = vec![(link.root.clone(), link.dir.clone())];
        let shelves = self.shelves();
        let used = shelves.iter().map(|s| (s.project.clone(), s.dir.clone()));
        let others = self.ssh.chats.of.get(&link.profile.id());
        let told = others.into_iter().flat_map(|o| o.projects.iter().cloned());
        for (id, dir) in used.chain(told) {
            if !all.iter().any(|(known, _)| *known == id) {
                all.push((id, dir))
            }
        }
        all
    }
    /// Those whose name or place has the words of the field.
    fn found_places(&self) -> Vec<(String, String)> {
        let words = crate::seek::plain(self.ssh.places.query.trim());
        let mut all = self.far_projects();
        all.retain(|(_, dir)| crate::seek::plain(dir).contains(&words));
        all
    }
    /// None while no other computer is in view.
    pub(crate) fn places_menu(&self, c: Ink) -> Option<El<'_>> {
        let link = self.ssh_link()?;
        let s = &self.ssh.places;
        let typed = s.query.trim();
        let input = field("Proje ara veya klasör yolu yaz", &s.query)
            .id(FIELD)
            .on_input(|text| Act::Query(text).into())
            .on_submit(Act::Enter.into());
        let mut items = Column::new().spacing(1);
        if once::path_like(typed) {
            items = items.push(self.path_row(link, typed, c))
        } else {
            items = self.project_rows(items, link, c)
        }
        let items = items.push(line(c)).push(self.computers(c));
        let top = self.popup_at.map_or(0., |at| at.y + at.height);
        let list = crate::kit::scroll(items)
            .id(crate::navigation::MENU_LIST)
            .height(iced::Length::Shrink);
        let room = (self.height - top - 90.).max(4. * ROW);
        let list = container(list).max_height(room);
        let body = column![searching(input, c), self.place_state(c), list].spacing(6);
        Some(crate::beside::beside(card(body, WIDTH, c), self.popup_at))
    }
    fn project_rows<'a>(
        &'a self,
        mut items: Column<'a, Msg>,
        link: &'a Link,
        c: Ink,
    ) -> Column<'a, Msg> {
        let found = self.found_places();
        if found.is_empty() {
            let none = small("Bu adda açık proje yok.", c.muted);
            items = items.push(container(none).padding([8, 10]))
        }
        let shelves = self.shelves();
        for (id, dir) in found.into_iter().take(SHOWN) {
            let shelf = shelves.iter().find(|s| s.project == id);
            let chats = shelf.map_or(0, |s| s.chats.len());
            let current = id == link.root;
            items = items.push(place_row(&dir, chats, current, Act::Go(id).into(), c))
        }
        let words = crate::seek::plain(self.ssh.places.query.trim());
        let computer = link.profile.id();
        let closed = self.ssh.folders.closed_names(&computer);
        let closed = closed.filter(|(_, dir)| crate::seek::plain(dir).contains(&words));
        let closed: Vec<_> = closed.take(SHOWN).collect();
        if !closed.is_empty() {
            items = items.push(crate::sidebar::heading("Sohbeti olan diğer klasörler", c));
            for (id, dir) in closed {
                let wish = Wish::Closed(id.to_owned(), dir.to_owned());
                items = items.push(place_row(dir, 0, false, Act::Wish(wish).into(), c))
            }
        }
        let begin = Act::Query("~/".into()).into();
        items.push(entry(
            "folder-plus",
            "Yolunu yazarak klasör aç…",
            begin,
            false,
            c,
        ))
    }
    fn path_row<'a>(&self, link: &Link, typed: &str, c: Ink) -> El<'a> {
        if !link.knows(PATHS) {
            let words =
                "Yolunu yazarak klasör açmak için uzak bilgisayardaki Huddlemux’u güncelle.";
            return container(small(words, c.muted)).padding([8, 10]).into();
        }
        if only_home(typed) {
            let words = "Klasörün yolunu yaz, örneğin ~/projeler/site";
            return container(small(words, c.muted)).padding([8, 10]).into();
        }
        let msg = Act::Wish(Wish::Path(typed.to_owned())).into();
        entry("folder-plus", "Bu klasörü aç", msg, false, c)
    }
    /// The question before a folder is opened, that it is being opened, and why it was not.
    fn place_state(&self, c: Ink) -> Option<El<'_>> {
        let s = &self.ssh.places;
        let act = |title, look, act: Act| press(title, look, Some(act.into()));
        if s.stop.is_some() {
            let words = container(small("Klasör açılıyor…", c.muted)).width(Fill);
            let stop = act("Vazgeç", Look::Outline, Act::Stop);
            let line = row![words, stop].spacing(8).align_y(Center);
            return Some(line.padding(Padding::ZERO.left(10)).into());
        }
        if let Some(wish) = &s.doubt {
            let (Wish::Path(dir) | Wish::Closed(_, dir)) = wish;
            let what = format!("“{}” açılsın mı?", clean(folder(dir)));
            let acts = row![
                act("Vazgeç", Look::Outline, Act::Sure(false)),
                act("Aç", Look::Primary, Act::Sure(true))
            ];
            let asked = notice("shield", c.gold, format!("{what} {MEANS}"), c);
            let acts = container(acts.spacing(8)).align_right(Fill);
            return Some(column![asked, acts].spacing(8).into());
        }
        (!s.error.is_empty()).then(|| notice("warn", c.gold, s.error.as_str(), c))
    }
}
/// The project that was opened by an order, out of its answer.
fn opened(v: &Value, wanted: Option<&str>) -> Result<Value, String> {
    let ours = |f: &&Value| wanted.is_none_or(|id| f["id"] == id);
    let one = items(&v["folders"]).iter().find(ours);
    let project = one.map(|f| get(f, "project")).filter(|id| safe_id(id));
    let none = "Klasör açılamadı. Listeyi yenileyip yeniden dene.";
    project.map(Value::from).ok_or_else(|| none.into())
}
fn place_row<'a>(dir: &str, chats: usize, current: bool, msg: Msg, c: Ink) -> El<'a> {
    let dir = plain(&clean(dir));
    let name = fit::raw(folder(&dir).to_owned()).width(Fill).color(c.fg);
    let count = match chats {
        0 => String::new(),
        n => n.to_string(),
    };
    let face = row![icon("folder", c.muted), name, small(count, c.muted)]
        .spacing(10)
        .align_y(Center)
        .height(Fill);
    let face = button(face)
        .width(Fill)
        .height(ROW)
        .padding([0, 10])
        .style(move |t, s| control(t, s, current))
        .on_press(msg.clone());
    crate::kit::tip(focusable(face.into(), msg), dir, tooltip::Position::Right)
}
impl Link {
    /// The assistant for a new chat there.
    fn first_assistant(&self) -> Connection {
        let mut all = items(&self.providers).iter();
        let one = all.find(|p| p["installed"] == true);
        one.and_then(|p| provider(&get(p, "bin")))
            .unwrap_or(Connection::Codex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_home_is_not_one_enter_away() {
        let mut a = App::new().0;
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        a.ssh.folders.agree();
        for typed in ["~/", "~", " ~// "] {
            a.ssh.places.query = typed.into();
            let _ = a.places_act(Act::Enter);
            assert!(
                a.ssh.places.stop.is_none() && a.ssh.places.error.is_empty(),
                "{typed}"
            );
        }
        assert!(!only_home("~/projeler") && !only_home("/"));
    }
    #[test]
    fn a_project_is_found_by_every_letter_of_turkish() {
        let mut a = App::new().0;
        a.far("Ofis", "/srv/proje".into());
        for (dir, query) in [("/srv/İş takibi", "iş"), ("/srv/IŞIK", "ışık")] {
            let links = a.ssh.links.values_mut();
            links.for_each(|link| link.dir = dir.into());
            a.ssh.places.query = query.into();
            let found = a.found_places();
            assert!(found.iter().any(|(_, at)| at == dir), "{query}: {found:?}");
            a.ssh.places.query = "yok".into();
            assert!(a.found_places().is_empty());
        }
    }
}
