//! A chat as a Markdown file, to read it elsewhere or to hand it on. Its messages go
//! in. The steps, the thinking and the folders of this computer stay here.
use crate::lang::say;
use crate::{
    app::{App, Doc, Msg, focus},
    sidebar::act,
    story::proposal::file_name,
    titles,
    toast::Toast,
    turn::Phase,
    view::short_name,
};
use huddlemux_core::{
    archive::Archive,
    chat::{Chat, Message, recap},
    time,
};
use iced::Task;
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

pub const TITLE: &str = "Sohbeti dosyaya kaydet…";

#[derive(Clone, Debug)]
pub enum Act {
    /// Asks where the open chat is to go.
    Save,
    /// None: the user closed the dialog.
    Saved(Option<Result<Kept, String>>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Export(act)
    }
}
/// The file of a chat.
#[derive(Clone, Debug)]
pub struct Kept {
    path: PathBuf,
    /// Older messages of it are on another computer and were not read.
    cut: bool,
}

/// What goes into the file.
struct Sheet {
    title: String,
    project: String,
    /// How the assistant is called, and its model.
    name: &'static str,
    model: String,
    /// What the window holds.
    said: Vec<Said>,
    /// Up to where the log has messages before those.
    older: Option<(Chat, Option<u64>)>,
    /// The pages skipped by search immediately before each displayed message.
    gaps: Vec<(usize, Vec<u64>)>,
    cut: bool,
}
struct Said {
    user: bool,
    assistant: Option<&'static str>,
    text: String,
    at: Option<i64>,
    pictures: usize,
    /// Why an answer is not whole.
    note: &'static str,
}
impl From<Message> for Said {
    fn from(m: Message) -> Self {
        Self {
            user: m.user,
            assistant: None,
            text: m.text,
            at: m.at,
            pictures: m.pictures,
            note: "",
        }
    }
}
impl From<&Doc> for Said {
    fn from(d: &Doc) -> Self {
        let note = match d.attempt.as_ref().map(|a| a.status) {
            None | Some(Phase::Complete) => "",
            Some(Phase::Stopped) => "Yanıt durduruldu.",
            Some(Phase::Failed | Phase::Interrupted) => "Yanıt tamamlanamadı.",
            Some(_) => "Dosya kaydedilirken yanıt sürüyordu.",
        };
        Self {
            user: d.user,
            assistant: d.attempt.as_ref().map(|a| short_name(a.connection)),
            text: d.handed().into_owned(),
            at: d.at,
            pictures: d.pictures.iter().filter(|s| !s.plain()).count() + d.unseen,
            note,
        }
    }
}
impl Said {
    fn empty(&self) -> bool {
        self.text.trim().is_empty() && self.pictures == 0 && self.note.is_empty()
    }
}

/// A block of code that a message leaves open would take in all that follows.
fn closed(text: &str) -> Cow<'_, str> {
    let mut open: Option<(char, usize)> = None;
    for line in text.lines() {
        let body = line.trim_start_matches(' ');
        let sign = body.chars().next().filter(|c| matches!(c, '`' | '~'));
        let Some(sign) = sign.filter(|_| line.len() - body.len() < 4) else {
            continue;
        };
        let count = body.chars().take_while(|c| *c == sign).count();
        let rest = &body[count..];
        match open {
            _ if count < 3 => {}
            None if sign == '`' && rest.contains('`') => {}
            None => open = Some((sign, count)),
            Some((s, n)) if s == sign && count >= n && rest.trim().is_empty() => open = None,
            Some(_) => {}
        }
    }
    match open {
        Some((sign, n)) => format!("{text}\n{}", String::from(sign).repeat(n)).into(),
        None => text.into(),
    }
}
/// Offers the folder of a file that was just written. It is on this computer, wherever
/// the chat in front works.
pub(crate) fn shown(toast: Toast, file: &Path) -> Toast {
    let dir = file.parent().unwrap_or(file).to_owned();
    toast.action("Klasörü göster", act::Act::Folder(dir).into())
}
fn moment(at: i64) -> String {
    format!("{} {}", time::calendar(at), time::clock(at))
}

