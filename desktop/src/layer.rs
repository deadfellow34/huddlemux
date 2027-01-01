//! Keep scroll and editor state alive underneath a modal without passing
//! focus, mouse, IME or keyboard events through to the covered workspace.
use crate::{app::Msg, prose::JOINER, view::El};
use iced::{
    Event, Length, Rectangle, Renderer, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, clipboard, layout, mouse, overlay, renderer,
        widget::{
            Id, Operation, Tree, operate,
            operation::focusable::{Focusable, unfocus},
            tree,
        },
    },
    keyboard::{self, Key, key::Named},
};
use std::{
    any::Any,
    sync::atomic::{AtomicBool, Ordering},
};

/// Escape has ended the preview of a picker, and means nothing else then. The one who notes it
/// and the one who asks are not the same thread, but each test has a mark of its own.
fn taken<T>(look: impl FnOnce(&AtomicBool) -> T) -> T {
    #[cfg(not(test))]
    {
        static TAKEN: AtomicBool = AtomicBool::new(false);
        look(&TAKEN)
    }
    #[cfg(test)]
    {
        thread_local!(static TAKEN: AtomicBool = const { AtomicBool::new(false) });
        TAKEN.with(look)
    }
}
pub(crate) fn take_escape() {
    taken(|mark| mark.store(true, Ordering::Release))
}
pub(crate) fn took_escape() -> bool {
    taken(|mark| mark.swap(false, Ordering::AcqRel))
}

#[derive(Default)]
struct Focus(bool, Option<usize>);
impl Focusable for Focus {
    fn is_focused(&self) -> bool {
        self.0
    }
    fn focus(&mut self) {
        self.0 = true
    }
    fn unfocus(&mut self) {
        *self = Self::default();
    }
}

/// What a covered page is asked: does the keyboard go to something in front?
struct Leave(bool);
/// And: does this operation only look, so that it may go through what covers it?
pub struct Through(pub bool);
/// Puts the keyboard into a field that stands over the page. The message box
/// behind it lets go of it, so that only one caret blinks. Whoever closes the
/// field gives the keyboard back.
pub fn take(field: &'static str) -> Task<Msg> {
    struct Take(Id);
    impl Operation for Take {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
            each(self)
        }
        fn focusable(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
            if id == Some(&self.0) {
                state.focus()
            } else {
                state.unfocus()
            }
        }
        fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Any) {
            if let Some(leave) = state.downcast_mut::<Leave>() {
                leave.0 = true
            }
        }
    }
    operate(Take(Id::new(field))).discard()
}

/// Takes the marks out of copied text that prose.rs puts between typefaces.
struct Plain<'a>(&'a mut dyn Clipboard);
impl Clipboard for Plain<'_> {
    fn read(&self, kind: clipboard::Kind) -> Option<String> {
        self.0.read(kind)
    }
    fn write(&mut self, kind: clipboard::Kind, contents: String) {
        self.0.write(kind, contents.replace(JOINER, ""))
    }
}

