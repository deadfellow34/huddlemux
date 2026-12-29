//! What the user writes once and uses again: prompts with a name, and drafts
//! that were set aside. Every window and every chat has the same ones. Nothing
//! here is sent by itself: a prompt and a draft only come into the message box.
use crate::{
    app::{App, Menu, Msg, Page, blocking, focus},
    composer::{MOST, taken},
    layer::take,
    pictures,
    platform::keeps,
    toast::Toast,
};
use file::{DRAFTS, Draft, Edit, Kept, PROMPTS, Prompt, word};
use huddlemux_core::time;
use iced::{
    Task,
    widget::text_editor::{Action, Content},
};

pub(crate) use file::text;
pub(crate) mod file;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;
mod view;

const NAME: &str = "prompt-name";

#[derive(Default)]
pub(crate) struct Shelf {
    kept: Kept,
    /// Counts the changes of this window: a look that began before the last one
    /// has old news.
    changes: u64,
    /// Why the file could not be read.
    wrong: Option<String>,
    pub open: Option<Window>,
}
/// What stands in the window of the prompts.
pub(crate) enum Window {
    List,
    Form(Form),
}
pub(crate) struct Form {
    /// The prompt that is changed, None for a new one.
    old: Option<String>,
    name: String,
    text: Content,
    wrong: Option<String>,
    /// Leads back to the list.
    listed: bool,
    /// Name and words as the form began.
    first: (String, String),
}
/// What stood in a form that was left without saving.
#[derive(Clone, Debug)]
pub struct Left {
    old: Option<String>,
    name: String,
    text: String,
    listed: bool,
    first: (String, String),
}
impl Shelf {
    /// The name of the prompt that is being changed.
    pub(crate) fn written(&self) -> Option<&str> {
        match &self.open {
            Some(Window::Form(form)) => form.old.as_deref(),
            _ => None,
        }
    }
    /// How far this window has come (`Act::Read`).
    pub(crate) fn turn(&self) -> u64 {
        self.changes
    }
}
impl Form {
    /// The words that nobody has seen but this form.
    fn left(self) -> Option<Left> {
        let text = self.text.text();
        let (name, words) = &self.first;
        let same = self.name == *name && text.trim_end() == words.trim_end();
        (!same).then_some(Left {
            old: self.old,
            name: self.name,
            text,
            listed: self.listed,
            first: self.first,
        })
    }
}
#[derive(Clone, Debug)]
pub enum Act {
    Read(u64, Result<Kept, String>),
    Open,
    /// A new prompt, from this message or from what stands in the box.
    New(Option<usize>),
    Change(String),
    Name(String),
    Text(Action),
    Save,
    Drop(String),
    Bring(Prompt),
    Leave,
    /// Opens a form again that was left by mistake.
    Again(Left),
    /// Writes the prompt into the message box.
    Write(String),
    /// Sets the draft aside, or brings one back into an empty box.
    Aside,
    Take(Draft),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Shelf(act)
    }
}

