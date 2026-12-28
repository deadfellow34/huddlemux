//! Some clients surface asynchronous questions as a Markdown list. Never
//! interpret them as a permission or send a choice on the user's behalf.
use crate::{
    app::{App, Msg, Tab},
    kit::{Look, press, radio, scroll},
    story::Kind,
    theme::{Ink, surface},
    view::{El, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{button, column, container, row, space},
};

#[derive(Default)]
pub(crate) struct Suggestions {
    key: (u64, usize),
    dismissed: Option<String>,
    answers: Vec<(String, String)>,
}
#[derive(Clone, Debug)]
pub enum Action {
    Choose(String, String),
    Draft,
    Close,
}

struct Group<'a> {
    title: &'a str,
    choices: Vec<&'a str>,
}

fn groups(text: &str) -> Vec<Group<'_>> {
    if text.len() > 12000 || !text.contains('?') || text.contains("```") || text.contains("~~~") {
        return vec![];
    }
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .peekable();
    let mut result = Vec::new();
    while let Some(line) = lines.next() {
        let title = line.trim_matches('*').trim();
        if !title.ends_with('?') || title.len() > 480 || title.starts_with('>') {
            continue;
        }
        let mut choices = Vec::new();
        while let Some(line) = lines.peek() {
            let item = ["- ", "* ", "• "]
                .iter()
                .find_map(|p| line.strip_prefix(p))
                .or_else(|| {
                    let (n, item) = line.split_once(". ")?;
                    (n.parse::<usize>().ok()? == choices.len() + 1).then_some(item)
                });
            let Some(item) = item else { break };
            if item.is_empty() || item.len() > 720 || choices.len() >= 12 {
                return vec![];
            }
            choices.push(item);
            lines.next();
        }
        if choices.len() >= 2 && !result.iter().any(|g: &Group| g.title == title) {
            result.push(Group { title, choices });
            if result.len() == 6 {
                break;
            }
        }
    }
    // A standalone short question can also be answered in the composer.
    let title = text.trim();
    if result.is_empty()
        && title.len() <= 480
        && !title.contains('\n')
        && title.ends_with('?')
        && !title.starts_with('>')
    {
        result.push(Group {
            title,
            choices: Vec::new(),
        });
    }
    result
}