impl Sheet {
    /// The messages from the first one on. Reads the log, so not for the UI thread.
    fn all(&mut self) -> Result<Vec<Said>, String> {
        let mut pages = Vec::new();
        if let Some((chat, end)) = self.older.take() {
            let path = chat.source.as_deref();
            let path = path.ok_or("Geçmiş dosyası bulunamadı.")?;
            let mut end = end;
            while let Some(at) = end {
                let page = Archive::page(path, &chat, "", Some(at));
                let (page, older) = page.map_err(|e| e.to_string())?;
                end = older.filter(|older| *older < at);
                pages.push(page)
            }
            // Search uses whole-turn boundaries. Read exactly those pages, from
            // oldest to newest. Insert right to left to keep all positions valid.
            for (index, offsets) in self.gaps.iter().rev() {
                let mut gap = Vec::new();
                for &at in offsets.iter().rev() {
                    let (docs, _) = crate::story::past::read(path, &chat, Some(at))
                        .map_err(|e| e.to_string())?;
                    gap.extend(docs.iter().map(Said::from));
                }
                self.said.splice(*index..*index, gap);
            }
        }
        let old = pages.into_iter().rev().flatten().map(Said::from);
        let all = old.chain(std::mem::take(&mut self.said));
        Ok(all.filter(|m| !m.empty()).collect())
    }
    fn text(mut self) -> Result<String, String> {
        let said = self.all()?;
        let mut parts = vec![format!("# {}", self.title.trim())];
        let mut facts = Vec::new();
        if !self.project.is_empty() {
            facts.push(format!("- Proje: {}", self.project))
        }
        facts.push(match self.model.is_empty() {
            true => format!("- Asistan: {}", self.name),
            false => format!("- Asistan: {}, {}", self.name, self.model),
        });
        let mut dated = said.iter().filter_map(|m| m.at);
        if let Some(first) = dated.next() {
            let (from, to) = (first, dated.next_back().unwrap_or(first));
            let (from, to) = (time::calendar(from), time::calendar(to));
            facts.push(match from == to {
                true => format!("- Tarih: {from}"),
                false => format!("- Tarih: {from} – {to}"),
            })
        }
        let facts: Vec<_> = facts.iter().map(|fact| say(fact)).collect();
        parts.push(facts.join("\n"));
        if self.cut {
            parts.push(say("_Daha eski mesajlar yüklenmediği için bu dosyada yok._").into())
        }
        let mut before: Option<&Said> = None;
        let mut day = None;
        for m in &said {
            // Notes along the way and the answer after them are one answer.
            let author = m.assistant.unwrap_or(self.name);
            if m.user || before.is_none_or(|b| b.user || b.assistant.unwrap_or(self.name) != author)
            {
                if m.user || before.is_none() {
                    parts.push("---".into())
                }
                let name = match m.user {
                    true if recap(&m.text) => "Konuşma özeti",
                    true => "Sen",
                    false => author,
                };
                let when = m.at.map(|at| match day == Some(time::day(at)) {
                    true => format!(", {}", time::clock(at)),
                    false => format!(", {}", moment(at)),
                });
                let when = say(when.as_deref().unwrap_or_default());
                parts.push(format!("**{}**{when}", say(name)))
            }
            day = m.at.map(time::day).or(day);
            if m.pictures > 0 {
                parts.push(say(&format!("_{} görsel eklendi._", m.pictures)).into())
            }
            if !m.text.trim().is_empty() {
                parts.push(closed(m.text.trim_matches('\n')).trim_end().to_owned())
            }
            if !m.note.is_empty() {
                parts.push(format!("_{}_", say(m.note)))
            }
            before = Some(m)
        }
        Ok(parts.join("\n\n") + "\n")
    }
    fn write(self, path: PathBuf) -> Result<Kept, String> {
        let cut = self.cut;
        huddlemux_core::system::overwrite(&path, self.text()?.as_bytes())
            .map_err(|e| e.to_string())?;
        Ok(Kept { path, cut })
    }
}

impl App {
    /// The open chat as it would be written now.
    #[cfg(test)]
    pub(crate) fn exports_a_part(&self) -> bool {
        self.to_file().cut
    }
    fn to_file(&self) -> Sheet {
        let t = self.current();
        let far = t.ssh.is_some();
        let gaps = t
            .docs
            .iter()
            .enumerate()
            .filter_map(|(i, d)| t.skipped_pages.get(&d.key).map(|ends| (i, ends.clone())))
            .collect::<Vec<_>>();
        let older = t.end.is_some() || !gaps.is_empty();
        Sheet {
            title: t.title.clone(),
            project: self.project_name(t),
            name: short_name(t.chat.connection),
            model: titles::model(&t.state.model),
            said: t.docs.iter().map(Said::from).collect(),
            older: (!far && older).then(|| (t.chat.clone(), t.end)),
            gaps,
            cut: far && older || t.lacks_earlier(),
        }
    }
    pub(crate) fn export_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Save if self.current().docs.is_empty() => focus(),
            Act::Save => {
                self.popup = None;
                Task::batch([focus(), save(self.to_file())])
            }
            Act::Saved(None) => Task::none(),
            Act::Saved(Some(Ok(Kept { path, cut }))) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                let words = match cut {
                    true => format!("Sohbetin yüklenen bölümü kaydedildi: {file}"),
                    false => format!("Sohbet kaydedildi: {file}"),
                };
                self.toast(shown(Toast::new(words), &path))
            }
            Act::Saved(Some(Err(e))) => {
                self.toast(Toast::error(format!("Sohbet kaydedilemedi: {e}")))
            }
        }
    }
}
fn save(sheet: Sheet) -> Task<Msg> {
    let name = file_name(&sheet.title, "sohbet");
    let work = async move {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(crate::lang::say("Sohbeti kaydet"))
            .set_file_name(name)
            .add_filter("Markdown", &["md"]);
        let path = dialog.save_file().await?.path().to_owned();
        let wrote = tokio::task::spawn_blocking(move || sheet.write(path)).await;
        Some(wrote.unwrap_or_else(|e| Err(e.to_string())))
    };
    Task::perform(work, |done| Act::Saved(done).into())
}

#[cfg(test)]
mod tests;
