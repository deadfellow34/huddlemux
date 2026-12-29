//! The plan an assistant wrote for the user, as a card in its turn. It is read,
//! kept and carried out from here.
use super::{Kind, Piece, first_block, step::pressed};
use crate::lang::text;
use crate::{
    app::{App, Doc, Msg, Tab},
    export::shown,
    fit::fit,
    kit::{Look, press},
    navigation::{copying, tool},
    open::Open,
    prose::{Page, Place},
    theme::{Ink, surface, weight},
    toast::{Copied, Toast},
    turn::{Attempt, Phase},
    view::{El, glyph},
    worker::Command,
};
use huddlemux_core::{chat::Chat, foreign::PLAN, mode::Mode};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Task,
    font::Weight,
    widget::{column, container, row},
};
use std::path::PathBuf;

/// Room at the sides of the card.
const SIDE: f32 = 16.;
/// Most letters of a plan's title, and of the name of its file.
const TITLE: usize = 90;
const NAME: usize = 48;
/// What the user says when the plan is right as it is.
const GO: &str = "Planı uygula.";

/// The number is that of the message with the plan.
#[derive(Clone, Debug)]
pub enum Act {
    Go(usize),
    /// Carries it out in a new chat, which knows nothing but the plan.
    Anew(usize),
    Copy(usize),
    Save(usize),
    /// None: the user closed the dialog.
    Saved(Option<Result<PathBuf, String>>),
    Fold(usize),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Proposal(act)
    }
}

/// What a plan is about: its heading, or its first line.
fn title(plan: &str) -> String {
    let lines = || plan.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines()
        .find(|l| l.starts_with('#'))
        .or_else(|| lines().next());
    let line = line.unwrap_or_default().trim_start_matches('#').trim();
    let line: String = line.chars().filter(|c| !matches!(c, '*' | '`')).collect();
    match line.char_indices().nth(TITLE) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}
/// The name of a file for it, or `other` when it has no words. A letter a file
/// system may not take becomes a dash.
pub(crate) fn file_name(plan: &str, other: &str) -> String {
    let title = title(plan).to_lowercase();
    let words = title.split(|c: char| !c.is_alphanumeric());
    let mut name = String::new();
    for word in words.filter(|w| !w.is_empty()) {
        if name.chars().count() + word.chars().count() > NAME {
            break;
        }
        if !name.is_empty() {
            name.push('-')
        }
        name.push_str(word)
    }
    format!("{}.md", if name.is_empty() { other } else { &name })
}

