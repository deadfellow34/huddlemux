//! Explicit excerpts from the loaded transcript. No automatic history upload.
use super::{App, DialogKind, Msg, Task, extra};
use crate::lang::pick;
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Selection {
    pub(super) keys: HashSet<u64>,
    pub(super) more: usize,
}
#[derive(Clone, Debug)]
pub enum Action {
    Toggle(u64),
    More,
    Apply,
}
pub(super) const PAGE: usize = 20;

pub(super) fn messages(t: &crate::app::Tab) -> impl DoubleEndedIterator<Item = &crate::app::Doc> {
    t.docs.iter().filter(move |d| {
        !d.raw.trim().is_empty() && !(t.busy && d.attempt.as_ref().is_some_and(|a| a.id == t.turn))
    })
}
fn selected(t: &crate::app::Tab) -> impl Iterator<Item = &crate::app::Doc> {
    messages(t).filter(|d| t.context_pick.keys.contains(&d.key))
}
fn available(t: &crate::app::Tab) -> usize {
    let words = t.draft.text().len();
    crate::composer::MOST
        .saturating_sub(words)
        .saturating_sub(t.along.size(words))
}
fn prefix(user: bool) -> &'static str {
    if user {
        pick("Kullanıcı", "User")
    } else {
        pick("Asistan", "Assistant")
    }
}
fn heading() -> &'static str {
    pick(
        "Sohbetten alıntılar (yalnızca bağlam)",
        "Conversation excerpts (context only)",
    )
}
pub(super) fn size(t: &crate::app::Tab) -> (usize, usize) {
    selected(t).fold((0, 0), |(count, n), d| {
        let n = if count == 0 { heading().len() + 2 } else { n };
        (
            count + 1,
            n.saturating_add(prefix(d.user).len() + d.raw.len() + " — \n\n".len()),
        )
    })
}

impl App {
    pub(super) fn context_excerpt(&self) -> Option<String> {
        let t = self.current();
        let (count, bytes) = size(t);
        if t.waiting() || count == 0 || count != t.context_pick.keys.len() || bytes > available(t) {
            return None;
        }
        let mut text = String::with_capacity(bytes);
        text.push_str(heading());
        for d in selected(t) {
            text.push_str("\n\n");
            text.push_str(prefix(d.user));
            text.push_str(" — ");
            text.push_str(&d.raw);
        }
        text.truncate(text.trim_end().len());
        let cost = if self.sets_aside(t.id, &text) {
            crate::along::Paste::new(&text).size() + 2
        } else {
            text.len() + 2
        };
        (cost <= available(t)).then_some(text)
    }
    pub(super) fn context_action(&mut self, id: u64, action: Action) -> Task<Msg> {
        if self.current().id != id
            || !matches!(
                self.extra.card,
                Some(extra::Card::Suite(DialogKind::Context))
            )
        {
            return Task::none();
        }
        match action {
            Action::Toggle(key) if messages(self.current()).any(|d| d.key == key) => {
                let keys = &mut self.tab().context_pick.keys;
                if !keys.remove(&key) {
                    keys.insert(key);
                }
            }
            Action::Apply => {
                let Some(text) = self.context_excerpt() else {
                    return Task::none();
                };
                match self.set_beside(id, &text) {
                    Err(e) => return self.toast(crate::toast::Toast::error(e)),
                    Ok(false) => self.inject_into_draft(text),
                    Ok(true) => {}
                }
                self.tab().context_pick = Default::default();
                self.extra.card = None;
                return crate::app::focus();
            }
            _ => {}
        }
        Task::none()
    }
}
#[cfg(test)]
mod tests {
    use super::{super::Act, *};
    use crate::app::Doc;
    #[test]
    fn context_reserves_draft_and_paste_overhead() {
        let mut a = App::new().0;
        let t = a.tab();
        let d = Doc::new(true, "a".repeat(10 * 1024));
        t.context_pick.keys.insert(d.key);
        t.add_doc(d);
        assert!(a.context_excerpt().is_some());
        for len in [90 * 1024, crate::composer::MOST - size(a.current()).1] {
            a.tab().draft = iced::widget::text_editor::Content::with_text(&"a".repeat(len));
            assert!(a.context_excerpt().is_none());
        }
    }

    #[test]
    fn context_is_ordered_tied_to_its_tab_and_never_auto_sent() {
        let mut a = App::new().0;
        let t = a.tab();
        let id = t.id;
        let first = Doc::new(true, "İlk".into());
        let second = Doc::new(false, "Son".into());
        let keys = [second.key, first.key];
        t.add_doc(first);
        t.add_doc(Doc::new(false, "omit".into()));
        t.add_doc(second);
        let _ = a.suite_act(Act::Open(DialogKind::Context));
        for key in keys {
            let _ = a.context_action(id, Action::Toggle(key));
        }
        let _ = a.context_action(id + 1, Action::Apply);
        assert!(a.current().draft.is_empty());
        let _ = a.context_action(id, Action::Apply);
        let out = a.current().along.spoken(a.current().draft.text());
        assert!(out.find("İlk").unwrap() < out.find("Son").unwrap() && !out.contains("omit"));
        assert!(!a.current().busy);
    }
}
