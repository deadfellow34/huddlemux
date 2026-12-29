#![windows_subsystem = "windows"]
mod app;
#[path = "../../src/app_icon.rs"]
mod app_icon;
mod icon;
mod install;
mod keys;
mod layout;
mod menu;
mod order;
mod picture;
mod theme;
mod view;
mod words;

use app::{Action, App};
use iced::{Size, Task, font::Weight, window};
use order::Order;
use std::process::ExitCode;

const FONTS: [&[u8]; 3] = [
    include_bytes!("../../fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../../fonts/inter/Inter-Medium.ttf"),
    include_bytes!("../../fonts/inter/Inter-SemiBold.ttf"),
];

fn main() -> ExitCode {
    // A word that is no text is one that nobody knows.
    let words = std::env::args_os().skip(1);
    let words: Vec<_> = words.map(|w| w.to_string_lossy().into_owned()).collect();
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    match order::read(&words) {
        Order::Window { renews } => open(renews),
        Order::Quiet {
            mode,
            folders,
            close,
        } => u8::from(install::run(mode, folders, close).is_err()).into(),
        Order::Unknown => 2.into(),
    }
}

fn open(renews: bool) -> ExitCode {
    let begin = move || {
        let app = App {
            renews,
            ..App::default()
        };
        let probe = Task::perform(async { install::probe_env() }, Action::EnvReady);
        (app, Task::batch([app_icon::show(), probe]))
    };
    let window = window::Settings {
        size: Size::new(760., 660.),
        min_size: Some(Size::new(660., 540.)),
        exit_on_close_request: false,
        ..Default::default()
    };
    let settings = iced::Settings {
        default_font: theme::font(Weight::Normal),
        antialiasing: true,
        ..Default::default()
    };
    let result = iced::application(begin, app::update, view::view)
        .title("Huddlemux Kurulumu")
        .theme(|_: &App| theme::window())
        .settings(iced::Settings {
            fonts: FONTS.map(Into::into).into(),
            ..settings
        })
        .window(window)
        .subscription(app::subscription)
        .run();
    u8::from(result.is_err()).into()
}
