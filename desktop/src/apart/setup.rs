//! What makes a new copy of the project ready, such as `npm ci`: a copy holds
//! only what Git knows, and the local files of along.rs. The command It runs beside the first message, in the
//! panel of the tasks, and asks once before it runs for the first time.
use super::Act;
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking, focus},
    dialog::Dialog,
    kit::{Look, field, labelled, press},
    layer::take,
    permit::shell_sign,
    reader::space_of,
    theme::Ink,
    view::{El, glyph, small},
};
use huddlemux_core::jobs::{Plan, shell_refuses};
use iced::{
    Task,
    widget::{Column, row},
};
use std::path::{Path, PathBuf};

const FIELD: &str = "setup-command";
/// Projects that have such a command.
pub(crate) const KEPT: usize = 60;
/// Files that tell which program brings what the project needs.
const TELLING: [(&str, &str); 10] = [
    ("pnpm-lock.yaml", "pnpm install"),
    ("yarn.lock", "yarn install"),
    ("bun.lock", "bun install"),
    ("bun.lockb", "bun install"),
    ("package-lock.json", "npm ci"),
    ("uv.lock", "uv sync"),
    ("poetry.lock", "poetry install"),
    ("Gemfile.lock", "bundle install"),
    ("composer.lock", "composer install"),
    ("package.json", "npm install"),
];

#[derive(Clone, Debug)]
pub enum Set {
    Open,
    /// What the files of the project suggest.
    Found(PathBuf, String),
    Text(String),
    /// A local file comes along from now on, or it does not.
    Pick(String),
    Keep,
    Drop,
    Leave,
}
impl From<Set> for Msg {
    fn from(set: Set) -> Self {
        Act::Setup(set).into()
    }
}
/// The form.
pub(crate) struct Form {
    home: PathBuf,
    text: String,
    wrong: Option<String>,
    /// The folder whose local files are offered, and those that come along.
    dir: PathBuf,
    picked: Vec<String>,
}
fn suggested(home: &Path) -> String {
    // Of a project on another computer the list of its files is kept here.
    let far = space_of(home).map(crate::fast_cache::load_files);
    let known = far.map(|list| list.map_or_else(Vec::new, |(_, files)| files.paths.to_vec()));
    let there = |(file, _): &&(&str, &str)| match &known {
        Some(names) => names.iter().any(|name| **name == **file),
        None => home.join(file).is_file(),
    };
    let found = TELLING.iter().find(there);
    found.map_or(String::new(), |(_, line)| (*line).into())
}
/// Why the command cannot be kept.
fn wrong(home: &Path, line: &str) -> Option<String> {
    if space_of(home).is_some() {
        // Whether the program is there, only the other computer knows.
        let shell = line.trim_start().starts_with('!');
        return shell_refuses(line).filter(|_| !shell).map(Into::into);
    }
    let plan = match Plan::new(home, line) {
        Ok(plan) => plan,
        Err(why) => return Some(why),
    };
    let sign = shell_sign(&plan)?;
    Some(match shell_refuses(line) {
        Some(why) => {
            format!("Komut kabuk açılmadan çalışır, {sign} işareti bir işlem yapmaz. {why}")
        }
        None => format!(
            "Komut kabuk açılmadan çalışır, {sign} işareti bir işlem yapmaz. Tek bir komut yaz ya da kabukta çalışması için başına ! koy."
        ),
    })
}

