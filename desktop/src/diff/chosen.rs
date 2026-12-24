//! What is selected in the lines of a file, for whoever does something with it. Only the
//! widget knows, so it has to be asked.
use super::state::State;
use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation, operate,
        operation::{Outcome, Scrollable},
    },
};

/// The lines that a selection touches, each of them whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    /// Numbers of the first and of the last one in the new file.
    pub from: u32,
    pub to: u32,
    pub text: String,
}
impl State {
    fn chosen(&self) -> Option<Chosen> {
        let (page, part) = (&self.page, self.range());
        if part.is_empty() {
            return None;
        }
        let first = page.line_at(part.start);
        let last = page.line_at(part.end);
        // It ends before the first letter of a line.
        let bare = last > first && page.line(last).start == part.end;
        let last = last - usize::from(bare);
        Some(Chosen {
            from: page.lines[first].new,
            to: page.lines[last].new,
            text: page.text[page.line(first).start..page.line(last).end].to_owned(),
        })
    }
}
/// Asks the lines in the list with this name. There can be others in view, with a selection
/// of their own.
pub fn chosen(list: &'static str) -> Task<Option<Chosen>> {
    struct Ask {
        list: Id,
        /// What is met now is in the list, and what comes next is.
        inside: bool,
        next: bool,
        found: Option<Chosen>,
    }
    impl Operation<Option<Chosen>> for Ask {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Option<Chosen>>)) {
            let outer = self.inside;
            self.inside |= std::mem::take(&mut self.next);
            each(self);
            self.inside = outer
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            _: Rectangle,
            _: Rectangle,
            _: Vector,
            _: &mut dyn Scrollable,
        ) {
            self.next = id == Some(&self.list)
        }
        fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
            if self.inside && self.found.is_none() {
                let own = state.downcast_ref::<State>();
                self.found = own.and_then(State::chosen)
            }
        }
        fn finish(&self) -> Outcome<Option<Chosen>> {
            Outcome::Some(self.found.clone())
        }
    }
    operate(Ask {
        list: Id::new(list),
        inside: false,
        next: false,
        found: None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::File;
    use super::*;

    /// What is chosen from the beginning of one word to that of another.
    fn chosen(from: &str, to: &str) -> Option<(u32, u32, String)> {
        let file = File::plain("a.rs", "bir\niki\n\n\tdört\n");
        let mut state = State::new(file.page());
        state.choose(from, to);
        state.chosen().map(|c| (c.from, c.to, c.text))
    }
    #[test]
    fn a_selection_takes_its_lines_whole() {
        assert_eq!(chosen("ir", "ir"), None);
        assert_eq!(chosen("ir", "ki"), Some((1, 2, "bir\niki".into())));
        assert_eq!(chosen("dört", "ört"), Some((4, 4, "\tdört".into())));
        // A line of which only the break before it is chosen is none of them.
        assert_eq!(chosen("bir", "iki"), Some((1, 1, "bir".into())));
        assert_eq!(chosen("iki", "bir"), Some((1, 1, "bir".into())));
    }
    #[test]
    fn a_file_without_changes_has_one_column_of_numbers() {
        assert!(!File::plain("a.rs", "bir\niki\n").page().both());
    }
}
