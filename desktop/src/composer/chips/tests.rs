use super::*;
use crate::{
    app::Doc,
    composer::modes::Act as Pick,
    testing::{WINDOW, renderer},
};
use huddlemux_core::{
    connection::{Connection, Profile},
    mode::Mode,
};
use iced::{
    Size,
    advanced::{layout::Limits, widget::Tree},
};

const LONG: &str = "Düzenlemeler serbest";
/// The narrowest layout there is: the smallest window at a large interface size.
const LEAST: f32 = 608.;

fn app(conn: Connection) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.left = false;
    let t = a.tab();
    t.chat.connection = conn;
    t.chat.cwd = "/proje".into();
    a
}
/// What the parts of the line take, however wide the chat is.
fn taken(a: &App, r: &iced::Renderer) -> f32 {
    const ENDLESS: f32 = 5000.;
    let mut line = a.controls(a.ink());
    let mut tree = Tree::new(&line);
    let limits = Limits::new(Size::ZERO, Size::new(ENDLESS, 60.));
    let node = line.as_widget_mut().layout(&mut tree, r, &limits);
    let widths = node.children().iter().map(|n| n.bounds().width);
    ENDLESS - widths.fold(0., f32::max)
}

#[test]
fn what_tells_most_keeps_its_words_longest() {
    let needs = [140., 60., 30., 30., 60.];
    let words = |free| {
        let r = share(free, needs);
        [r.mode, r.effort, r.plan, r.full, r.arrows]
    };
    assert_eq!(words(320.), [true; 5]);
    assert_eq!(words(319.), [true, true, true, true, false]);
    assert_eq!(words(259.), [true, true, true, false, false]);
    assert_eq!(words(200.), [true, true, false, false, false]);
    assert_eq!(words(140.), [true, false, false, false, false]);
    // Without room for the name of the mode the others use what is left.
    assert_eq!(words(100.), [false, true, true, false, false]);
    assert_eq!(words(-1.), [false; 5]);
}
#[test]
fn the_line_never_needs_more_than_the_box_has() {
    let r = renderer();
    for conn in Connection::ALL {
        let mut a = app(*conn);
        for (model, level) in [
            (None, None),
            (Some("claude-opus-5-6"), Some("xhigh")),
            (Some("gpt-6.3-codex"), Some("auto")),
        ] {
            let t = a.tab();
            t.chat.model = model.map(str::to_owned);
            t.chat.effort = level.map(str::to_owned);
            for mode in [Mode::Provider, Mode::Ask, Mode::Edits, Mode::Auto] {
                let _ = a.update(Pick::Pick(mode).into());
                let mut width = LEAST;
                while width < 1100. {
                    a.width = width;
                    for busy in [false, true] {
                        a.tab().busy = busy;
                        let (needs, has) =
                            (taken(&a, &r), a.chat_width() - 2. * super::super::BESIDE);
                        assert!(
                            needs <= has,
                            "{conn:?} {model:?} {mode:?} {width} {busy}: {needs} of {has}"
                        );
                    }
                    width += 23.
                }
            }
        }
    }
}
#[test]
fn simple_mode_keeps_permissions_and_effort_selection_available() {
    let mut a = app(Connection::Claude);
    a.width = 1100.;
    a.tab().chat.model = Some("claude-opus-5-6".into());
    a.tab().chat.effort = Some("xhigh".into());
    let count = |a: &App| a.chips(a.worded(), a.ink()).len();
    let all = count(&a);
    assert!(a.chip_effort().is_some());
    let _ = a.slash("/simple");
    assert_eq!(a.chip_effort(), None);
    assert!(a.mode_shown().is_some());
    assert!(count(&a) < all);
    assert!(a.effort_level().is_some());
    // The same switch stands in the settings.
    let _ = a.update(crate::preferences::Set::Simple(false).into());
    assert_eq!(count(&a), all);
    let _ = a.update(crate::preferences::Set::Simple(true).into());
    assert!(a.prefs.simple && count(&a) < all);
    let _ = a.slash("/expert");
    assert_eq!(count(&a), all);
}

#[test]
fn a_small_window_still_names_the_mode_and_the_effort() {
    let mut a = app(Connection::Claude);
    a.tab().chat.model = Some("claude-opus-5-6".into());
    a.tab().chat.effort = Some("xhigh".into());
    let _ = a.update(Pick::Pick(Mode::Edits).into());
    assert_eq!(a.mode_shown().unwrap().1, LONG);
    a.width = 760.;
    let words = a.worded();
    assert!(words.mode && words.effort, "{words:?}");
    a.width = 1100.;
    assert!(a.worded().full);
}
#[test]
fn the_ring_counts_what_is_left_like_the_quota() {
    let mut a = app(Connection::Claude);
    a.width = 1100.;
    a.tab().add_doc(Doc::new(true, "Soru".into()));
    a.tab().add_doc(Doc::new(false, "Yanıt".into()));
    a.tab().state.context = Some(82_000);
    a.tab().state.capacity = Some(200_000);
    let mut w = crate::testing::Window::new();
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == "%59 kaldı"), "{texts:?}");
}
#[test]
fn the_start_page_does_not_name_the_assistant_twice() {
    let mut a = app(Connection::Claude);
    assert_eq!(a.who(), "Claude");
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = crate::probes::Probes::sample(&dir, 0);
    assert!(a.names_partners());
    assert_eq!(a.who(), "Model: otomatik");
    a.tab().chat.model = Some("claude-opus-5-6".into());
    assert_eq!(a.who(), "Opus 5.6");
    // The pills are gone once the chat has begun.
    a.tab().chat.model = None;
    a.tab().add_doc(Doc::new(true, "Soru".into()));
    assert_eq!(a.who(), "Claude");
}
#[test]
fn an_acp_agent_shows_its_own_mode() {
    let mut a = app(Connection::LocalAcp(Profile::Copilot));
    assert!(a.current().own_mode().is_none());
    let mode = &mut a.tab().options.mode;
    mode.items = vec![
        ("plan".into(), "Plan".into()),
        ("agent".into(), "Agent".into()),
    ];
    mode.current = "agent".into();
    assert_eq!(a.current().own_mode(), Some("Agent"));
}

#[test]
fn live_shortcut_and_stop_fit_together_at_typical_chat_widths() {
    let r = renderer();
    let mut a = app(Connection::Codex);
    let t = a.tab();
    t.busy = true;
    t.turn = 1;
    t.begin_attempt("Test".into(), None);
    t.followups.can_steer = true;
    t.chat.model = Some("gpt-6.3-codex".into());
    t.chat.effort = Some("xhigh".into());
    t.draft = iced::widget::text_editor::Content::with_text("Şunu da kontrol et");
    for width in [608., 720., 940., 1320.] {
        a.width = width;
        a.tab().agent_limit = std::num::NonZeroU8::new(255);
        let needs = taken(&a, &r);
        let has = a.chat_width() - 2. * super::super::BESIDE;
        assert!(needs <= has, "{width}: {needs} of {has}");
        assert_eq!(a.live_button(), a.chat_width() >= 580.);
    }
}
