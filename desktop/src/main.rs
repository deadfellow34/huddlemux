#![cfg_attr(windows, windows_subsystem = "windows")]
mod above;
mod accounts;
mod aide;
mod alert;
mod alike;
mod alone;
mod along;
mod anew;
mod answer;
mod apart;
mod app;
#[cfg(windows)]
mod app_icon;
mod arrive;
mod author;
mod awake;
mod beside;
mod bleed;
mod board;
mod branch;
mod broken;
mod busy_line;
mod cap;
mod chores;
mod clock;
mod compare;
mod composer;
mod console;
mod conversation;
#[cfg(not(feature = "visual-test"))]
mod crash;
mod data;
mod details;
mod dialog;
mod diff;
mod digest;
mod drawing;
mod earlier;
mod elsewhere;
mod errand;
mod export;
mod extra;
mod fade;
mod fast_cache;
mod find;
mod fit;
mod follow;
mod fonts;
mod free;
mod git;
mod glyphs;
mod goal;
mod graphics;
mod grip;
mod header;
mod held;
mod jobs;
mod keep;
mod kit;
mod labels;
mod lang;
mod layer;
mod layout;
mod ledger;
mod markup;
mod mcp;
mod mini;
mod mosaic;
mod motion;
mod navigation;
mod notes;
mod notify;
mod open;
mod others;
mod own;
mod paint;
mod pair;
mod palette;
mod panel;
mod paths;
mod pdf;
mod permit;
mod pictures;
mod platform;
mod post;
mod preferences;
mod preview;
mod probes;
mod prose;
mod pulse;
mod quote;
mod reader;
mod remind;
mod remote;
mod renewed;
mod returned;
mod rounds;
mod scroll;
mod seek;
mod server;
mod share;
mod shared;
mod sheets;
mod shelf;
mod shell;
mod shells;
mod shortcuts;
mod side;
mod sidebar;
mod size;
mod sketch;
mod smooth;
mod squeeze;
mod ssh;
mod stand;
mod start;
mod steady;
mod storage;
mod stored;
mod story;
mod suite;
mod tasks;
mod team_panel;
mod terminal;
#[cfg(test)]
mod testing;
mod theme;
mod threads;
mod timed;
mod titlebar;
mod titles;
mod toast;
mod touched;
mod transfer;
mod turn;
mod turn_view;
#[cfg(feature = "visual-test")]
mod typecase;
mod usage;
mod veil;
mod view;
#[cfg(feature = "visual-test")]
mod visual;
mod waiting;
mod walk;
mod welcome;
mod work;
mod worker;
use std::{
    cell::Cell,
    io::{self, IsTerminal},
};
/// The app of a user. Tests and pictures never reach the notes of the system.
fn boot(
    prefs: platform::Prefs,
    kept: keep::Start,
    far: Option<ssh::window::Own>,
    alone: Option<alone::Own>,
    place: arrive::Place,
) -> (app::App, iced::Task<app::Msg>) {
    let (mut app, task) = app::App::new();
    #[cfg(windows)]
    let fills = kept.window(prefs.zoomed()).1;
    // The first frame already has the right colours, size and chats.
    app.prefs = prefs;
    app.extra.bar.on = titlebar::wanted();
    graphics::zoom(app.prefs.zoomed());
    let task = iced::Task::batch([task, app.keep_from(kept), app.settle_place(place)]);
    let far = far.map_or_else(iced::Task::none, |own| app.ssh_enter(own));
    let alone = alone.map_or_else(iced::Task::none, |own| app.alone_enter(own));
    let task = iced::Task::batch([task, far, alone, app.waiting_begins()]);
    #[cfg(target_os = "macos")]
    let task = iced::Task::batch([task, keep::listen()]);
    #[cfg(windows)]
    let task = iced::Task::batch([app_icon::show(), app.first_look(fills), task]);
    #[cfg(feature = "visual-test")]
    let real = notify::demo::app();
    #[cfg(not(feature = "visual-test"))]
    let real = true;
    #[cfg(not(feature = "visual-test"))]
    let task = iced::Task::batch([task, app.tell_crash()]);
    if real {
        huddlemux_core::git::snapshot::history::maintain();
        app.alerts.allow()
    }
    (app, task)
}
fn main() -> iced::Result {
    // Not every name of a file is text.
    let text = |arg: std::ffi::OsString| arg.to_string_lossy().into_owned();
    let mut args = std::env::args_os().skip(1).map(text);
    let first = args.next();
    if first.as_deref() == Some("__worker") {
        if io::stdin().is_terminal() {
            std::process::exit(2)
        }
        match huddlemux_core::jobs::worker(
            &args.collect::<Vec<_>>(),
            io::stdin().lock(),
            &mut io::stdout().lock(),
            platform::transport(),
        ) {
            Ok(code) => std::process::exit(code.into()),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1)
            }
        }
    }
    huddlemux_core::system::enable_storage_migration();
    // Before anything is set up: this may be a run that only calls another window.
    let rest: Vec<_> = args.collect();
    let far = match ssh::window::arrive(first.as_deref(), &rest) {
        Some(Ok(own)) => Some(own),
        Some(Err(code)) => std::process::exit(code),
        None => None,
    };
    let alone = match alone::arrive(first.as_deref(), &rest) {
        Some(Ok(own)) => Some(own),
        Some(Err(code)) => std::process::exit(code),
        None => None,
    };
    let place = match (&far, &alone) {
        (Some(_), _) => arrive::Place::default(),
        (_, Some(_)) => arrive::Place::beside(),
        _ => match arrive::arrive(first.as_deref()) {
            Some(place) => place,
            // The window that is open does it.
            None => return Ok(()),
        },
    };
    // While there is no window and no other thread.
    huddlemux_core::quiet::prepare();
    graphics::install();
    #[cfg(not(feature = "visual-test"))]
    {
        crash::watch();
        graphics::repair::watch()
    }
    #[cfg(feature = "visual-test")]
    visual::fail::watch();
    let prefs = platform::Prefs::read();
    let greets = match place.first() && !cfg!(feature = "visual-test") {
        true => welcome::look(huddlemux_core::system::own().ok().as_deref()),
        false => welcome::Start::Quiet,
    };
    lang::choose(prefs.language);
    fonts::prepare(&prefs.face, &prefs.code_face);
    let kept = match (&far, &alone) {
        (Some(own), _) => keep::find_far(&own.profile.id(), &own.profile.before, prefs.resume),
        (_, Some(own)) => alone::begin(own),
        _ => keep::find(prefs.resume),
    };
    let (size, maximized) = kept.window(prefs.zoomed());
    let minimum_size = preferences::minimum_size(prefs.zoomed());
    #[cfg(feature = "visual-test")]
    let size = visual::size(size);
    // Pictures say the same on every computer.
    #[cfg(feature = "visual-test")]
    let _clock = huddlemux_core::time::pin(|_| huddlemux_core::time::ISTANBUL);
    #[cfg(feature = "visual-test")]
    let _notes = notify::demo::start();
    // Read before the window opens, and used once.
    let first = Cell::new(Some((prefs, kept, far, alone, place)));
    let boot = move || {
        let (prefs, kept, far, alone, place) = first.take().unwrap_or_default();
        let (mut app, task) = boot(prefs, kept, far, alone, place);
        app.extra.welcome.start = greets.clone();
        (app, task)
    };
    iced::application(boot, pulse::update, pulse::view)
        .executor::<threads::Threads>()
        .scale_factor(|_: &app::App| graphics::app_scale())
        .theme(app::App::theme)
        .subscription(app::App::subscription)
        .title(app::App::window_title)
        .window(iced::window::Settings {
            size,
            // Windows opens it out of sight and fills the screen there (veil.rs).
            maximized: maximized && !cfg!(windows),
            visible: !cfg!(windows),
            exit_on_close_request: false,
            min_size: Some(minimum_size),
            decorations: !titlebar::wanted(),
            // The shadow and the corners that a window of the system has.
            #[cfg(windows)]
            platform_specific: iced::window::settings::PlatformSpecific {
                undecorated_shadow: true,
                corner_preference: iced::window::settings::platform::CornerPreference::Round,
                ..Default::default()
            },
            ..Default::default()
        })
        .settings(iced::Settings {
            // Present on demand on Metal. The synchronized single-frame queue
            // can hold up the next scroll update across multiple refreshes.
            vsync: !cfg!(target_os = "macos"),
            antialiasing: true,
            default_font: theme::face(),
            default_text_size: iced::Pixels(14.),
            ..Default::default()
        })
        .run()
}
