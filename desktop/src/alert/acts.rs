//! What a note says when it may tell more, and what can be done with it: turning a
//! request down, saying yes to one that it shows whole, and the next message.
use super::News;
use crate::{
    app::{App, Msg, Tab},
    composer::Line,
    kit::{setting, switch},
    notify::{Act, Click, Note, Offer, text::line, text_scale},
    permit::{Want, subject},
    preferences::Set,
    shell::{HERE, Outside},
    theme::Ink,
    toast::Toast,
    view::{El, short_name},
    worker::{Command, Message, Request},
};
use huddlemux_core::stream::Answer;
use iced::{Task, widget::text_editor::Content};
use std::time::Duration;

/// A note can take the place of another one right under the pointer. So soon after it
/// came nobody has read it.
const GUARD: Duration = Duration::from_millis(700);
/// The most room of a request with the words before it. Windows cuts a note after four
/// lines, and long words can leave a third of them empty.
const ROOM: usize = 90;
/// How much of an answer is looked at for its first words.
const LOOK: usize = 2000;

pub(super) fn message(click: Click) -> Msg {
    match click.act {
        Act::Open => Msg::Alerted(click.chat),
        _ => Msg::Noted(click),
    }
}
/// Signs whose width is known, and that look like no other sign of a command.
fn plain(c: char) -> bool {
    matches!(c, ' '..='~') || "çğıöşüÇĞİÖŞÜ".contains(c)
}
/// The room of a text in a note, counted in small letters.
fn room(text: &str) -> usize {
    let wide = |c: char| !plain(c) || c.is_uppercase() || "mw@%&#+<=>~^".contains(c);
    text.chars().map(|c| 1 + usize::from(wide(c))).sum()
}
/// A note shows all of this text. `scale`: how much larger the user wants to read.
fn fits(text: &str, scale: f64) -> bool {
    line(text, ROOM) == text && room(text) as f64 * scale <= ROOM as f64
}
/// The command of a request, if it is all there is to know about it. `project`: where
/// the chat works.
fn whole<'a>(r: &'a Request, project: &str) -> Option<&'a str> {
    let wish = &r.wish;
    let command = wish.command.as_str();
    let bare = wish.files.is_empty() && wish.input.is_empty() && wish.raw.is_empty();
    let known = |(name, value): &(String, String)| match name.as_str() {
        "Klasör" => value == project,
        // What the assistant says about it is no part of what happens. A reason is: Codex
        // says there that the command wants out of the sandbox.
        "Açıklama" | "Süre sınırı (ms)" => true,
        _ => false,
    };
    // Signs that cannot be seen are written as <U+200D>. A command that has some is read
    // on the page.
    let clear = !command.is_empty()
        && fits(command, 1.)
        && command.chars().all(plain)
        && !command.contains("<U+");
    let here = r.outside != Some(true);
    (r.ask.known() && bare && clear && here && wish.fields.iter().all(known)).then_some(command)
}
/// What a chat works on: its folder, and the computer over SSH.
struct Works<'a> {
    computer: Option<&'a str>,
    project: String,
    /// The requests come with everything that is in them.
    complete: bool,
}
/// The first words of an answer, without the signs of Markdown.
fn opening(t: &Tab) -> Option<String> {
    let doc = t.docs.last().filter(|d| !d.user)?;
    let said: String = doc.said(false).chars().take(LOOK).collect();
    let rows = said
        .lines()
        .filter(|row| !row.trim_start().starts_with("```"));
    let row = |row: &str| {
        let row = row.trim().trim_start_matches(['#', '>']).trim_start();
        row.strip_prefix("- ").unwrap_or(row).replace("**", "")
    };
    let words = rows.map(row).collect::<Vec<_>>().join(" ").replace('`', "");
    (!words.trim().is_empty()).then_some(words)
}

