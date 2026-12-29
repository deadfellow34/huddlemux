//! The keyboard. iced gives buttons no focus of their own, so the window keeps it: Tab walks
//! through what can be pressed now, Enter and Space press it, the arrows choose in the list.
use crate::{
    app::{self, Action, App},
    install::Mode,
};
use iced::{
    Task,
    keyboard::{self, Modifiers, key::Named},
};

pub const MODES: [Mode; 5] = [Mode::Both, Mode::Gui, Mode::Cli, Mode::Repair, Mode::Remove];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// The whole list. The arrows go through it.
    Modes,
    Folders,
    Opens,
    Options,
    CopyLog,
    Folder,
    Details,
    Back,
    Primary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Next,
    Before,
    Up,
    Down,
    Enter,
    Space,
    Escape,
}

impl Key {
    pub fn read(key: &keyboard::Key, modifiers: Modifiers, repeat: bool) -> Option<Self> {
        let keyboard::Key::Named(named) = key else {
            return None;
        };
        if modifiers.control() || modifiers.alt() || modifiers.logo() {
            return None;
        }
        match named {
            Named::Tab if modifiers.shift() => Some(Self::Before),
            Named::Tab => Some(Self::Next),
            Named::ArrowUp => Some(Self::Up),
            Named::ArrowDown => Some(Self::Down),
            // A key that is held down must not press what comes up next.
            Named::Enter if !repeat => Some(Self::Enter),
            Named::Space if !repeat => Some(Self::Space),
            Named::Escape if !repeat => Some(Self::Escape),
            _ => None,
        }
    }
}

/// What Tab walks through now, in the order in which it is read.
pub fn stops(app: &App) -> Vec<Control> {
    let mut stops = Vec::new();
    match &app.work {
        None if !app.probed => return stops,
        None => {
            if app.options {
                stops.push(Control::Modes);
                if app.env.includes_gui(app.mode) {
                    stops.extend([Control::Folders, Control::Opens]);
                }
            }
            stops.push(Control::Options);
        }
        Some(work) => {
            if app.details {
                stops.extend([Control::CopyLog, Control::Folder]);
            }
            stops.push(Control::Details);
            if work.end.is_some() {
                stops.push(Control::Back);
            }
        }
    }
    if app.primary().is_some() {
        stops.push(Control::Primary);
    }
    stops
}

pub fn press(app: &mut App, key: Key) -> Task<Action> {
    let stops = stops(app);
    let focus = app.focus.filter(|focus| stops.contains(focus));
    match key {
        Key::Next | Key::Before => app.focus = walk(&stops, focus, key == Key::Next),
        Key::Up | Key::Down if focus == Some(Control::Modes) => {
            let at = MODES.iter().position(|mode| *mode == app.mode).unwrap_or(0);
            let to = if key == Key::Down { at + 1 } else { at + 4 };
            return app::pressed(app, Action::Choose(MODES[to % MODES.len()]));
        }
        Key::Up | Key::Down => {}
        Key::Escape => return escape(app),
        // In the list Enter goes on, as it does where nothing has the focus.
        Key::Enter if matches!(focus, None | Some(Control::Modes)) => {
            return activate(app, Control::Primary);
        }
        Key::Enter | Key::Space => {
            if let Some(focus) = focus {
                return activate(app, focus);
            }
        }
    }
    Task::none()
}
fn walk(stops: &[Control], focus: Option<Control>, on: bool) -> Option<Control> {
    let last = stops.len().checked_sub(1)?;
    let at = focus.and_then(|focus| stops.iter().position(|stop| *stop == focus));
    let to = match (at, on) {
        (None, true) => 0,
        (None, false) => last,
        (Some(at), true) => (at + 1) % stops.len(),
        (Some(at), false) => at.checked_sub(1).unwrap_or(last),
    };
    Some(stops[to])
}
fn activate(app: &mut App, control: Control) -> Task<Action> {
    let action = match control {
        Control::Modes => return Task::none(),
        Control::Folders => Action::Folders,
        Control::Opens => Action::Opens,
        Control::Options => Action::Options,
        Control::CopyLog => Action::CopyLog,
        Control::Folder => Action::Folder,
        Control::Details => Action::Details,
        Control::Back => Action::Back,
        Control::Primary => match app.primary() {
            Some((_, action)) => action,
            None => return Task::none(),
        },
    };
    app::pressed(app, action)
}
/// What is open closes first, and then the window. While it runs the window stays.
fn escape(app: &mut App) -> Task<Action> {
    let action = match &app.work {
        None if app.options => Action::Options,
        Some(_) if app.details => Action::Details,
        _ => Action::Close,
    };
    app::pressed(app, action)
}

#[cfg(test)]
mod tests;