struct Scope<'a> {
    content: El<'a>,
    blocked: bool,
    action: Option<Msg>,
    choice: Option<Choice<'a>>,
    anchor: Option<(u64, Rectangle)>,
    /// Report which renderer draws (graphics::Backend) on the next redraw.
    probe: bool,
    /// The root: keys pressed with Cmd do not type.
    root: bool,
}
/// The root of the workspace. `probe` stays in the same tree slot either way,
/// so arming it never shifts widget state.
pub fn background(content: El<'_>, blocked: bool, probe: bool) -> El<'_> {
    El::new(Scope {
        content,
        blocked,
        action: None,
        choice: None,
        anchor: None,
        probe,
        root: false,
    })
}
/// Everything in the window. macOS reports "k" as the text of Cmd+K, and an
/// input would add it to what is written there.
pub fn root(content: El<'_>) -> El<'_> {
    El::new(Scope {
        content,
        blocked: false,
        action: None,
        choice: None,
        anchor: None,
        probe: false,
        root: true,
    })
}
/// The same key press without its text, when it is a shortcut.
fn without_text(event: &Event) -> Option<Event> {
    let Event::Keyboard(keyboard::Event::KeyPressed {
        text: Some(_),
        modifiers,
        ..
    }) = event
    else {
        return None;
    };
    // AltGr is Ctrl and Alt on Windows, and types.
    if !modifiers.command() || modifiers.alt() {
        return None;
    }
    let mut event = event.clone();
    if let Event::Keyboard(keyboard::Event::KeyPressed { text, .. }) = &mut event {
        *text = None
    }
    Some(event)
}
pub fn focusable(content: El<'_>, action: Msg) -> El<'_> {
    El::new(Scope {
        content,
        blocked: false,
        action: Some(action),
        choice: None,
        anchor: None,
        probe: false,
        root: false,
    })
}

struct Choice<'a> {
    labels: Vec<String>,
    selected: Option<usize>,
    apply: Box<dyn Fn(usize) -> Msg + 'a>,
}
/// The native list handles the pointer. Keys preview a value in the same field,
/// without applying a change of language, font or theme until Enter.
pub fn choice<'a>(
    content: El<'a>,
    labels: Vec<String>,
    selected: Option<usize>,
    apply: impl Fn(usize) -> Msg + 'a,
) -> El<'a> {
    if labels.is_empty() {
        return content;
    }
    El::new(Scope {
        content,
        blocked: false,
        action: None,
        choice: Some(Choice {
            labels,
            selected,
            apply: Box::new(apply),
        }),
        anchor: None,
        probe: false,
        root: false,
    })
}
pub fn anchor(content: El<'_>, id: u64, bounds: Rectangle) -> El<'_> {
    El::new(Scope {
        content,
        blocked: false,
        action: None,
        choice: None,
        anchor: Some((id, bounds)),
        probe: false,
        root: false,
    })
}
impl Widget<Msg, Theme, Renderer> for Scope<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Focus>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Focus::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content]);
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], r, limits)
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            r,
            theme,
            style,
            layout,
            if self.blocked {
                mouse::Cursor::Unavailable
            } else {
                cursor
            },
            viewport,
        );
        let focus = tree.state.downcast_ref::<Focus>();
        if (self.action.is_some() || self.choice.is_some()) && focus.0 {
            use iced::advanced::{
                Renderer as _,
                text::{self, Renderer as _},
            };
            let c = crate::theme::colors(theme);
            let bounds = layout.bounds();
            if let Some(choice) = &self.choice
                && let Some(label) = focus.1.and_then(|i| choice.labels.get(i))
            {
                let inner = bounds.shrink(3);
                r.fill_quad(
                    renderer::Quad {
                        bounds: inner,
                        border: iced::Border::default().rounded(6),
                        ..Default::default()
                    },
                    c.active,
                );
                let words = text::Text {
                    content: label.clone(),
                    bounds: inner.size(),
                    size: iced::Pixels(13.),
                    line_height: text::LineHeight::default(),
                    font: r.default_font(),
                    align_x: text::Alignment::Center,
                    align_y: iced::alignment::Vertical::Center,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                };
                if let Some(clip) = inner.intersection(viewport) {
                    r.fill_text(words, inner.center(), c.fg, clip);
                }
            }
            for (gap, color) in [(2., c.bg), (4., c.fg)] {
                r.fill_quad(
                    renderer::Quad {
                        bounds: bounds.expand(gap),
                        border: iced::Border::default()
                            .rounded(8. + gap)
                            .width(2.)
                            .color(color),
                        ..Default::default()
                    },
                    iced::Color::TRANSPARENT,
                );
            }
        }
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        if self.blocked {
            let mut leave = Leave(false);
            op.custom(None, layout.bounds(), &mut leave);
            if leave.0 {
                let content = self.content.as_widget_mut();
                content.operate(&mut tree.children[0], layout, r, &mut unfocus::<()>())
            }
            let mut through = Through(false);
            op.custom(None, layout.bounds(), &mut through);
            if !through.0 {
                return;
            }
        }
        if self.action.is_some() || self.choice.is_some() {
            op.focusable(None, layout.bounds(), tree.state.downcast_mut::<Focus>());
        }
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, r, op);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        let bare = self.root.then(|| without_text(event)).flatten();
        let event = bare.as_ref().unwrap_or(event);
        let redraw = matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        );
        if self.probe && redraw {
            shell.publish(Msg::Graphics(crate::graphics::Event::Backend(
                crate::graphics::Backend::of(r),
            )));
        }
        if self.blocked {
            // A button or a key that was pressed before the dialog came is still let go: the
            // list would go on with the pointer when the dialog has gone, and the terminal
            // would take a click for one with the key.
            let let_go = matches!(
                event,
                Event::Mouse(mouse::Event::ButtonReleased(
                    mouse::Button::Left | mouse::Button::Middle
                )) | Event::Keyboard(keyboard::Event::ModifiersChanged(_))
                    | Event::Window(iced::window::Event::Focused | iced::window::Event::Unfocused)
            );
            if redraw || let_go {
                // It is still in view, and a menu stands where it says that the message
                // box is. The caret and the input method are not its business now, so
                // nothing but its messages gets out, and when it moves on.
                let mut messages = Vec::new();
                let mut inner = Shell::new(&mut messages);
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    layout,
                    mouse::Cursor::Unavailable,
                    r,
                    clipboard,
                    &mut inner,
                    viewport,
                );
                shell.request_redraw_at(inner.redraw_request());
                for msg in messages {
                    shell.publish(msg)
                }
            }
            return;
        }
        if let Some((id, bounds)) = self.anchor
            && redraw
            && layout.bounds() != bounds
        {
            shell.publish(Msg::ComposerSize(id, layout.bounds()));
        }
        let focus = tree.state.downcast_mut::<Focus>();
        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) {
            focus.unfocus();
        }
        if focus.0
            && let Some(choice) = &self.choice
            && let Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(key),
                modifiers,
                repeat,
                ..
            }) = event
            && modifiers.is_empty()
        {
            let len = choice.labels.len();
            let at = focus.1.filter(|i| *i < len).or(choice.selected);
            match key {
                Named::ArrowDown | Named::ArrowRight => {
                    focus.1 = Some(at.map_or(0, |i| (i + 1) % len))
                }
                Named::ArrowUp | Named::ArrowLeft => {
                    focus.1 = Some(at.map_or(len - 1, |i| (i + len - 1) % len))
                }
                Named::Home => focus.1 = Some(0),
                Named::End => focus.1 = Some(len - 1),
                Named::Escape if focus.1.is_some() => {
                    focus.1 = None;
                    take_escape()
                }
                Named::Enter | Named::Space => {
                    if !*repeat {
                        if let Some(i) = focus.1.take().filter(|i| *i < len) {
                            shell.publish((choice.apply)(i));
                        } else {
                            focus.1 = Some(at.unwrap_or(0));
                        }
                    }
                }
                _ => return,
            }
            shell.request_redraw();
            shell.capture_event();
            return;
        }
        if focus.0
            && let Some(action) = &self.action
            && let Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Enter | Named::Space),
                repeat: false,
                ..
            }) = event
        {
            shell.publish(action.clone());
            shell.capture_event();
            return;
        }
        let mut plain = Plain(clipboard);
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            r,
            if self.root { &mut plain } else { plain.0 },
            shell,
            viewport,
        )
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        if self.blocked {
            return mouse::Interaction::None;
        }
        self.content
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        v: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        if self.blocked {
            return None;
        }
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, r, viewport, v)
    }
}

