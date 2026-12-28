//! Questions that an assistant goes on without: Codex says them in its answer and works on, and
//! Antigravity ends its answer with them. Only what the provider itself marks as a question comes here; no answer is ever searched for
//! one. The choices go into the message box, and only the user sends them.
use super::{Card, question::Line, question::title, reply::GUARD};
use crate::{
    app::{App, Msg, Tab},
    kit::{Look, keys, mark, press},
    theme::Ink,
    view::{El, short_name, small},
};
use huddlemux_core::stream::{Question, visible};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{Column, row, space},
};
use std::time::Instant;

/// The questions of a turn, as far as the user has got with them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    /// The turn that asked.
    turn: u64,
    questions: Vec<Question>,
    /// The choices in each of them.
    picked: Vec<Vec<usize>>,
    /// Put away, or answered with a message.
    closed: bool,
    since: Option<Instant>,
}
#[derive(Clone, Copy, Debug)]
pub enum Act {
    /// This choice of that question, or none any longer.
    Pick(usize, usize),
    /// Everything that was picked goes into the message box.
    Draft,
    Close,
}
impl Standing {
    /// What was picked, in words for a message.
    fn answer(&self) -> String {
        let all = self.questions.iter().zip(&self.picked);
        let words = all.filter_map(|(q, picked)| {
            let chosen = picked
                .iter()
                .filter_map(|&n| Some(&*q.options.get(n)?.label));
            let chosen = chosen.collect::<Vec<_>>().join(", ");
            (!chosen.is_empty()).then(|| format!("{}\n{chosen}", q.text))
        });
        words.collect::<Vec<_>>().join("\n\n")
    }
    /// The same choice once more takes it back.
    fn pick(&mut self, question: usize, choice: usize) {
        let Some(q) = self.questions.get(question) else {
            return;
        };
        let picked = &mut self.picked[question];
        let there = picked.contains(&choice);
        picked.retain(|&n| q.many && n != choice);
        if !there {
            picked.push(choice);
            picked.sort_unstable()
        }
    }
    fn offers(&self) -> bool {
        self.questions.iter().any(|q| !q.options.is_empty())
    }
}
impl Tab {
    /// The assistant has told which of its questions are open. A host tells them with every word
    /// about the turn, so the ones that were put away stay away.
    pub(crate) fn questions_stand(&mut self, questions: Vec<Question>) {
        let known = &self.standing;
        if known.turn != self.turn || known.questions != questions {
            self.standing = Standing {
                turn: self.turn,
                picked: vec![Vec::new(); questions.len()],
                questions,
                closed: false,
                since: Some(Instant::now()),
            }
        }
    }
    /// The user has said something after them.
    pub(crate) fn questions_close(&mut self) {
        self.standing.closed = true
    }
    /// The ones to be seen. A request that the assistant waits for goes first.
    fn stands(&self) -> Option<&Standing> {
        let s = &self.standing;
        let open = s.turn == self.turn && !s.closed && !s.questions.is_empty();
        let free = !self.waiting() && !self.loading && !self.cancelled;
        (open && free).then_some(s)
    }
}
impl App {
    pub(crate) fn standing_act(&mut self, (id, turn): (u64, u64), act: Act) {
        let t = self.tab();
        if t.id != id || t.stands().is_none_or(|s| s.turn != turn) {
            return;
        }
        match act {
            Act::Close => t.questions_close(),
            Act::Pick(question, choice) => t.standing.pick(question, choice),
            Act::Draft => {
                let words = t.standing.answer();
                if !words.is_empty() {
                    t.questions_close();
                    self.inject_into_draft(words)
                }
            }
        }
    }
    /// Escape puts them away. Not in their first moment, when the key was meant for something else.
    pub(crate) fn questions_leave(&mut self) -> bool {
        let t = self.tab();
        let seen = |s: &Standing| s.since.is_none_or(|at| at.elapsed() >= GUARD);
        let there = t.stands().is_some_and(seen);
        if there {
            t.questions_close()
        }
        there
    }
    /// The card above the message box. Nobody waits, so the conversation beside it stays free.
    pub(crate) fn open_questions(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let s = t.stands()?;
        let msg = |act| Msg::Standing((t.id, s.turn), act);
        let who = format!("{} sana soruyor", short_name(t.chat.connection));
        let sign = mark(t.chat.connection.provider(), 17., c);
        let mut body = Column::new().spacing(10).width(Fill);
        for (i, (q, picked)) in s.questions.iter().zip(&s.picked).enumerate() {
            let mut lines = Column::new().spacing(3).width(Fill);
            for (n, choice) in q.options.iter().enumerate() {
                let line = Line {
                    many: q.many,
                    on: picked.contains(&n),
                    flat: true,
                    title: title(&choice.label, c),
                    under: None,
                    digit: None,
                };
                lines = lines.push(line.view(msg(Act::Pick(i, n)), c))
            }
            body = body.push(title(&q.text, c)).push(lines)
        }
        let left = row![
            press("Kapat", Look::Outline, Some(msg(Act::Close))),
            keys("Esc", c)
        ];
        let right = if s.offers() {
            let ready = !s.answer().is_empty();
            press(
                "Taslağa ekle",
                Look::Primary,
                ready.then(|| msg(Act::Draft)),
            )
        } else {
            small("Yanıtını aşağıdaki kutuya yaz.", c.muted)
        };
        let goes_on = (t.busy).then(|| small("Yanıtını beklemeden çalışmayı sürdürüyor.", c.muted));
        let card = Card {
            head: super::head(sign, visible(&who), c).into(),
            under: goes_on,
            body: body.into(),
            lines: None,
            left: left.spacing(6).align_y(Center).into(),
            right: row![space(), right].align_y(Center).into(),
            // The answer above it goes on, and the user may want to read it first.
            height: (self.height * 0.28).clamp(96., 320.),
        };
        Some(card.view(c))
    }
}

#[cfg(test)]
mod tests;