impl Tab {
    fn options_text(&self) -> Option<((u64, usize), &str)> {
        if self.waiting() || self.loading || self.cancelled {
            return None;
        }
        let doc = self.docs.last()?;
        let turn = doc.attempt.as_ref()?;
        // An SSH turn attached in progress has no observed start time.
        // Keep historical documents silent once that turn is no longer live.
        if doc.user
            || turn.id != self.turn
            || turn.failure.is_some()
            || (!self.busy && turn.started.is_none())
        {
            return None;
        }
        let (i, p) = doc.pieces.iter().enumerate().rev().find(|(_, p)| {
            matches!(
                p.kind,
                Kind::Remark | Kind::Word | Kind::Reply | Kind::Answer
            )
        })?;
        let text = match p.kind {
            Kind::Remark => p.text.as_str(),
            // Codex sends asynchronous questions as final-answer items while
            // tools are still running. A completed item ends with a newline.
            // Some SSH snapshots trim that newline but keep the choice list.
            Kind::Answer => {
                let answer = p.source(&doc.raw);
                if self.busy && !answer.contains('\n') {
                    return None;
                }
                answer
            }
            _ => return None,
        };
        let key = (doc.key, i);
        (!(self.suggestions.key == key && self.suggestions.dismissed.as_deref() == Some(text)))
            .then_some((key, text))
    }
}
impl App {
    pub(crate) fn suggestion_act(&mut self, key: (u64, usize), act: Action) {
        let t = self.tab();
        let Some((current, text)) = t.options_text() else {
            return;
        };
        if key != current {
            return;
        }
        let qs = groups(text);
        if qs.is_empty() {
            return;
        }
        let mut state = if t.suggestions.key == key {
            Suggestions {
                key,
                dismissed: None,
                answers: t.suggestions.answers.clone(),
            }
        } else {
            Suggestions {
                key,
                ..Default::default()
            }
        };
        let mut draft = Vec::new();
        match act {
            Action::Choose(title, item) => {
                if !qs
                    .iter()
                    .any(|q| q.title == title && q.choices.contains(&item.as_str()))
                {
                    return;
                }
                state.answers.retain(|(name, _)| *name != title);
                state.answers.push((title, item));
            }
            Action::Close => state.dismissed = Some(text.to_owned()),
            Action::Draft => {
                for q in qs {
                    if let Some((_, a)) = state
                        .answers
                        .iter()
                        .find(|(name, a)| q.title == name && q.choices.contains(&a.as_str()))
                    {
                        draft.push(format!("{}\n{}", q.title, a));
                    }
                }
                if draft.is_empty() {
                    return;
                }
                state.dismissed = Some(text.to_owned());
            }
        }
        t.suggestions = state;
        if !draft.is_empty() {
            self.inject_into_draft(draft.join("\n\n"));
        }
    }
    pub(crate) fn dismiss_suggestion(&mut self) -> bool {
        let Some((key, text)) = self.current().options_text() else {
            return false;
        };
        if groups(text).is_empty() {
            return false;
        }
        self.suggestion_act(key, Action::Close);
        true
    }
    pub(crate) fn suggestions(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let (key, text) = t.options_text()?;
        let qs = groups(text);
        if qs.is_empty() {
            return None;
        }
        let msg = |act| Msg::Suggestion(key, act);
        let mut body = column![].spacing(9);
        let free = qs.len() == 1 && qs[0].choices.is_empty();
        let mut selected = false;
        for q in qs {
            body = body.push(crate::lang::own(q.title.to_owned()).size(15.).color(c.fg));
            for choice in q.choices {
                let on = t.suggestions.key == key
                    && t.suggestions
                        .answers
                        .iter()
                        .any(|(n, a)| n == q.title && a == choice);
                selected |= on;
                let act = msg(Action::Choose(q.title.into(), choice.into()));
                let line = row![
                    radio(on, c),
                    crate::lang::own(choice.to_owned())
                        .size(14.)
                        .color(c.fg)
                        .width(Fill)
                ]
                .spacing(10)
                .align_y(Center);
                let b = button(line)
                    .width(Fill)
                    .padding(9)
                    .style(move |theme, status| crate::theme::control(theme, status, on))
                    .on_press(act.clone());
                body = body.push(crate::layer::focusable(b.into(), act));
            }
        }
        let bar = if free {
            row![
                space().width(Fill),
                press(
                    crate::lang::pick("Yanıt yaz", "Write a reply"),
                    Look::Primary,
                    Some(msg(Action::Close))
                )
            ]
        } else {
            row![
                press("Kapat", Look::Outline, Some(msg(Action::Close))),
                space().width(Fill),
                press(
                    "Taslağa ekle",
                    Look::Primary,
                    selected.then(|| msg(Action::Draft))
                )
            ]
        }
        .align_y(Center);
        Some(
            container(
                column![
                    small(
                        crate::lang::pick("Asistanın soruları", "Assistant questions"),
                        c.muted
                    ),
                    scroll(body),
                    bar
                ]
                .spacing(12),
            )
            .width(Fill)
            .max_height((self.height * 0.55).clamp(210., 540.))
            .padding(18)
            .style(move |_| surface(c.layer, c.edge, 16.))
            .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_choices_are_scoped_to_the_turn_and_append_only_after_confirmation() {
        let mut a = App::new().0;
        let t = a.tab();
        t.turn += 1;
        t.busy = true;
        t.begin_attempt("İncele".into(), None);
        t.draft = iced::widget::text_editor::Content::with_text("Taslak");
        t.docs
            .last_mut()
            .unwrap()
            .remark("Hangi sonuç?\n- A\n- B\n\nTeslim?\n- Test\n- Rapor");
        let key = t.options_text().unwrap().0;
        assert!(a.suggestions(a.ink()).is_some());
        assert!(
            crate::testing::Window::new()
                .texts(&a)
                .iter()
                .any(|s| s.contains("Asistanın soruları"))
        );
        a.suggestion_act(key, Action::Choose("Hangi sonuç?".into(), "A".into()));
        a.suggestion_act(key, Action::Choose("Teslim?".into(), "Test".into()));
        assert_eq!(a.current().draft.text(), "Taslak");
        a.suggestion_act((0, 0), Action::Draft);
        assert_eq!(a.current().draft.text(), "Taslak");
        a.suggestion_act(key, Action::Draft);
        assert_eq!(
            a.current().draft.text(),
            "Taslak\n\nHangi sonuç?\nA\n\nTeslim?\nTest"
        );
        assert!(a.suggestions(a.ink()).is_none());
    }
    #[test]
    fn dismissal_expires_when_choices_arrive_and_only_the_last_answer_is_scanned() {
        let mut a = App::new().0;
        let t = a.tab();
        t.turn += 1;
        t.busy = true;
        t.begin_attempt("Test".into(), None);
        t.docs.last_mut().unwrap().remark("Which?");
        assert!(a.dismiss_suggestion());
        assert!(a.current().options_text().is_none());
        let t = a.tab();
        t.docs.last_mut().unwrap().remark("\n- A\n- B");
        assert_eq!(groups(t.options_text().unwrap().1)[0].choices.len(), 2);
        let doc = t.docs.last_mut().unwrap();
        doc.append("Old?\n- X\n- Y");
        doc.word("continue");
        doc.append("Ready?");
        t.busy = false;
        assert_eq!(t.options_text().unwrap().1, "Ready?");
    }
    #[test]
    fn formatted_questions_exclude_code_and_regular_lists() {
        let qs = groups(
            "Hangi sonuç?\n\n- Mevcut ekranlar\n- Yeni tasarım\n\nNasıl teslim edelim?\n• Test et\n• Raporla",
        );
        assert_eq!(qs.len(), 2);
        assert_eq!(groups("Hangi sürümü kullanalım?").len(), 1);
        assert_eq!(qs[1].choices, ["Test et", "Raporla"]);
        for s in [
            "Başlık\n- bir\n- iki",
            "Test?\n- tek",
            "```\nPlan?\n- A\n- B\n```",
        ] {
            assert!(groups(s).is_empty());
        }
    }
}