/// Tells that the pointer moved onto the content. Content that scrolls under
/// a resting pointer does not count, so keys and pointer do not fight over a
/// highlighted row. Without a message it only passes everything on.
pub fn pointed(content: El<'_>, onto: Option<Msg>) -> El<'_> {
    El::new(Aware {
        watch: None,
        content,
        onto,
        keys: None,
        held: false,
    })
}
/// Draws the content as if the pointer were on it, so that what appears under the
/// pointer stays in view.
pub fn held(content: El<'_>, on: bool) -> El<'_> {
    El::new(Aware {
        watch: None,
        content,
        onto: None,
        keys: None,
        held: on,
    })
}
type Keys = fn(&Key, keyboard::Modifiers) -> Option<Msg>;
/// Takes some keys before the field that has the focus does.
pub fn keyed(field: El<'_>, keys: Keys) -> El<'_> {
    El::new(Aware {
        watch: None,
        content: field,
        onto: None,
        keys: Some(keys),
        held: false,
    })
}
/// Whether something here has the focus.
struct Focused(bool);
impl Operation for Focused {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        each(self)
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.0 |= state.is_focused()
    }
}
pub fn watch_toast(content: El<'_>, focused: bool) -> El<'_> {
    El::new(Aware {
        content,
        watch: Some(focused),
        onto: None,
        keys: None,
        held: false,
    })
}
struct Aware<'a> {
    watch: Option<bool>,
    content: El<'a>,
    onto: Option<Msg>,
    keys: Option<Keys>,
    held: bool,
}
impl Widget<Msg, Theme, Renderer> for Aware<'_> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }
    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }
    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }
    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree)
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, r, limits)
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let content = self.content.as_widget();
        let cursor = if self.held {
            // A corner is on the content and on nothing in it.
            mouse::Cursor::Available(layout.position())
        } else {
            cursor
        };
        content.draw(tree, r, theme, style, layout, cursor, viewport)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(tree, layout, r, op)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        if matches!(event, Event::Mouse(mouse::Event::CursorMoved { .. }))
            && cursor.is_over(layout.bounds())
            && let Some(onto) = self.onto.take()
        {
            shell.publish(onto)
        }
        let content = self.content.as_widget_mut();
        if let Some(before) = self.watch
            && matches!(
                event,
                Event::Window(iced::window::Event::RedrawRequested(_))
            )
        {
            let mut focused = Focused(false);
            content.operate(tree, layout, r, &mut focused);
            if focused.0 != before {
                shell.publish(Msg::ToastFocus(focused.0));
            }
        }
        if let Some(keys) = self.keys
            && let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event
            && let Some(msg) = keys(key, *modifiers)
        {
            let mut focused = Focused(false);
            content.operate(tree, layout, r, &mut focused);
            if focused.0 {
                shell.publish(msg);
                shell.capture_event();
                return;
            }
        }
        content.update(tree, event, layout, cursor, r, clipboard, shell, viewport)
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        let content = self.content.as_widget();
        content.mouse_interaction(tree, layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        v: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        let content = self.content.as_widget_mut();
        content.overlay(tree, layout, r, viewport, v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_text_has_none_of_our_marks() {
        struct Board(String);
        impl Clipboard for Board {
            fn read(&self, _: clipboard::Kind) -> Option<String> {
                Some(self.0.clone())
            }
            fn write(&mut self, _: clipboard::Kind, contents: String) {
                self.0 = contents
            }
        }
        let mut board = Board(String::new());
        Plain(&mut board).write(
            clipboard::Kind::Standard,
            format!("Ayar ({JOINER}HAVUZ_BOYU{JOINER})."),
        );
        assert_eq!(board.0, "Ayar (HAVUZ_BOYU).");
    }
    #[test]
    fn a_field_over_the_page_takes_the_keyboard_from_the_message_box() {
        use crate::{app::App, palette::Move, side::Act, testing::Window};
        let list = Move::Open(Default::default(), String::new());
        for open in [Act::Open(None).into(), list.into()] {
            let (mut a, _) = App::new();
            let mut w = Window::new();
            w.texts(&a);
            w.focus(&a);
            assert!(w.focused(&a));
            let task = a.update(open);
            w.texts(&a);
            w.carry(&a, task);
            // The page can be asked again, and nobody gave the keyboard back.
            a.tab().side = None;
            a.close_popup();
            w.texts(&a);
            assert!(!w.focused(&a));
        }
    }
    #[test]
    fn a_menu_stays_at_the_message_box_that_moves_behind_it() {
        use crate::{
            app::{App, Menu},
            testing::{WINDOW, Window},
        };
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Size(WINDOW));
        let _ = a.update(Msg::Menu(Menu::Model));
        let mut w = Window::new();
        w.texts(&a);
        w.settle(&mut a);
        let before = a.current().composer_bounds;
        assert!(before.height > 0.);
        a.tab().draft = iced::widget::text_editor::Content::with_text("bir\niki\nüç\ndört");
        w.settle(&mut a);
        let after = a.current().composer_bounds;
        assert!(after.y < before.y && after.height > before.height);
        // Nothing behind the menu can be used meanwhile.
        let words = w.texts(&a);
        assert!(!words.contains(&"Yeni sohbet".into()), "{words:?}");
    }
}