impl App {
    /// Reads the file, also when another window may have changed it.
    pub(crate) fn look_at_shelf(&self) -> Task<Msg> {
        let changes = self.saved.changes;
        match keeps() {
            true => blocking(file::read, move |kept| Act::Read(changes, kept).into()),
            false => Task::none(),
        }
    }
    fn change(&mut self, edit: Edit) -> Result<(), String> {
        self.saved.changes += 1;
        self.extra.alike.note();
        match file::store(&edit)? {
            Some(kept) => self.saved.kept = kept,
            None => self.saved.kept.apply(&edit),
        }
        Ok(())
    }
    pub(crate) fn prompt(&self, name: &str) -> Option<&Prompt> {
        self.saved.kept.find(name)
    }
    pub(crate) fn shelf_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Read(changes, _) if changes != self.saved.changes => {
                return self.look_at_shelf();
            }
            Act::Read(_, Ok(kept)) => {
                (self.saved.kept, self.saved.wrong) = (kept, None);
                // Another window took the last one.
                if self.menu == Some(Menu::Drafts) && self.saved.kept.drafts.is_empty() {
                    self.menu = None
                }
            }
            Act::Read(_, Err(why)) => self.saved.wrong = Some(why),
            Act::Open => {
                self.close_popup();
                self.menu = None;
                self.page = Page::Chat;
                self.saved.open = Some(Window::List);
                return Task::batch([self.look_at_shelf(), take("prompts")]);
            }
            Act::New(message) => {
                let listed = matches!(self.saved.open, Some(Window::List));
                let t = self.current();
                let text = match message {
                    Some(i) => t.docs.get(i).map(|d| d.raw.clone()),
                    None => (!t.slash()).then(|| t.draft.text()),
                };
                let text = text.unwrap_or_default();
                let first = text.split_whitespace().take(3).collect::<Vec<_>>();
                let name = word(&first.join(" ").to_lowercase());
                self.close_popup();
                return self.form(None, name, text.trim(), listed);
            }
            Act::Change(name) => {
                let Some(prompt) = self.prompt(&name).cloned() else {
                    return Task::none();
                };
                let old = Some(prompt.name.clone());
                return self.form(old, prompt.name, &prompt.text, true);
            }
            Act::Name(name) => {
                if let Some(Window::Form(form)) = &mut self.saved.open {
                    (form.name, form.wrong) = (name, None)
                }
            }
            Act::Text(action) => {
                if let Some(Window::Form(form)) = &mut self.saved.open {
                    form.text.perform(action);
                    form.wrong = None
                }
            }
            Act::Save => return self.save_prompt(),
            Act::Drop(name) => {
                let Some(prompt) = self.prompt(&name).cloned() else {
                    return Task::none();
                };
                if let Err(why) = self.change(Edit::Drop(name)) {
                    return self.toast(Toast::error(format!("İstem silinemedi. {why}")));
                }
                let back = Act::Bring(prompt).into();
                return self.toast(Toast::new("İstem silindi.").action("Geri al", back));
            }
            Act::Bring(prompt) => {
                self.toast = None;
                if let Err(why) = self.change(Edit::Keep(prompt, None)) {
                    return self.toast(Toast::error(format!("İstem geri alınamadı. {why}")));
                }
            }
            Act::Leave => {
                let form = match self.saved.open.take() {
                    Some(Window::Form(form)) => form,
                    _ => return focus(),
                };
                let next = self.after(&form);
                let Some(left) = form.left() else {
                    return next;
                };
                let toast = Toast::new("İstem kaydedilmedi.");
                let toast = toast.action("Geri al", Act::Again(left).into());
                return Task::batch([next, self.toast(toast)]);
            }
            Act::Again(left) => {
                self.toast = None;
                let task = self.form(left.old, left.name, &left.text, left.listed);
                if let Some(Window::Form(form)) = &mut self.saved.open {
                    form.first = left.first
                }
                return task;
            }
            Act::Write(name) => {
                let Some(prompt) = self.prompt(&name).cloned() else {
                    return Task::none();
                };
                self.saved.open = None;
                return self.write_prompt(&prompt, "");
            }
            Act::Aside => return self.set_aside(),
            Act::Take(draft) => return self.take_draft(draft),
        }
        Task::none()
    }
    fn form(&mut self, old: Option<String>, name: String, text: &str, listed: bool) -> Task<Msg> {
        self.page = Page::Chat;
        self.menu = None;
        self.saved.open = Some(Window::Form(Form {
            first: (name.clone(), text.to_owned()),
            old,
            name,
            text: Content::with_text(text),
            wrong: None,
            listed,
        }));
        take(NAME)
    }
    /// Goes on from a form that is done: to the list it came from, or to the message box.
    fn after(&mut self, form: &Form) -> Task<Msg> {
        self.saved.open = form.listed.then_some(Window::List);
        if form.listed {
            take("prompts")
        } else {
            focus()
        }
    }
    /// Why the form cannot be saved.
    fn misses(&self, form: &Form, name: &str, text: &str) -> Option<String> {
        let kept = &self.saved.kept;
        let old = form.old.as_deref().and_then(|old| kept.find(old));
        let same = kept.find(name);
        let why = if name.is_empty() {
            "Bir ad yaz."
        } else if text.trim().is_empty() {
            "Metni yaz."
        } else if text.len() > MOST {
            "Metin 96 KiB sınırını aşıyor."
        } else if taken(name) {
            "Huddlemux’un bu adda bir komutu var."
        } else if same.is_some() && same != old {
            "Bu adda bir istem var."
        } else if old.is_none() && kept.prompts.len() >= PROMPTS {
            "En fazla 100 istem kaydedebilirsin. Önce birini sil."
        } else {
            return None;
        };
        Some(why.into())
    }
    fn save_prompt(&mut self) -> Task<Msg> {
        let Some(Window::Form(form)) = &self.saved.open else {
            return Task::none();
        };
        let (name, text) = (word(&form.name), form.text.text());
        let text = text.trim_end().to_owned();
        let old = form.old.clone();
        let mut wrong = self.misses(form, &name, &text);
        let prompt = Prompt { name, text };
        let words = format!("/{} kaydedildi.", prompt.name);
        if wrong.is_none() {
            wrong = self.change(Edit::Keep(prompt, old)).err()
        }
        let Some(Window::Form(mut form)) = self.saved.open.take() else {
            return Task::none();
        };
        if wrong.is_some() {
            form.wrong = wrong;
            self.saved.open = Some(Window::Form(form));
            return Task::none();
        }
        let next = self.after(&form);
        Task::batch([next, self.toast(Toast::new(words))])
    }
    /// The words of a prompt, with what was typed behind its name (expands `{{branch}}`, `{{diff}}`, etc.).
    pub(crate) fn write_prompt(&mut self, prompt: &Prompt, more: &str) -> Task<Msg> {
        // The "/" that led here is not a part of the message.
        if self.menu.take().is_none() && self.names_one() {
            self.tab().draft = Content::new()
        }
        let body = if prompt.text.contains("{{") && self.current().ssh.is_none() {
            huddlemux_core::symbols::expand_template(&prompt.text, &self.current().chat.cwd, None)
        } else {
            prompt.text.clone()
        };
        if more.is_empty() {
            return self.add_to_message(&body);
        }
        // The line has left the box, so what was typed stands only here.
        self.put_below(&format!("{body}\n\n{more}"))
    }
    /// The box holds the beginning of a name and nothing else. A path is a
    /// message, also when a menu was open above it.
    fn names_one(&self) -> bool {
        let t = self.current();
        let apart = |c: char| c.is_whitespace() || matches!(c, '/' | '\\');
        let line = t.draft.line(0).filter(|_| t.draft.line_count() == 1);
        t.slash() && line.is_some_and(|l| !l.text[1..].contains(apart))
    }
    fn set_aside(&mut self) -> Task<Msg> {
        if self.current().makes() || self.hidden_answer().is_some() {
            return Task::none();
        }
        let t = self.current();
        // What is still read or drawn would be missing in it.
        if t.opening.pending() {
            let words = "Eklediğin dosya hazırlanıyor. Birazdan yeniden dene.";
            return self.toast(Toast::new(words));
        }
        let draft = Draft {
            text: t.draft.text(),
            pictures: pictures::paths(&t.pictures),
            along: t.along.settled(),
            at: time::now(),
        };
        let drafts = &self.saved.kept.drafts;
        if draft.is_empty() {
            return match &drafts[..] {
                [] => {
                    let words = "Kenarda taslak yok. Mesaj yazarken aynı tuş onu kenara koyar.";
                    self.toast(Toast::new(words))
                }
                [one] => {
                    let one = one.clone();
                    self.take_draft(one)
                }
                _ => self.update(Msg::Menu(Menu::Drafts)),
            };
        }
        if drafts.len() >= DRAFTS {
            let words = "Kenarda en fazla 50 taslak durur. Önce birini geri al.";
            return self.toast(Toast::error(words));
        }
        // The box is emptied only when the words are safe.
        if let Err(why) = self.change(Edit::Aside(draft.clone())) {
            return self.toast(Toast::error(format!("Taslak kenara konamadı. {why}")));
        }
        let t = self.tab();
        t.draft = Content::new();
        t.unload();
        self.mention = None;
        self.menu = None;
        let back = Act::Take(draft).into();
        let toast = Toast::new("Taslak kenara kondu.").action("Geri al", back);
        Task::batch([self.toast(toast), focus()])
    }
    /// Brings a draft into the box, below what stands there.
    fn take_draft(&mut self, draft: Draft) -> Task<Msg> {
        self.menu = None;
        // Another window may have been faster.
        if !self.saved.kept.drafts.contains(&draft) {
            return focus();
        }
        let t = self.current();
        if t.pictures.len() + draft.pictures.len() > huddlemux_core::picture::MOST {
            let words = "Bir mesaja en fazla 10 görsel sığar. Önce kutudaki mesajı gönder.";
            return self.toast(Toast::error(words));
        }
        // An empty box takes one of any length: no other way leads to its words.
        let own = t.draft.text().trim_end().len();
        if own > 0 && own + draft.text.len() > MOST {
            return self.toast(Toast::error("İkisi birlikte 96 KiB sınırını aşardı."));
        }
        // What is no picture goes along only to another computer. Here its name does.
        let far = t.ssh.is_some();
        let paths = draft.pictures.iter().cloned();
        let (shots, files): (Vec<_>, Vec<_>) = paths.partition(|p| far || pictures::named(p));
        if !files.is_empty()
            && let Some(why) = self.no_files()
        {
            return self.toast(Toast::error(format!("{why} Taslak kenarda duruyor.")));
        }
        self.toast = None;
        let written = match draft.text.trim_end() {
            "" => self.activate(),
            text => self.put_below(text),
        };
        let t = self.tab();
        t.pictures.extend(pictures::kept(shots));
        t.along = std::mem::take(&mut t.along).join(draft.along.clone());
        self.name_files(&files);
        let read = self.current().read_pictures();
        let told = match self.change(Edit::Take(draft)) {
            Ok(()) => Task::none(),
            Err(why) => self.toast(Toast::error(format!("Taslak kenarda da duruyor. {why}"))),
        };
        Task::batch([written, read, told])
    }
}