impl App {
    fn works_in(&self, t: &Tab) -> Works<'_> {
        let link = t.ssh.as_ref().map(|s| self.ssh.links.get(&s.space));
        let link = link.map(|l| (l.map_or("Uzak", |l| &l.profile.name), l));
        let here = || t.chat.cwd.display().to_string();
        Works {
            computer: link.map(|(name, _)| name),
            project: link.map_or_else(here, |(_, l)| l.map_or(String::new(), |l| l.dir.clone())),
            complete: link.is_none_or(|(_, l)| l.is_some_and(|l| l.asks)),
        }
    }
    pub(super) fn note(&self, t: &Tab, news: News) -> Note {
        let wants = &self.prefs.outside;
        let (body, offer) = match news {
            News::Waiting(Want::Permission, _) => self.asks_for(t, wants.content),
            News::Ready if t.proposed().is_none() => {
                let words = opening(t).filter(|_| wants.content);
                (words, Offer::Reply)
            }
            News::Waiting(Want::Answer, _) if wants.content => (question(t), Offer::Nothing),
            _ => (None, Offer::Nothing),
        };
        let number = match news {
            News::Waiting(_, number) => number,
            _ => 0,
        };
        Note {
            offer,
            about: (t.turn, number),
            silent: !wants.sound,
            ..Note::new(
                t.id,
                news.kind(),
                t.title.clone(),
                body.unwrap_or_else(|| news.body(t)),
            )
        }
    }
    /// What a permission is about, and what can be done from the note. A yes needs a
    /// note that leaves nothing out.
    fn asks_for(&self, t: &Tab, content: bool) -> (Option<String>, Offer) {
        let Some(r) = t.pending.first().filter(|_| content) else {
            return (None, Offer::Refuse);
        };
        let place = self.works_in(t);
        let who = short_name(t.chat.connection);
        let who = match place.computer {
            Some(name) => format!("{who}, {name} bilgisayarında"),
            None => who.to_owned(),
        };
        let command = whole(r, &place.project).filter(|_| place.complete);
        let body = command.map(|command| format!("{who} komut çalıştırmak istiyor: {command}"));
        if let Some(body) = body.filter(|body| fits(body, text_scale())) {
            return (Some(body), Offer::Decide);
        }
        let what = subject(r).map(|what| format!("{who} izin istiyor: {what}"));
        (what, Offer::Refuse)
    }
    /// A button or the field of a note was used.
    pub(crate) fn note_used(&mut self, click: Click) -> Task<Msg> {
        let Click { chat, about, act } = click;
        if let Act::Reply(words) = act {
            return self.reply_from_note(chat, about.0, words);
        }
        let note = self.alerts.notes.get(&chat);
        let Some(note) = note.filter(|n| n.about == about).cloned() else {
            return self.come_late(chat);
        };
        let new = self.alerts.since.get(&chat);
        let new = new.is_none_or(|since| since.elapsed() < GUARD);
        match (act, note.offer) {
            (Act::Refuse, Offer::Refuse | Offer::Decide) if !new => {
                self.decide(chat, about, Answer::Deny)
            }
            (Act::Allow, Offer::Decide) if !new && self.prefs.outside.content => {
                self.decide(chat, about, Answer::Allow)
            }
            _ => self.come_to(chat),
        }
    }
    /// The request in front is still the one the note was made for.
    fn still_asks(&self, chat: u64, (turn, key): (u64, u64)) -> bool {
        let t = self.tabs.iter().find(|t| t.id == chat && t.turn == turn);
        let first = t.and_then(|t| t.pending.first());
        first.is_some_and(|r| r.key == key && Want::of(&r.ask) == Want::Permission)
    }
    fn decide(&mut self, chat: u64, about: (u64, u64), answer: Answer) -> Task<Msg> {
        if !self.still_asks(chat, about) {
            return self.come_late(chat);
        }
        let task = self.respond(chat, about.0, about.1, answer);
        if self.still_asks(chat, about) {
            // The page says why it did not get there.
            return Task::batch([task, self.come_to(chat)]);
        }
        task
    }
    fn come_late(&mut self, chat: u64) -> Task<Msg> {
        let come = self.come_to(chat);
        let late = Toast::new("Bu bildirimin zamanı geçti, bir şey yapılmadı.");
        Task::batch([come, self.toast(late)])
    }
    /// The words of the field go out behind the open chat, or stand in the box of theirs.
    fn reply_from_note(&mut self, chat: u64, turn: u64, words: String) -> Task<Msg> {
        let words = words.trim().to_owned();
        let known = self.tabs.iter().position(|t| t.id == chat);
        let Some(i) = known.filter(|_| !words.is_empty()) else {
            return self.come_to(chat);
        };
        let open = std::mem::replace(&mut self.active, i);
        self.behind = i != open;
        let (sent, task) = match self.tab().turn == turn && self.free_for(&words) {
            true => {
                let message = Message {
                    text: words.clone(),
                    pictures: Vec::new(),
                };
                let draft = std::mem::take(&mut self.tab().draft);
                let task = self.dispatch(Command::Send(message), None);
                // What was begun in the box is for another message.
                self.tab().draft = draft;
                (self.current().turn != turn, task)
            }
            false => (false, Task::none()),
        };
        self.active = open;
        self.behind = false;
        if sent {
            let t = &mut self.tabs[i];
            (t.fresh, t.unread) = (false, false);
            return task;
        }
        let t = &mut self.tabs[i];
        let before = t.draft.text();
        let before = before.trim_end();
        let gap = if before.is_empty() { "" } else { "\n\n" };
        t.draft = Content::with_text(&format!("{before}{gap}{words}"));
        let kept = Toast::new("Yanıtın gönderilemedi, mesaj kutusunda duruyor.");
        Task::batch([task, self.come_to(chat), self.toast(kept)])
    }
    /// Nothing stands between the open chat and a message that nobody looks at.
    fn free_for(&self, words: &str) -> bool {
        let t = self.current();
        let far = t.ssh.as_ref().is_some_and(crate::ssh::Target::asks);
        let queue = &t.followups;
        let still = !t.busy && !t.waiting() && !t.loading && !t.brings() && !far;
        let alone = queue.queue.rows().is_empty() && queue.later.is_none() && t.picks.is_empty();
        let whole = t.transfer.is_none() && t.carry.is_none() && !t.runs_there();
        still && alone && whole && self.judge(words) == Line::Message
    }
    pub(crate) fn sound_setting(&self, c: Ink) -> Option<El<'_>> {
        self.note_switch(
            "Bildirim sesi",
            "Bildirimler Windows’un bildirim sesiyle gelir.",
            |outside| &mut outside.sound,
            c,
        )
    }
    pub(crate) fn content_setting(&self, c: Ink) -> Option<El<'_>> {
        self.note_switch(
            "Bildirimde içeriği göster",
            "Bildirim yanıtın başını veya istenen komutu yazar. Kilit ekranında da görünebilir. Komutun tamamı sığarsa bildirimden izin verebilirsin.",
            |outside| &mut outside.content,
            c,
        )
    }
    fn note_switch(
        &self,
        title: &'static str,
        hint: &'static str,
        part: fn(&mut Outside) -> &mut bool,
        c: Ink,
    ) -> Option<El<'_>> {
        let mut new = self.prefs.outside.chosen();
        let part = part(&mut new);
        let on = *part;
        *part = !on;
        let shown = HERE && self.prefs.alerts != super::Level::Off;
        shown.then(|| setting(title, hint, switch(on, Set::Outside(new).into(), c), c))
    }
}
fn question(t: &Tab) -> Option<String> {
    let asked = &t.pending.first()?.ask.questions;
    let who = short_name(t.chat.connection);
    let text = asked.iter().map(|q| q.text.trim()).find(|q| !q.is_empty());
    text.map(|text| format!("{who} soruyor: {text}"))
}

#[cfg(test)]
mod tests;
