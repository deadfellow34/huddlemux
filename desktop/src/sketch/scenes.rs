//! Pictures of the drawing editor. Never compiled into the shipped app.
use super::{Act, Dot, Thick, Tool};
use crate::{
    app::{App, Msg},
    visual::showcase::{Scene, scene},
};
use iced::Task;

/// A pull with the pointer, in points of the picture of 1280 x 800.
fn drag(app: &mut App, tool: Tool, ink: usize, (a, b): ((f32, f32), (f32, f32))) {
    let dot = |(x, y)| Dot { x, y };
    for act in [
        Act::Tool(tool),
        Act::Ink(ink),
        Act::Down(dot(a)),
        Act::Move(dot(b)),
        Act::Up,
    ] {
        let _ = app.update(act.into());
    }
}
fn open(app: &mut App) -> Task<Msg> {
    let first = app.current().pictures.first().map(|shot| shot.key());
    first.map_or(Task::none(), |key| app.update(Act::Open(key).into()))
}
fn read(app: &App) -> bool {
    let sketch = match &app.extra.card {
        Some(crate::extra::Card::Sketch(sketch)) => sketch,
        _ => return false,
    };
    sketch.picture.is_some()
}

pub(crate) const SCENES: &[Scene] = &[
    Scene {
        name: "show-sketch-box",
        setup: crate::pictures::boxed,
        ready: |app| app.current().pictures.iter().all(|shot| shot.drawn()),
    },
    Scene {
        name: "show-sketch-new",
        setup: open,
        ready: read,
    },
    scene("show-sketch-drawn", |app| {
        drag(app, Tool::Frame, 0, ((1040., 200.), (1220., 246.)));
        drag(app, Tool::Arrow, 0, ((880., 420.), (1050., 262.)));
        drag(app, Tool::Blur, 0, ((60., 290.), (330., 320.)));
        drag(app, Tool::Number, 3, ((60., 150.), (60., 150.)));
        drag(app, Tool::Number, 3, ((60., 230.), (60., 230.)));
        let _ = app.update(Act::Thick(Thick::Wide).into());
        drag(app, Tool::Pen, 1, ((440., 480.), (700., 500.)));
        let _ = app.update(Act::Thick(Thick::Middle).into());
        drag(app, Tool::Words, 0, ((640., 430.), (640., 430.)));
        let _ = app.update(Act::Write("Bu neden sarı?".into()).into());
        app.update(Act::Written.into())
    }),
    scene("show-sketch-words", |app| {
        drag(app, Tool::Words, 4, ((420., 600.), (420., 600.)));
        app.update(Act::Write("Boşluğu azalt".into()).into())
    }),
    scene("show-sketch-crop", |app| {
        let _ = app.update(Act::Written.into());
        for act in [
            Act::Tool(Tool::Crop),
            Act::Down(Dot { x: 30., y: 90. }),
            Act::Move(Dot { x: 1250., y: 560. }),
        ] {
            let _ = app.update(act.into());
        }
        Task::none()
    }),
    scene("show-sketch-leave", |app| {
        let _ = app.update(Act::Up.into());
        app.update(Act::Leave.into())
    }),
    Scene {
        name: "show-sketch-done",
        setup: |app| {
            let _ = app.update(Act::Stay.into());
            app.update(Act::Done.into())
        },
        ready: |app| {
            let t = app.current();
            !t.opening.pending() && t.pictures.iter().all(|shot| shot.drawn())
        },
    },
];
