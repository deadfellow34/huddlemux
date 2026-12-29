//! The last row of every question: an answer in own words, written on the card itself. What is
//! typed into the empty message box while a question is open lands here too.
use super::{
    question::{Line, OVER, sign, title},
    reply::{Act, Key, Reply, Row},
};
use crate::{
    app::{App, Msg, Tab, focus},
    composer::habit,
    follow::before,
    kit::{Look, keys, press_small, writing},
    layer::take,
    theme::Ink,
    view::{El, small},
};
use huddlemux_core::stream::Question;
use iced::{
    Border,
    Length::Fill,
    Padding, Task,
    keyboard::{Key as Pressed, key::Named},
    widget::{
        column, container, mouse_area, row,
        text_editor::{self, Binding, Content, Edit, Motion, Status},
    },
};

/// Its field.
pub(crate) const OWN: &str = "own-answer";
pub(super) const TITLE: &str = "Kendi yanıtın";
/// Five lines, then it scrolls.
const MOST: f32 = 124.;

/// A box with these words and the caret behind them.
pub(super) fn written(words: &str) -> Content {
    let mut content = Content::with_text(words);
    content.perform(text_editor::Action::Move(Motion::DocumentEnd));
    content
}
/// Whether the question has such a field. A secret one has its own.
pub(super) fn has(q: &Question) -> bool {
    !q.secret
}
impl Row {
    fn pick(&mut self, q: &Question, i: usize) {
        self.mine = false;
        match self.picked.iter().position(|&p| p == i) {
            Some(at) => drop(self.picked.remove(at)),
            None if q.many => {
                self.picked.push(i);
                self.picked.sort_unstable()
            }
            None => self.picked = vec![i],
        }
    }
    /// The own answer takes the place of a choice, or stands beside several.
    fn take_own(&mut self, q: &Question) {
        self.mine = true;
        self.mark = None;
        if !q.many {
            self.picked.clear()
        }
    }
    /// Where the arrows go from here. The own answer comes after the last choice.
    fn step(&self, q: &Question, down: bool) -> usize {
        let last = q.options.len() - usize::from(!has(q));
        let own = self.chosen(q).then_some(last);
        let at = match q.many {
            true => self.mark.or(own),
            false => self.picked.first().copied().or(own),
        };
        match (at, down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
        }
    }
}
impl Reply {
    fn write(&mut self, q: &Question, action: text_editor::Action) {
        let (Some(field), Some(row)) = (self.fields.get_mut(self.at), self.rows.get_mut(self.at))
        else {
            return;
        };
        let edits = action.is_edit();
        let takes = edits || matches!(action, text_editor::Action::Click(_));
        field.perform(action);
        if edits {
            row.own = field.text().trim_end().to_owned()
        }
        if takes {
            row.take_own(q)
        }
    }
    /// Words that were written somewhere else.
    fn write_all(&mut self, q: &Question, words: &str) {
        let (Some(field), Some(row)) = (self.fields.get_mut(self.at), self.rows.get_mut(self.at))
        else {
            return;
        };
        row.own = match row.own.trim().is_empty() {
            true => words.into(),
            false => before(&row.own, words),
        };
        *field = written(&row.own);
        row.take_own(q)
    }
}
impl App {
    /// What the user chooses or writes for the question in view.
    pub(super) fn choose(&mut self, key: Key, q: &Question, act: Act) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == key.0) else {
            return Task::none();
        };
        let at = t.reply.at;
        let Some(row) = t.reply.rows.get_mut(at) else {
            return Task::none();
        };
        let count = q.options.len();
        match act {
            Act::Pick(i) if i < count => row.pick(q, i),
            Act::Mark => match row.mark.filter(|_| q.many) {
                Some(i) => row.pick(q, i),
                None => return Task::none(),
            },
            Act::Step(down) if count > 0 => match row.step(q, down) {
                i if i >= count => return self.choose(key, q, Act::Own),
                i if q.many => (row.mark, row.mine) = (Some(i), false),
                i => (row.picked, row.mine) = (vec![i], false),
            },
            Act::Own if has(q) => {
                row.take_own(q);
                return take(OWN);
            }
            Act::Write(action) if has(q) => {
                t.reply.write(q, action);
                return Task::none();
            }
            Act::Box if has(q) => {
                let words = std::mem::take(&mut t.draft).text();
                t.reply.write_all(q, words.trim());
                t.reply.typed = true;
                return take(OWN);
            }
            _ => return Task::none(),
        }
        match q.secret {
            true => Task::none(),
            false => focus(),
        }
    }
    /// The first letters in the empty message box begin the own answer. "/" begins a command
    /// and "@" a file, so they stay where they are; Enter answers with those words as well.
    /// Once something stands in the field, all that is typed belongs to it.
    pub(crate) fn edit_answers(&mut self, action: &text_editor::Action) -> Option<Task<Msg>> {
        let text_editor::Action::Edit(edit) = action else {
            return None;
        };
        let first = match edit {
            Edit::Insert(c) => Some(*c),
            Edit::Paste(words) => words.chars().next(),
            _ => None,
        };
        let begins = first.is_some_and(|c| !matches!(c, '/' | '@') && !c.is_whitespace());
        let (key, q) = self.asked()?;
        let reply = &self.current().reply;
        let goes_on = reply.fields.get(reply.at).is_some_and(|f| !f.is_empty());
        let free = self.current().draft.is_empty() && has(q) && (begins || goes_on);
        let q = free.then(|| q.clone())?;
        let written = self.choose(key, &q, Act::Write(action.clone()));
        Some(Task::batch([written, take(OWN)]))
    }
}

