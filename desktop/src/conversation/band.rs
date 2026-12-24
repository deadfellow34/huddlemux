//! The band under a tools-only answer: held while the turn runs, so its end
//! does not move the list, with the clocks on or off.
use super::ACTIONS_H;
use crate::{app::App, worker::Output};
use huddlemux_core::stream::{Event, Tool};
use iced::{
    Size,
    advanced::{layout::Limits, renderer::Headless, widget::Tree},
};

/// Chat column width of a 900 px window.
const COLUMN: f32 = 736.;
const TALL: f32 = 10_000.;

fn renderer() -> iced::Renderer {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime
        .block_on(<iced::Renderer as Headless>::new(
            crate::theme::face(),
            iced::Pixels(14.),
            Some("tiny-skia"),
        ))
        .unwrap()
}

/// Height of answer `i` laid out in the chat column.
fn height(a: &App, i: usize, r: &iced::Renderer) -> f32 {
    let d = &a.current().docs[i];
    let mut el = a.answer(i, d, a.ink());
    let mut tree = Tree::new(&el);
    el.as_widget_mut()
        .layout(
            &mut tree,
            r,
            &Limits::new(Size::ZERO, Size::new(COLUMN, TALL)),
        )
        .size()
        .height
}

/// A live turn that only runs a command. Its summary row is collapsed, one
/// title line live and finished, so only the band can change the height.
fn tools_turn(clocks: bool) -> (App, usize) {
    let (mut a, _) = App::new();
    a.prefs.clock = clocks;
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("Testleri çalıştır".into(), None);
    t.apply_output(Output::Notice(Event::Tool(Tool {
        id: "x".into(),
        kind: "commandExecution".into(),
        status: "in_progress".into(),
        detail: "cargo test --locked".into(),
        ..Default::default()
    })));
    let a0 = t.attempt().unwrap();
    a0.expanded = Some(false);
    let i = t.docs.len() - 1;
    (a, i)
}

#[test]
fn tools_only_turn_keeps_its_band_height_when_it_ends() {
    let r = renderer();
    let mut live = vec![];
    for clocks in [true, false] {
        let (mut a, i) = tools_turn(clocks);
        let before = height(&a, i, &r);
        let chat = a.current().chat.clone();
        a.tab().apply_output(Output::Done(Box::new(chat), Ok(())));
        let a0 = a.current().docs[i].attempt.as_ref().unwrap();
        assert!(a0.end.is_some() && a0.failure.is_none());
        assert_eq!(height(&a, i, &r), before, "clocks {clocks}");
        if clocks {
            // An end that was not observed keeps the band, without a clock.
            a.tab().docs[i].attempt.as_mut().unwrap().ended = None;
            assert_eq!(height(&a, i, &r), before);
        }
        live.push(before);
    }
    // The band is there with the clocks only.
    assert_eq!(live[0] - live[1], ACTIONS_H);
}
