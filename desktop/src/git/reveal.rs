//! Brings the line that somebody looks for into view. The page that is drawn
//! knows best where it is: that depends on the width and on long lines.
use super::sheet::LIST;
use crate::{app::Msg, diff};
use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation,
        operation::{
            Outcome, Scrollable,
            scrollable::{AbsoluteOffset, scroll_to},
        },
    },
};

/// Part of the side that stays above the line.
const ABOVE: f32 = 0.35;

#[derive(Default)]
struct Reveal {
    /// Top of what the side shows, and the height of the side.
    side: Option<(f32, f32)>,
    line: Option<f32>,
}
impl Operation<Msg> for Reveal {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
        each(self)
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        view: Rectangle,
        content: Rectangle,
        _: Vector,
        _: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new(LIST)) {
            self.side = Some((content.y, view.height))
        }
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&Id::new(diff::MARK)) {
            self.line = Some(bounds.y)
        }
    }
    fn finish(&self) -> Outcome<Msg> {
        let Some((top, height)) = self.side else {
            return Outcome::None;
        };
        // A page has an end. Without the line it is read from its start.
        let line = self.line.unwrap_or(top);
        let place = AbsoluteOffset {
            x: Some(0.),
            y: Some((line - top - height * ABOVE).max(0.)),
        };
        Outcome::Chain(Box::new(scroll_to(Id::new(LIST), place)))
    }
}
/// Scrolls the side to the line that stands out.
pub fn to_mark() -> Task<Msg> {
    iced::advanced::widget::operate(Reveal::default())
}

#[cfg(test)]
mod tests {
    use super::{
        super::{Repo, Side, sheet::Sheet},
        *,
    };
    use crate::{
        app::{App, Page},
        testing::{WINDOW, Window},
        work::Git,
    };
    use huddlemux_core::git::status::{Head, Status};
    use iced::{Event, Point, Size, mouse};
    use std::{path::Path, sync::Arc};

    /// Nothing on the disk is read for it.
    const DIR: &str = "/home/deniz/magaza";