/// The row with its field.
pub(super) fn view<'a>(t: &'a Tab, key: Key, q: &'a Question, enter: bool, c: Ink) -> El<'a> {
    let reply = &t.reply;
    let (Some(content), Some(row)) = (reply.fields.get(reply.at), reply.rows.get(reply.at)) else {
        return iced::widget::space().into();
    };
    let field = field(content, key, !q.options.is_empty(), enter, c);
    let aside = (!q.free).then(|| {
        let words = "Yalnızca yukarıdakiler seçilebiliyor. Kendi yanıtın mesaj olarak gider.";
        small(words, c.muted)
    });
    // It was begun before the question came.
    let begun = !reply.typed && !t.draft.is_empty();
    let begun = begun.then(|| {
        let msg = Msg::Permit(key, Act::Box);
        press_small("Kutudaki metni yanıt say", Look::Outline, Some(msg))
    });
    let words = column![field, aside, begun].spacing(6);
    if q.options.is_empty() {
        return words.into();
    }
    let on = row.chosen(q);
    let digit = (t.draft.is_empty() && q.options.len() < 9)
        .then(|| keys(&(q.options.len() + 1).to_string(), c));
    let face = row![
        sign(q.many, on, c),
        column![title(&crate::lang::say(TITLE), c), words]
            .spacing(5)
            .width(Fill),
        digit
    ]
    .spacing(10);
    let face = container(face)
        .width(Fill)
        .padding(Padding::from([7., OVER]))
        .style(move |_| Line::look(on, false, c));
    crate::bleed::bleed(
        mouse_area(face).on_press(Msg::Permit(key, Act::Own)).into(),
        OVER,
    )
}
fn field<'a>(content: &'a Content, key: Key, choices: bool, enter: bool, c: Ink) -> El<'a> {
    let top = content.cursor().position.line == 0;
    let editor = writing(content, OWN, c)
        .placeholder(crate::lang::say("Yanıtını yaz…"))
        .on_action(move |action| Msg::Permit(key, Act::Write(action)))
        .max_height(MOST)
        .key_binding(move |event| {
            if !matches!(event.status, Status::Focused { .. }) {
                return Binding::from_key_press(event);
            }
            let up = event.key == Pressed::Named(Named::ArrowUp) && event.modifiers.is_empty();
            if up && top && choices {
                return Some(Binding::Custom(Msg::Permit(key, Act::Step(false))));
            }
            match habit::stroke(enter, &event.key, event.modifiers) {
                Some(_) => Some(Binding::Custom(Msg::Permit(key, Act::Go))),
                None => Binding::from_key_press(event),
            }
        });
    // The colour of the card would hide it.
    let ground = move |_: &iced::Theme| container::Style {
        border: Border::default().rounded(8),
        ..Default::default()
    };
    container(editor).width(Fill).style(ground).into()
}
