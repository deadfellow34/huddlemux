#![windows_subsystem = "windows"]
#[path = "../../src/app_icon.rs"]
mod app_icon;
mod install;
mod menu;
use iced::{
    Element,
    Length::Fill,
    Task,
    widget::{button, checkbox, column, container, row, space, text},
};
use install::Mode;
use std::process::{Command, ExitCode};
struct App {
    selected: Option<Mode>,
    /// The menu of a folder offers Ortak.
    folders: bool,
    running: bool,
    result: Option<Result<String, String>>,
}
impl Default for App {
    fn default() -> Self {
        Self {
            selected: None,
            folders: true,
            running: false,
            result: None,
        }
    }
}
#[derive(Debug, Clone)]
enum Action {
    Choose(Mode),
    Folders(bool),
    Install,
    Done(Result<String, String>),
    Launch,
    Folder,
    Copy,
    Close,
}
fn update(app: &mut App, a: Action) -> Task<Action> {
    match a {
        Action::Choose(m) if !app.running => {
            app.selected = Some(m);
            app.result = None
        }
        Action::Folders(on) if !app.running => {
            app.folders = on;
            app.result = None
        }
        Action::Install if !app.running => {
            app.running = true;
            app.result = None;
            let (mode, folders) = (app.selected.unwrap_or(Mode::Both), app.folders);
            return Task::perform(async move { install::run(mode, folders) }, Action::Done);
        }
        Action::Done(r) => {
            app.running = false;
            app.result = Some(r)
        }
        Action::Launch | Action::Folder => {
            if let Ok(root) = install::root() {
                let result = if matches!(a, Action::Launch) {
                    Command::new(install::gui(&root)).spawn()
                } else {
                    let Some(base) = std::env::var_os("SystemRoot") else {
                        return Task::none();
                    };
                    Command::new(std::path::Path::new(&base).join("explorer.exe"))
                        .arg(root)
                        .spawn()
                };
                if result.is_err() {
                    app.result = Some(Err("Konum açılamadı. Kurulum dizinini kontrol et.".into()))
                }
            }
        }
        Action::Copy => {
            if let Some(Err(s)) = &app.result {
                return iced::clipboard::write(s.clone());
            }
        }
        Action::Close if !app.running => return iced::exit(),
        _ => {}
    }
    Task::none()
}
fn view(a: &App) -> Element<'_, Action> {
    let m = a.selected.unwrap_or(Mode::Both);
    let root = install::root().map_or("Kullanıcı klasörü bulunamadı".into(), |p| {
        p.display().to_string()
    });
    let mut items = column![
        text(concat!("Huddlemux   /   ", env!("CARGO_PKG_VERSION"))).size(25),
        text("Yalnız bu kullanıcı için kurulum ve güncelleme").size(17),
        text(root).size(14)
    ]
    .spacing(15);
    for (mode, title) in [
        (Mode::Both, "Masaüstü + CLI"),
        (Mode::Gui, "Yalnız masaüstü"),
        (Mode::Cli, "Yalnız CLI"),
        (Mode::Repair, "Kurulu bileşenleri onar"),
        (Mode::Remove, "Huddlemux’u kaldır · Sohbetleri koru"),
    ] {
        items = items.push(
            button(text(format!(
                "{}  {title}",
                if m == mode { "●" } else { "○" }
            )))
            .width(Fill)
            .padding(9)
            .style(if m == mode {
                button::primary
            } else {
                button::secondary
            })
            .on_press_maybe((!a.running).then_some(Action::Choose(mode))),
        );
    }
    if !matches!(m, Mode::Cli | Mode::Remove) {
        let tick = checkbox(a.folders)
            .label("Klasörlerin sağ tık menüsüne “Huddlemux’ta aç” ekle")
            .on_toggle_maybe((!a.running).then_some(Action::Folders));
        let place = "Windows 11’de “Daha fazla seçenek göster” altında durur.";
        items = items.push(column![tick, text(place).size(13)].spacing(4))
    }
    items = items.push(text("Masaüstü → Huddlemux Desktop      CLI → Huddlemux CLI\\bin").size(13));
    let mut controls = row![].spacing(8);
    if let Some(result) = &a.result {
        match result {
            Ok(s) => {
                items = items.push(text(s));
                if !matches!(m, Mode::Cli | Mode::Remove)
                    && install::root().is_ok_and(|p| install::gui(&p).exists())
                {
                    controls = controls.push(button("Huddlemux’u aç").on_press(Action::Launch))
                }
            }
            Err(s) => {
                items = items.push(text(s).size(14));
                controls = controls
                    .push(button("Ayrıntıları kopyala").on_press(Action::Copy))
                    .push(button("Klasörü aç").on_press(Action::Folder))
            }
        }
    }
    let mut controls = controls
        .push(space().width(Fill))
        .push(button("Kapat").on_press_maybe((!a.running).then_some(Action::Close)));
    if !matches!(a.result, Some(Ok(_))) {
        controls = controls.push(
            button(if a.running {
                "İşleniyor…"
            } else if a.result.is_some() {
                "Yeniden dene"
            } else if m == Mode::Remove {
                "Kaldır"
            } else if m == Mode::Repair {
                "Onar"
            } else {
                "Kur / Güncelle"
            })
            .on_press_maybe((!a.running).then_some(Action::Install)),
        )
    }
    container(column![iced::widget::scrollable(items).height(Fill), controls].spacing(20))
        .padding(24)
        .into()
}
fn main() -> ExitCode {
    if let Some(arg) = std::env::args().nth(1) {
        let m = match arg.as_str() {
            "--both" => Mode::Both,
            "--cli" => Mode::Cli,
            "--desktop" => Mode::Gui,
            "--repair" => Mode::Repair,
            "--uninstall" => Mode::Remove,
            _ => return 2.into(),
        };
        let rest: Vec<_> = std::env::args().skip(2).collect();
        let rest: Vec<_> = rest.iter().map(String::as_str).collect();
        let folders = match rest[..] {
            ["--quiet"] => true,
            ["--quiet", "--no-menu"] => false,
            _ => return 2.into(),
        };
        return u8::from(install::run(m, folders).is_err()).into();
    }
    let result = iced::application(|| (App::default(), app_icon::show()), update, view)
        .title("Huddlemux Kurulumu")
        .theme(|_: &App| iced::Theme::Dark)
        .window(iced::window::Settings {
            size: iced::Size::new(660., 670.),
            min_size: Some(iced::Size::new(550., 440.)),
            exit_on_close_request: false,
            ..Default::default()
        })
        .subscription(|_: &App| iced::window::close_requests().map(|_| Action::Close))
        .run();
    u8::from(result.is_err()).into()
}
