//! No test begins the real work: what the worker would tell is put in its place.
use super::*;
use iced::Size;

fn working() -> App {
    let mut app = App::default();
    let _ = act(&mut app, Action::EnvReady(EnvInfo::default()));
    let state = ProgressState::new(app.mode);
    app.work = Some(Work {
        deed: Deed::Update,
        before: true,
        began: Instant::now(),
        elapsed: Duration::ZERO,
        shown: 0.0,
        percent: 0.0,
        label: state.current_label.clone(),
        stages: state.stages.clone(),
        logs: Vec::new(),
        end: None,
        opened: false,
        stuck: false,
        held: false,
        copied: false,
        shared: Arc::new(Mutex::new(state)),
    });
    app
}
fn tell(app: &App, tell: impl FnOnce(&mut ProgressState)) {
    let work = app.work.as_ref().unwrap();
    tell(&mut work.shared.lock().unwrap())
}
fn end(app: &mut App, outcome: Result<InstallSummary, Failure>) {
    tell(app, |state| state.finished = Some(outcome));
    let _ = act(app, Action::Tick);
}

#[test]
fn while_it_runs_it_says_one_sentence_and_the_window_stays() {
    let mut app = working();
    assert!(app.running() && app.primary().is_none());
    tell(&app, |state| {
        state.percent = 0.5;
        state.current_label = "Dosyalar yerleştiriliyor".into();
    });
    let _ = act(&mut app, Action::Tick);
    let work = app.work.as_ref().unwrap();
    assert!(work.shown > 0.0 && work.shown < 0.5);
    assert_eq!(app.lines()[0].text, "Dosyalar yerleştiriliyor");
    let _ = act(&mut app, Action::Close);
    assert_eq!(app.lines().len(), 2);
    // Neither a second start nor the way back.
    let _ = act(&mut app, Action::Install);
    let _ = act(&mut app, Action::Back);
    let _ = act(&mut app, Action::Choose(Mode::Remove));
    assert!(app.running() && app.mode == Mode::Both);
}

#[test]
fn a_concurrent_update_returns_to_the_current_version_prompt() {
    let mut app = working();
    app.renews = true;
    end(
        &mut app,
        Err(Failure {
            code: 1,
            phase: install::CHANGED,
            left: Default::default(),
            text: String::new(),
        }),
    );
    assert!(app.work.is_none() && !app.renews && !app.probed);
    let newer = EnvInfo {
        has_gui: true,
        gui_version: Some("999.0.0".into()),
        ..Default::default()
    };
    let _ = act(&mut app, Action::EnvReady(newer));
    assert_eq!(app.deed(), Deed::Downgrade);
    assert_eq!(app.primary().unwrap().0, "Eski sürüme dön");
}

#[test]
fn a_partial_rollback_keeps_its_recovery_information_until_the_user_returns() {
    let mut app = working();
    app.env.has_gui = true;
    app.env.gui_version = Some("0.1.0".into());
    end(
        &mut app,
        Err(Failure {
            code: 1,
            phase: "Geri yükleme doğrulanamadı",
            left: install::Left::Files,
            text: "Önceki dosyanın yedeği".into(),
        }),
    );
    // A file that could not be put back changes the result of the next probe.
    let _ = act(&mut app, Action::EnvReady(EnvInfo::default()));
    assert!(app.details && app.work.is_some());
    assert!(app.lines()[0].text.contains("geri konamadı"));
    let _ = act(&mut app, Action::CopyLog);
    assert!(app.work.as_ref().unwrap().copied);
    assert!(matches!(app.primary(), Some((_, Action::Back))));
    let _ = act(&mut app, Action::Back);
    assert!(app.options && app.work.is_none() && !app.env.has_gui);
}

#[test]
fn an_error_opens_its_log_and_can_be_tried_again() {
    let mut app = working();
    let failure = Failure {
        code: 32,
        phase: "Çalışan süreçler",
        left: Default::default(),
        text: "Kurulum durdu".into(),
    };
    end(&mut app, Err(failure));
    assert!(app.details && !app.running());
    assert_eq!(app.title(), "Güncellenemedi");
    let (word, action) = app.primary().unwrap();
    assert_eq!(word, "Yeniden dene");
    assert!(matches!(action, Action::Install));
    // It has no log lines here, so the message itself is copied.
    let _ = act(&mut app, Action::CopyLog);
    assert!(app.work.as_ref().unwrap().copied);
    let _ = act(&mut app, Action::Back);
    assert!(app.work.is_none() && app.options);
}

#[test]
fn a_success_offers_to_open_only_what_is_there() {
    for (can_launch, word) in [(true, "Huddlemux’u aç"), (false, "Kapat")] {
        let mut app = working();
        app.opens = false;
        let summary = InstallSummary {
            headline: "Huddlemux hazır",
            elapsed: Duration::from_secs(3),
            can_launch,
        };
        end(&mut app, Ok(summary));
        assert!(!app.details && !app.running());
        assert_eq!(app.title(), "Huddlemux hazır");
        assert_eq!(app.primary().unwrap().0, word);
        let work = app.work.as_ref().unwrap();
        assert_eq!((work.shown, work.elapsed.as_secs()), (1.0, 3));
    }
}

#[test]
fn an_update_that_must_not_begin_by_itself_waits_for_the_user() {
    let mut app = App {
        renews: true,
        ..App::default()
    };
    // Nothing is installed, so there is nothing to renew.
    let _ = act(&mut app, Action::EnvReady(EnvInfo::default()));
    assert!(!app.renews && app.work.is_none());
    assert_eq!(app.primary().unwrap().0, "Kur");
}

#[test]
fn the_scene_is_drawn_one_at_a_time_and_the_last_size_wins() {
    let mut app = App::default();
    let sizes = [Size::new(400.0, 300.0), Size::new(420.0, 320.0)];
    let _ = update(&mut app, Action::Resized(sizes[0]));
    assert!(!app.paint.busy, "the scale is not known yet");
    let _ = update(&mut app, Action::Scaled(1.0));
    let first = app.paint.canvas;
    assert!(app.paint.busy && app.paint.picture.is_none());
    let _ = update(&mut app, Action::Resized(sizes[1]));
    let _ = update(&mut app, Action::Drawn(Arc::new(Backdrop::new(first))));
    // The picture of the old size is shown, and the new one is on its way.
    let shown = |app: &App| app.paint.picture.as_ref().unwrap().wish.canvas;
    assert!(app.paint.busy && shown(&app) == first);
    let last = app.paint.canvas;
    let _ = update(&mut app, Action::Drawn(Arc::new(Backdrop::new(last))));
    assert!(!app.paint.busy && shown(&app) == last);
}

#[test]
fn a_panel_that_grows_is_drawn_at_once_and_a_tick_draws_nothing() {
    let mut app = App::default();
    let _ = act(&mut app, Action::EnvReady(EnvInfo::default()));
    let _ = act(&mut app, Action::Resized(Size::new(660.0, 540.0)));
    let _ = act(&mut app, Action::Scaled(1.0));
    let back = Arc::new(Backdrop::new(app.paint.canvas));
    let _ = update(&mut app, Action::Drawn(back));
    let picture = |app: &App| app.paint.picture.clone().unwrap();
    let small = picture(&app);
    let _ = update(&mut app, Action::Tick);
    let _ = update(&mut app, Action::Key(Key::Next));
    assert_eq!(picture(&app).handle, small.handle);
    let _ = update(&mut app, Action::Options);
    assert!(picture(&app).wish.panel.height > small.wish.panel.height);
    assert_eq!(picture(&app).wish.panel, app.frame(app.paint.canvas).panel);
}