impl App {
    /// The command of the project that this folder belongs to.
    pub(crate) fn setup_of(&self, dir: &Path) -> Option<&str> {
        let home = self.home_of(dir);
        let mut all = self.prefs.setup.iter();
        all.find(|(of, _)| of == home).map(|(_, line)| &**line)
    }
    pub(super) fn setup_act(&mut self, set: Set) -> Task<Msg> {
        if let Set::Open = set {
            self.menu = None;
            let dir = self.chat_ground(self.current());
            let home = self.home_of(&dir).to_owned();
            let picked = self.picked(&dir).to_vec();
            let text = self.setup_of(&home).unwrap_or_default().to_owned();
            let look = text.is_empty().then(|| {
                let home = home.clone();
                let found = move || (suggested(&home), home);
                blocking(found, |(line, home)| Set::Found(home, line).into())
            });
            self.apart.setup = Some(Form {
                home,
                text,
                wrong: None,
                dir,
                picked,
            });
            return Task::batch([take(FIELD), look.unwrap_or_else(Task::none)]);
        }
        let Some(form) = &mut self.apart.setup else {
            return Task::none();
        };
        match set {
            Set::Open => {}
            Set::Found(home, line) => {
                if form.home == home && form.text.is_empty() {
                    form.text = line
                }
            }
            Set::Text(text) => (form.text, form.wrong) = (text, None),
            Set::Pick(name) => match form.picked.iter().position(|one| *one == name) {
                Some(at) => drop(form.picked.remove(at)),
                None => form.picked.push(name),
            },
            Set::Leave => {
                self.apart.setup = None;
                return focus();
            }
            Set::Keep => {
                let line = form.text.trim().to_owned();
                // Without a command the choice of files can still be kept.
                let line = Some(line).filter(|line| !line.is_empty());
                form.wrong = line.as_deref().and_then(|line| wrong(&form.home, line));
                if form.wrong.is_none() {
                    return self.keep_setup(line);
                }
            }
            Set::Drop => return self.keep_setup(None),
        }
        Task::none()
    }
    fn keep_setup(&mut self, line: Option<String>) -> Task<Msg> {
        let Some(Form { home, picked, .. }) = self.apart.setup.take() else {
            return Task::none();
        };
        self.keep_along(&home, picked);
        let all = &mut self.prefs.setup;
        all.retain(|(of, _)| *of != home);
        if let Some(line) = line {
            all.push((home, line));
            let more = all.len().saturating_sub(KEPT);
            all.drain(..more);
        }
        Task::batch([focus(), self.save()])
    }
    /// Starts it in the copy that the chat in view has just got.
    pub(super) fn set_up(&mut self) -> Task<Msg> {
        match self.setup_of(&self.chat_ground(self.current())) {
            Some(line) => self.work(format!("/run {line}")),
            None => Task::none(),
        }
    }
    /// The project, when this is its command and runs in one of its copies.
    pub(crate) fn sets_up(&self, plan: &Plan) -> Option<PathBuf> {
        let home = self.home_of(plan.dir());
        let own = home != plan.dir() && self.setup_of(home) == Some(&*plan.line);
        own.then(|| home.to_owned())
    }
    pub(crate) fn setup_form(&self, c: Ink) -> Option<El<'_>> {
        let form = self.apart.setup.as_ref()?;
        let what = "Yeni kopyada yalnızca Git’in izlediği dosyalar olur. Komut kopya hazır olunca Görevler panelinde çalışır, sohbet onu beklemeden başlar.";
        let files = self.local_files(&form.dir, &form.picked, c);
        let line = field("npm ci", &form.text)
            .id(FIELD)
            .font(crate::theme::mono())
            .on_input(|text| Set::Text(text).into())
            .on_submit(Set::Keep.into());
        let kept = self.setup_of(&form.home).is_some();
        let drop = kept.then(|| press("Komutu kaldır", Look::Remove, Some(Set::Drop.into())));
        let ready = !form.text.trim().is_empty() || files.is_some();
        let keep = press("Kaydet", Look::Primary, ready.then(|| Set::Keep.into()));
        let leave = press("Vazgeç", Look::Outline, Some(Set::Leave.into()));
        let body = Column::new()
            .push(text(what).size(13.5).line_height(1.5).color(c.fg))
            .push(labelled("Komut", line, form.wrong.as_deref(), c))
            .push(files)
            .push(small(self.told_dir(&form.home), c.muted));
        let dialog = Dialog {
            sign: glyph("shell", c.muted, 18.),
            title: "Yeni kopyaların hazırlığı".into(),
            body,
            bar: row![drop, leave, keep],
            width: 520.,
            leave: Set::Leave.into(),
        };
        Some(self.dialog(dialog, c))
    }
}