    /// Every tenth line is far too long for the page.
    fn patch(lines: usize) -> String {
        let words = "çok uzun bir satır ".repeat(30);
        let line = |i: usize| match i % 10 {
            0 => format!("+{i} {words}\n"),
            _ => format!("+{i}\n"),
        };
        let lines_of: String = (1..=lines).map(line).collect();
        format!("--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1,{lines} @@\n{lines_of}")
    }
    /// A page that shows the answer to a typed command: one file, at this line.
    fn page(patch: &str, target: usize) -> App {
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Size(WINDOW));
        a.left = false;
        a.page = Page::Git;
        let t = a.tab();
        t.chat.cwd = DIR.into();
        t.answer(Git {
            patch: patch.into(),
            file: "a.txt".into(),
            target: Some(target),
            ..Git::default()
        });
        let side = Side::Report(t.id);
        opens(&mut a, side);
        a
    }
    /// The folder of the page as it was read, with this at the right.
    fn opens(a: &mut App, side: Side) -> &mut Repo {
        let mut repo = Repo::default();
        repo.turn(side);
        repo.status = Some(Arc::new(Status {
            root: DIR.into(),
            head: Head::Branch("main".into()),
            oid: String::new(),
            upstream: None,
            gone: false,
            ahead: 0,
            behind: 0,
            remote: None,
            default: true,
            operation: None,
            changes: Vec::new(),
            truncated: false,
        }));
        a.repos.insert(DIR.into(), repo);
        a.repos.get_mut(Path::new(DIR)).unwrap()
    }
    /// How far the side is scrolled, and where the line stands in it.
    #[derive(Default, Debug)]
    struct Place {
        inside: Option<(Rectangle, f32, f32)>,
        side: Option<(Size, f32, f32)>,
        line: Option<f32>,
    }
    impl Operation for Place {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
            each(self)
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            view: Rectangle,
            content: Rectangle,
            moved: Vector,
            _: &mut dyn Scrollable,
        ) {
            if id == Some(&Id::new(LIST)) {
                self.side = Some((view.size(), moved.x, moved.y));
                self.inside = Some((content, moved.x, moved.y))
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if let (true, Some((content, _, y))) = (id == Some(&Id::new(diff::MARK)), self.inside) {
                self.line = Some(bounds.y - content.y - y)
            }
        }
    }
    fn place(w: &mut Window, a: &App) -> Place {
        let mut place = Place::default();
        w.operate(a, &mut place);
        place
    }
    fn reveal(w: &mut Window, a: &App) {
        carry(w, a, a.reveal_report())
    }
    /// What the runtime of iced does for a task that moves the page.
    fn carry(w: &mut Window, a: &App, task: Task<Msg>) {
        use iced::futures::{StreamExt, executor::block_on};
        use iced_runtime::{Action, task::into_stream};
        let mut task = into_stream(task).expect("something to do");
        // The task ends as soon as its operation is done and gone.
        while let Some(action) = block_on(task.next()) {
            let Action::Widget(op) = action else {
                panic!("{action:?}")
            };
            let mut next = Some(op);
            while let Some(mut op) = next.take() {
                w.operate(a, &mut *op);
                if let Outcome::Chain(more) = op.finish() {
                    next = Some(more)
                }
            }
        }
    }

    #[test]
    fn the_line_comes_into_view_behind_long_ones() {
        for wrap in [true, false] {
            let mut a = page(&patch(400), 300);
            a.tab().wrap = wrap;
            let mut w = Window::new();
            let before = place(&mut w, &a);
            let (size, _, y) = before.side.unwrap();
            assert!(y == 0. && before.line.unwrap() > size.height, "{before:?}");
            reveal(&mut w, &a);
            let after = place(&mut w, &a);
            let line = after.line.unwrap();
            assert!((line - size.height * ABOVE).abs() < 1., "{wrap}: {after:?}");
        }
    }

    #[test]
    fn a_line_at_the_start_or_behind_what_is_shown_leads_to_the_start() {
        let mut w = Window::new();
        let (long, endless) = (patch(400), patch(7000));
        for (patch, target, shown) in [
            (&long, 3, true),
            (&long, 9000, false),
            // The file has this line, but the page ends before it.
            (&endless, 6500, false),
        ] {
            // What was read before is still scrolled.
            reveal(&mut w, &page(&long, 300));
            let a = page(patch, target);
            assert!(place(&mut w, &a).side.unwrap().2 > 0.);
            reveal(&mut w, &a);
            let after = place(&mut w, &a);
            assert_eq!(after.side.unwrap().2, 0., "{target}");
            assert_eq!(after.line.is_some(), shown);
        }
    }

    #[test]
    fn a_file_shows_as_much_as_its_line_needs() {
        let mut a = page("", 1);
        let side = Side::File("a.txt".into());
        // Far behind the lines that a file shows at first.
        opens(&mut a, side.clone()).target = Some(3000);
        let mut sheet = Sheet::default();
        sheet.files.extend(diff::read(&patch(4000)).0);
        let task = a.sheet_came(Path::new(DIR), side, Ok(Arc::new(sheet)));
        let mut w = Window::new();
        carry(&mut w, &a, task);
        let after = place(&mut w, &a);
        let (height, line) = (after.side.unwrap().0.height, after.line.unwrap());
        assert!((line - height * ABOVE).abs() < 1., "{after:?}");
    }

    #[test]
    fn an_answer_about_many_files_opens_at_its_start() {
        let long = patch(400);
        let mut a = page(&long, 300);
        let mut w = Window::new();
        reveal(&mut w, &a);
        a.tab().answer(Git {
            patch: long.repeat(2),
            ..Git::default()
        });
        assert!(place(&mut w, &a).side.is_none_or(|side| side.2 > 0.));
        reveal(&mut w, &a);
        let after = place(&mut w, &a);
        assert_eq!(after.side.expect("a side that can be scrolled").2, 0.);
    }

    /// Where the bar over the lines names the file.
    fn title(w: &mut Window, a: &App) -> Point {
        w.spot(a, "a.txt").expect("the name of the file").center()
    }
    /// Presses along the bar from here on until the switch answers.
    fn switch(w: &mut Window, a: &App, mut at: Point) -> bool {
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        let up = mouse::Event::ButtonReleased(mouse::Button::Left);
        while at.x < WINDOW.width {
            for event in [press, up] {
                let over = mouse::Cursor::Available(at);
                let said = w.send(a, &Event::Mouse(event), over);
                if said.iter().any(|msg| matches!(msg, Msg::Wrap)) {
                    return true;
                }
            }
            at.x += 12.
        }
        false
    }

    #[test]
    fn only_a_long_line_brings_the_switch_that_breaks_it() {
        let mut w = Window::new();
        let mut a = page(&patch(9), 1);
        let bar = title(&mut w, &a);
        assert!(!switch(&mut w, &a, bar), "every line fits");
        a = page(&patch(10), 1);
        assert!(switch(&mut w, &a, bar));
        let wide = |w: &mut Window, a: &App| {
            let (content, ..) = place(w, a).inside.unwrap();
            content.width > WINDOW.width
        };
        assert!(a.current().wrap && !wide(&mut w, &a));
        let _ = a.update(Msg::Wrap);
        assert!(wide(&mut w, &a), "the line goes on sideways");
        assert!(switch(&mut w, &a, bar), "and the way back stays");
    }

    #[test]
    fn a_line_that_fits_a_page_can_be_too_long_for_a_card() {
        let one = |letters: usize| {
            let line = "x".repeat(letters);
            format!("--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1 @@\n+{line}\n")
        };
        let mut w = Window::new();
        let room = place(&mut w, &page(&one(1), 1)).side.unwrap().0.width;
        let fits = |n: &usize| !diff::read(&one(*n)).0[0].too_long(room);
        let patch = one((1..999).take_while(fits).last().unwrap());
        let mut a = page(&patch, 1);
        let bar = title(&mut w, &a);
        assert!(!switch(&mut w, &a, bar));
        a.tab().answer(Git {
            patch: patch.repeat(2),
            ..Git::default()
        });
        assert!(switch(&mut w, &a, bar));
    }
}