impl Doc {
    /// The plan as a whole. A later one takes its place.
    pub fn propose(&mut self, plan: &str) {
        let last = self.last(Kind::Proposal);
        if let Some(i) = last.filter(|&i| self.newest(i)) {
            return self.pieces[i].set(plan);
        }
        if let Some(i) = last {
            self.pieces[i].set("")
        }
        self.open(Kind::Proposal, 0).set(plan)
    }
    pub(crate) fn proposal(&self) -> Option<&Piece> {
        let last = self.last(Kind::Proposal).map(|i| &self.pieces[i]);
        last.filter(|p| !p.text.trim().is_empty())
    }
    /// The assistant said something the user can keep: an answer or a plan.
    pub fn answered(&self) -> bool {
        !self.raw.is_empty() || self.proposal().is_some()
    }
}
impl Tab {
    /// The message with the plan that waits for the user: nothing was said after it.
    pub(crate) fn proposed(&self) -> Option<usize> {
        let i = self.docs.len().checked_sub(1)?;
        let d = &self.docs[i];
        let a = d.attempt.as_ref()?;
        let waits = !self.busy && a.status == Phase::Complete && !a.carried;
        (waits && d.proposal().is_some()).then_some(i)
    }
    /// A plan is folded as soon as it was decided about.
    fn spread(&self, i: usize, a: &Attempt) -> bool {
        let waits = a.end.is_none() || self.proposed() == Some(i);
        a.spread.unwrap_or(waits)
    }
}
impl App {
    pub(super) fn proposal<'a>(&'a self, i: usize, d: &'a Doc, n: usize, c: Ink) -> El<'a> {
        let t = self.current();
        let piece = &d.pieces[n];
        let open = d.attempt.as_ref().is_some_and(|a| t.spread(i, a));
        let waits = t.proposed() == Some(i);
        let name = text("Plan").size(13.5).font(weight(Weight::Semibold));
        let about = (!open).then(|| {
            let title = crate::fit::own(title(&piece.text))
                .size(13.5)
                .color(c.muted);
            container(title).max_width((self.chat_width() - 230.).max(80.))
        });
        let words = row![
            glyph("list", c.muted, 16.),
            name.color(c.fg),
            about,
            glyph(if open { "down" } else { "next" }, c.muted, 13.)
        ];
        let words = pressed(words.spacing(9).align_y(Center), 0., Act::Fold(i).into());
        let copied = self.just_copied(Copied::Plan(t.id, i));
        let head = row![
            container(words).width(Fill),
            copying("Planı kopyala", Act::Copy(i).into(), copied, c),
            tool("pull", "Planı dosyaya kaydet", Act::Save(i).into(), c)
        ];
        let body = open.then(|| {
            let size = self.prefs.font as f32;
            let room = self.chat_width() - 2. * SIDE;
            let page = Page::new(c, size, room, Place::Chat(i), d)
                .begin(first_block(n))
                .seek(self.sought(i, n))
                .marked(&self.marking, (d.key, n))
                .view(piece.items(&d.raw));
            container(page).padding([2., SIDE])
        });
        // Not while the chat waits for its copy.
        let can = self.decides(i);
        let bar = (open && waits).then(|| {
            let hint = fit("Değişiklik için planda bir yeri seç veya aşağıya yaz").size(12.5);
            let bar = row![
                press(
                    GO.trim_end_matches('.'),
                    Look::Primary,
                    can.then(|| Act::Go(i).into())
                ),
                press(
                    "Yeni sohbette uygula",
                    Look::Outline,
                    can.then(|| Act::Anew(i).into())
                ),
                hint.color(c.muted).width(Fill)
            ];
            container(bar.spacing(10).align_y(Center)).padding([4., SIDE])
        });
        let edge = if waits {
            c.gold.scale_alpha(0.6)
        } else {
            c.edge
        };
        let head = container(head.align_y(Center)).padding([0., SIDE - 6.]);
        container(column![head, body, bar].spacing(8))
            .width(Fill)
            .padding([if open { 8. } else { 3. }, 0.])
            .style(move |_| surface(Color::TRANSPARENT, edge, 12.))
            .into()
    }
    pub(crate) fn proposal_act(&mut self, act: Act) -> Task<Msg> {
        let plan = |a: &Self, i: usize| {
            let d = a.current().docs.get(i)?;
            Some(d.proposal()?.text.clone())
        };
        match act {
            Act::Go(i) if self.decides(i) => {
                let t = self.tab();
                let turn = t.turn;
                let plan = std::mem::take(&mut t.rights.plan);
                // What stands in the box is for later.
                let draft = std::mem::take(&mut t.draft);
                let task = self.dispatch(
                    Command::Send(crate::lang::say(GO).into_owned().into()),
                    None,
                );
                let t = self.tab();
                t.draft = draft;
                if t.turn == turn {
                    t.rights.plan = plan
                }
                task
            }
            Act::Anew(i) if self.decides(i) => match plan(self, i) {
                Some(plan) => self.carry_out(i, &plan),
                None => Task::none(),
            },
            Act::Go(_) | Act::Anew(_) => Task::none(),
            Act::Copy(i) => match plan(self, i) {
                Some(plan) => {
                    self.mark_copied(Copied::Plan(self.current().id, i));
                    iced::clipboard::write(plan)
                }
                None => Task::none(),
            },
            Act::Save(i) => match plan(self, i) {
                Some(plan) => save(plan, self.current().chat.cwd.clone()),
                None => Task::none(),
            },
            Act::Saved(None) => Task::none(),
            Act::Saved(Some(Ok(path))) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                let told = Toast::new(format!("Plan kaydedildi: {file}"));
                // The editor would look for it on the other computer.
                if self.current().ssh.is_some() {
                    return self.toast(shown(told, &path));
                }
                let file = path.to_string_lossy().into_owned();
                self.toast(told.action("Aç", Open::File(file, None).into()))
            }
            Act::Saved(Some(Err(e))) => {
                self.toast(Toast::error(format!("Plan kaydedilemedi: {e}")))
            }
            Act::Fold(i) => {
                let t = self.tab();
                let open = |t: &Tab| Some(t.spread(i, t.docs.get(i)?.attempt.as_ref()?));
                let open = open(t);
                if let Some(a) = t.docs.get_mut(i).and_then(|d| d.attempt.as_mut()) {
                    a.spread = open.map(|open| !open)
                }
                Task::none()
            }
        }
    }
    /// The user can still say what becomes of this plan.
    fn decides(&self, i: usize) -> bool {
        let t = self.current();
        let free = !t.loading && t.transfer.is_none() && t.approval.is_none();
        free && t.proposed() == Some(i) && t.making.is_none()
    }
    pub(crate) fn carry_out(&mut self, i: usize, plan: &str) -> Task<Msg> {
        let old = self.current();
        let far = old.ssh.as_ref().map(|s| s.space.clone());
        let (dir, model) = (old.chat.cwd.clone(), old.chat.model.clone());
        let mut chat = match Chat::at(old.chat.connection, dir, model) {
            Ok(chat) => chat,
            Err(e) => {
                self.tab().error = e;
                return Task::none();
            }
        };
        chat.effort.clone_from(&old.chat.effort);
        chat.account = old.chat.account;
        // More than edits is allowed for one chat only, by its own question.
        let mode = Mode::parse(old.rights.mode.name()).unwrap_or_default();
        let name = title(plan);
        if let Some(a) = self.tab().docs[i].attempt.as_mut() {
            a.carried = true
        }
        let shown = match far {
            // On the computer that the plan is for.
            Some(space) => {
                let id = self.far_chat(&space, chat.connection);
                let shown = self.update(Msg::Focus(id));
                let t = self.tab();
                (t.chat.model, t.chat.effort) = (chat.model, chat.effort);
                t.chat.account = chat.account;
                t.title.clone_from(&name);
                shown
            }
            None => self.new_tab(chat, name.clone()),
        };
        let t = self.tab();
        t.named = true;
        t.rights.mode = mode;
        let text = format!("{PLAN}{name}\n\n{plan}");
        let (sent, task) = self.say(text.clone());
        if !sent {
            // It waits in the box of the new chat, for its buttons are gone here.
            self.tab().keep_said(&text)
        }
        Task::batch([shown, task])
    }
}
fn save(plan: String, dir: PathBuf) -> Task<Msg> {
    let name = file_name(&plan, "plan");
    let work = async move {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(crate::lang::say("Planı kaydet"))
            .set_directory(dir)
            .set_file_name(name)
            .add_filter("Markdown", &["md"]);
        let file = dialog.save_file().await?;
        let wrote = file.write(plan.as_bytes()).await;
        let path = file.path().to_owned();
        Some(wrote.map(|()| path).map_err(|e| e.to_string()))
    };
    Task::perform(work, |done| Act::Saved(done).into())
}

#[cfg(test)]
mod tests;
