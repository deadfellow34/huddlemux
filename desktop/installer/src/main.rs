#![windows_subsystem = "windows"]
#[path = "../../src/app_icon.rs"]
mod app_icon;
mod install;
mod menu;
mod theme;

use iced::{
    Alignment::Center,
    Color, Element,
    Length::{Fill, Fixed},
    Padding, Subscription, Task,
    font::Weight,
    widget::{button, checkbox, column, container, progress_bar, row, scrollable, space, text},
};
use install::{
    EnvInfo, InstallSummary, LogEntry, LogLevel, Mode, ProgressState, Stage, StageStatus,
};
use std::{
    process::{Command, ExitCode},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const INTER_REGULAR: &[u8] = include_bytes!("../../fonts/inter/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../../fonts/inter/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../fonts/inter/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../fonts/inter/Inter-Bold.ttf");

struct App {
    selected: Mode,
    /// Add "Huddlemux'ta aç" to folder context menus.
    folders: bool,
    /// Automatically launch Huddlemux Desktop after a successful install/update/repair.
    auto_launch: bool,
    /// Huddlemux has started this for an update: it begins by itself and leaves by itself.
    renews: bool,
    env: EnvInfo,
    probed: bool,
    running: bool,
    progress_shared: Option<Arc<Mutex<ProgressState>>>,
    display_pct: f32,
    target_pct: f32,
    current_label: String,
    started_at: Option<Instant>,
    elapsed: Duration,
    stages: Vec<Stage>,
    logs: Vec<LogEntry>,
    result: Option<Result<InstallSummary, String>>,
    launched_auto: bool,
    copied_note: bool,
}

impl Default for App {
    fn default() -> Self {
        Self {
            selected: Mode::Both,
            folders: true,
            auto_launch: true,
            renews: false,
            env: EnvInfo::default(),
            probed: false,
            running: false,
            progress_shared: None,
            display_pct: 0.0,
            target_pct: 0.0,
            current_label: String::new(),
            started_at: None,
            elapsed: Duration::ZERO,
            stages: Vec::new(),
            logs: Vec::new(),
            result: None,
            launched_auto: false,
            copied_note: false,
        }
    }
}

#[derive(Debug, Clone)]
enum Action {
    EnvReady(EnvInfo),
    Choose(Mode),
    Folders(bool),
    AutoLaunch(bool),
    Install,
    Tick,
    Back,
    Launch,
    Folder,
    CopyLog,
    Close,
}

fn spawn_gui() -> Result<(), String> {
    let root = install::root().map_err(|_| "Kurulum klasörü bulunamadı.".to_owned())?;
    // Not in the folder of the setup: that one could not be removed as long as Huddlemux runs.
    let gui = install::gui(&root);
    Command::new(&gui)
        .current_dir(gui.parent().unwrap_or(&root))
        .spawn()
        .map(|_| ())
        .map_err(|_| "Huddlemux açılamadı. Kurulum dizinini kontrol et.".to_owned())
}

fn update(app: &mut App, action: Action) -> Task<Action> {
    match action {
        Action::EnvReady(env) => {
            app.env = env;
            app.probed = true;
            if app.renews && app.result.is_none() {
                match app.env.renewal() {
                    Some(mode) => {
                        (app.selected, app.folders) = (mode, install::in_menu());
                        return update(app, Action::Install);
                    }
                    None => app.renews = false,
                }
            }
        }
        Action::Choose(m) if !app.running => {
            app.selected = m;
            app.copied_note = false;
        }
        Action::Folders(on) if !app.running => {
            app.folders = on;
        }
        Action::AutoLaunch(on) if !app.running => {
            app.auto_launch = on;
        }
        Action::Install if !app.running && app.probed => {
            let mode = app.selected;
            let folders = app.folders;
            let shared = Arc::new(Mutex::new(ProgressState::new(mode)));
            if let Ok(st) = shared.lock() {
                app.stages = st.stages.clone();
                app.logs.clear();
                app.current_label = st.current_label.clone();
                app.target_pct = st.percent;
            }
            app.display_pct = 0.02;
            app.started_at = Some(Instant::now());
            app.elapsed = Duration::ZERO;
            app.result = None;
            app.launched_auto = false;
            app.copied_note = false;
            app.running = true;
            app.progress_shared = Some(shared.clone());

            std::thread::spawn(move || {
                // Request graceful shutdown of the selected installation only.
                let outcome = install::run_live(mode, folders, true, shared.clone());
                if let Ok(mut st) = shared.lock() {
                    if outcome.is_ok() {
                        st.percent = 1.0;
                    }
                    st.finished = Some(outcome);
                }
            });
        }
        Action::Tick => {
            if let Some(shared) = &app.progress_shared
                && let Ok(mut st) = shared.lock()
            {
                app.target_pct = st.percent;
                app.current_label = st.current_label.clone();
                app.stages = st.stages.clone();
                app.logs = st.logs.clone();
                if let Some(started) = app.started_at {
                    app.elapsed = started.elapsed();
                }
                let done = st.finished.take();
                drop(st);
                if let Some(outcome) = done {
                    app.running = false;
                    if outcome.is_ok() {
                        app.target_pct = 1.0;
                        app.display_pct = 1.0;
                    }
                    let should_launch =
                        app.auto_launch && outcome.as_ref().is_ok_and(|summary| summary.can_launch);
                    app.result = Some(outcome);
                    // After a failed update the old version is still there and goes on.
                    let renews = std::mem::take(&mut app.renews);
                    if (should_launch || renews) && spawn_gui().is_ok() {
                        app.launched_auto = true;
                        if renews && matches!(app.result, Some(Ok(_))) {
                            return iced::exit();
                        }
                    }
                    return Task::perform(async { install::probe_env() }, Action::EnvReady);
                }
            }
            // Smoothly ease displayed progress toward real worker progress.
            let diff = app.target_pct - app.display_pct;
            if diff.abs() > 0.002 {
                app.display_pct = (app.display_pct + diff * 0.28).clamp(0.0, 1.0);
            } else {
                app.display_pct = app.target_pct;
            }
        }
        Action::Back if !app.running => {
            app.result = None;
            app.stages.clear();
            app.logs.clear();
            app.progress_shared = None;
            app.copied_note = false;
            app.launched_auto = false;
        }
        Action::Launch => {
            if let Err(err) = spawn_gui() {
                app.logs.push(LogEntry {
                    elapsed: format!(
                        "{:02}.{:03}s",
                        app.elapsed.as_secs(),
                        app.elapsed.subsec_millis()
                    ),
                    level: LogLevel::Err,
                    text: err,
                });
            }
        }
        Action::Folder => {
            if let Ok(root) = install::root()
                && let Some(base) = std::env::var_os("SystemRoot")
            {
                let _ = Command::new(std::path::Path::new(&base).join("explorer.exe"))
                    .arg(root)
                    .spawn();
            }
        }
        Action::CopyLog => {
            let body = if let Some(shared) = &app.progress_shared
                && let Ok(st) = shared.lock()
            {
                st.full_log_text()
            } else if let Some(Err(s)) = &app.result {
                s.clone()
            } else {
                String::new()
            };
            if !body.is_empty() {
                app.copied_note = true;
                return iced::clipboard::write(body);
            }
        }
        Action::Close if !app.running => return iced::exit(),
        _ => {}
    }
    Task::none()
}

fn subscription(app: &App) -> Subscription<Action> {
    let close = iced::window::close_requests().map(|_| Action::Close);
    if app.running || (app.target_pct - app.display_pct).abs() > 0.004 {
        Subscription::batch([
            close,
            iced::time::every(Duration::from_millis(40)).map(|_| Action::Tick),
        ])
    } else {
        close
    }
}

fn pill<'a>(label: impl Into<String>, accent: Color) -> Element<'a, Action> {
    container(
        text(label.into())
            .size(11.5)
            .font(theme::font(Weight::Semibold))
            .color(accent),
    )
    .padding([3, 9])
    .style(theme::pill_style(accent))
    .into()
}

fn header_view(app: &App) -> Element<'_, Action> {
    let emblem = container(
        text("H")
            .size(22)
            .font(theme::font(Weight::Bold))
            .color(Color::WHITE),
    )
    .width(Fixed(44.0))
    .height(Fixed(44.0))
    .center_x(Fixed(44.0))
    .center_y(Fixed(44.0))
    .style(theme::emblem_style);

    let status_pill = if app.running {
        pill("Kuruluyor…", theme::COPPER)
    } else if matches!(app.result, Some(Ok(_))) {
        pill("Tamamlandı", theme::MINT)
    } else if matches!(app.result, Some(Err(_))) {
        pill("Hata oluştu", theme::RED)
    } else if !app.probed {
        pill("Denetleniyor…", theme::MUTED)
    } else {
        pill(app.env.action(app.selected), theme::COPPER)
    };

    let total_pkg = install::format_mb((install::cli_bytes() + install::gui_bytes()) as u64);
    let title_row = row![
        text("Huddlemux")
            .size(21)
            .font(theme::font(Weight::Bold))
            .color(theme::FG),
        pill(concat!("v", env!("CARGO_PKG_VERSION")), theme::COPPER),
        status_pill,
    ]
    .spacing(8)
    .align_y(Center);

    let subtitle = text(format!(
        "Windows x64 · Yalnız bu kullanıcı (yönetici izni gerekmez) · Paket {total_pkg}"
    ))
    .size(12.5)
    .color(theme::MUTED);

    container(
        row![emblem, column![title_row, subtitle].spacing(4).width(Fill)]
            .spacing(14)
            .align_y(Center),
    )
    .width(Fill)
    .padding([14, 16])
    .style(theme::hero_style)
    .into()
}

fn config_view(app: &App) -> Element<'_, Action> {
    let both_mb = install::format_mb((app.env.cli_install_bytes() + install::gui_bytes()) as u64);
    let gui_mb = install::format_mb(install::gui_bytes() as u64);
    let cli_mb = install::format_mb(app.env.cli_install_bytes() as u64);

    struct ModeChoice<'a> {
        mode: Mode,
        title: &'a str,
        desc: &'a str,
        badge: Option<&'a str>,
        size: Option<String>,
        danger: bool,
    }

    let modes = [
        ModeChoice {
            mode: Mode::Both,
            title: "Masaüstü + CLI",
            desc: "Huddlemux Desktop, Başlat kısayolu ve terminal komutları (huddlemux, hmux)",
            badge: Some("Önerilen"),
            size: Some(both_mb),
            danger: false,
        },
        ModeChoice {
            mode: Mode::Gui,
            title: "Yalnız masaüstü",
            desc: "Sadece Huddlemux Desktop uygulaması ve Başlat menüsü kısayolu",
            badge: None,
            size: Some(gui_mb),
            danger: false,
        },
        ModeChoice {
            mode: Mode::Cli,
            title: "Yalnız CLI",
            desc: "Sadece terminal araçları (huddlemux, hmux) ve kullanıcı PATH kaydı",
            badge: None,
            size: Some(cli_mb),
            danger: false,
        },
        ModeChoice {
            mode: Mode::Repair,
            title: "Kurulu bileşenleri onar",
            desc: "Mevcut dosyaları, sürüm bütünlüğünü, PATH ve kısayolları yenile",
            badge: None,
            size: None,
            danger: false,
        },
        ModeChoice {
            mode: Mode::Remove,
            title: "Huddlemux’u kaldır",
            desc: "Uygulamayı ve kısayolları siler. Sohbetlerin ve ayarların korunur.",
            badge: None,
            size: None,
            danger: true,
        },
    ];

    let mut cards = column![].spacing(8);
    for item in modes {
        let ModeChoice {
            mode,
            title,
            desc,
            badge,
            size: size_txt,
            danger,
        } = item;
        let active = app.selected == mode;
        let dot_color = if active {
            if danger { theme::RED } else { theme::COPPER }
        } else {
            theme::DIM
        };
        let radio = text(if active { "●" } else { "○" })
            .size(15)
            .color(dot_color);

        let mut head = row![
            text(title)
                .size(14)
                .font(theme::font(if active {
                    Weight::Semibold
                } else {
                    Weight::Medium
                }))
                .color(if danger && active {
                    theme::RED
                } else {
                    theme::FG
                })
        ]
        .spacing(8)
        .align_y(Center);

        if let Some(tag) = badge {
            head = head.push(pill(tag, theme::COPPER));
        }

        let mut card_row = row![
            radio,
            column![head, text(desc).size(12).color(theme::MUTED)]
                .spacing(2)
                .width(Fill),
        ]
        .spacing(12)
        .align_y(Center);

        if let Some(sz) = size_txt {
            card_row = card_row.push(
                text(sz)
                    .size(11.5)
                    .font(theme::font(Weight::Medium))
                    .color(theme::DIM),
            );
        }

        cards = cards.push(
            button(card_row)
                .width(Fill)
                .padding([10, 14])
                .style(theme::mode_card_style(active, danger))
                .on_press(Action::Choose(mode)),
        );
    }

    // Target directory + disk space + options panel.
    let needed = app.env.needed(app.selected);
    let free_pill = app.env.free_bytes.map(|b| {
        pill(
            format!(
                "Boş {} · Gereken {}",
                install::format_mb(b),
                install::format_mb(needed)
            ),
            if b < needed { theme::RED } else { theme::MINT },
        )
    });
    let mut loc_head = row![
        text("Kurulum konumu")
            .size(12.5)
            .font(theme::font(Weight::Semibold))
            .color(theme::FG),
        space().width(Fill),
    ]
    .align_y(Center);
    if let Some(fp) = free_pill {
        loc_head = loc_head.push(fp);
    }

    let mut details_box = column![
        loc_head,
        text(&app.env.root)
            .size(12)
            .font(theme::mono())
            .color(theme::MUTED),
        text("Masaüstü → Huddlemux Desktop\\   ·   CLI → Huddlemux CLI\\bin\\")
            .size(11.5)
            .color(theme::DIM),
    ]
    .spacing(5);

    if app.probed {
        if app.env.has_legacy {
            details_box = details_box.push(
                text("Önceki Ortak kurulumu bulundu.")
                    .size(12)
                    .color(theme::GOLD),
            );
        }
        for line in app.env.plan(app.selected) {
            details_box = details_box.push(text(line).size(12.5).color(theme::FG));
        }
    }
    if app.env.includes_gui(app.selected) {
        let folder_cb = checkbox(app.folders)
            .label("Klasör sağ tık menüsüne “Huddlemux’ta aç” ekle")
            .size(16)
            .spacing(8)
            .text_size(13)
            .style(theme::check_style)
            .on_toggle(Action::Folders);
        let launch_cb = checkbox(app.auto_launch)
            .label("Kurulum bitince Huddlemux’u otomatik başlat")
            .size(16)
            .spacing(8)
            .text_size(13)
            .style(theme::check_style)
            .on_toggle(Action::AutoLaunch);
        details_box = details_box
            .push(space().height(Fixed(4.0)))
            .push(folder_cb)
            .push(
                text("Windows 11’de “Daha fazla seçenek göster” menüsünde yer alır.")
                    .size(11.5)
                    .color(theme::DIM),
            )
            .push(space().height(Fixed(2.0)))
            .push(launch_cb);
    }

    let details_card = container(details_box)
        .width(Fill)
        .padding([12, 14])
        .style(theme::panel_style);

    let mut content = column![cards, details_card].spacing(12);

    if !app.env.running_for(app.selected).is_empty() {
        let procs = app.env.running_for(app.selected).join(", ");
        let notice = container(
            row![
                text("⚡").size(14).color(theme::GOLD),
                text(format!(
                    "Seçili bileşenler açık ({procs}). Kurulum pencereleri otomatik kapatmayı dener ve açık görevleri zorla sonlandırmaz."
                ))
                .size(12)
                .color(theme::FG)
                .width(Fill),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .width(Fill)
        .padding([10, 12])
        .style(theme::banner_style(theme::GOLD));
        content = content.push(notice);
    }

    scrollable(content.padding(Padding::ZERO.right(6)))
        .height(Fill)
        .style(theme::thin_scroll)
        .into()
}

fn progress_view(app: &App) -> Element<'_, Action> {
    let (accent, headline) = match &app.result {
        Some(Ok(summary)) => (theme::MINT, summary.headline.clone()),
        Some(Err(_)) => (theme::RED, "Kurulum tamamlanamadı".into()),
        None => (theme::COPPER, app.current_label.clone()),
    };

    let pct_num = (app.display_pct * 100.0).round() as u32;
    let shown_elapsed = match &app.result {
        Some(Ok(summary)) => summary.elapsed,
        _ => app.elapsed,
    };
    let secs = shown_elapsed.as_secs_f32();
    let top_row = row![
        text(headline)
            .size(14.5)
            .font(theme::font(Weight::Semibold))
            .color(theme::FG)
            .width(Fill),
        text(format!("{secs:.1} sn · %{pct_num}"))
            .size(12.5)
            .font(theme::font(Weight::Semibold))
            .color(accent),
    ]
    .spacing(10)
    .align_y(Center);

    let bar = progress_bar(0.0..=1.0, app.display_pct)
        .girth(Fixed(8.0))
        .style(theme::bar_style(accent));

    let mut progress_col = column![top_row, bar].spacing(10);

    match &app.result {
        Some(Ok(summary)) => {
            let extra = if app.launched_auto {
                format!("{} · Huddlemux otomatik başlatıldı.", summary.detail)
            } else {
                summary.detail.clone()
            };
            progress_col = progress_col
                .push(text(extra).size(12.5).color(theme::MUTED))
                .push(
                    text(format!("Kurulum günlüğü: {}", summary.log_path))
                        .size(11.5)
                        .font(theme::mono())
                        .color(theme::DIM),
                );
        }
        Some(Err(err)) => {
            progress_col = progress_col.push(
                container(text(err).size(12).color(theme::RED))
                    .width(Fill)
                    .padding([8, 10])
                    .style(theme::banner_style(theme::RED)),
            );
        }
        None => {}
    }

    let progress_card = container(progress_col)
        .width(Fill)
        .padding([12, 14])
        .style(theme::panel_style);

    // Structured 7-stage checklist.
    let mut stage_col = column![
        text("Kurulum adımları")
            .size(12.5)
            .font(theme::font(Weight::Semibold))
            .color(theme::MUTED)
    ]
    .spacing(6);

    for stage in &app.stages {
        let (icon, color) = match stage.status {
            StageStatus::Pending => ("○", theme::DIM),
            StageStatus::Active => ("◉", theme::COPPER),
            StageStatus::Done => ("✓", theme::MINT),
            StageStatus::Skipped => ("–", theme::DIM),
            StageStatus::Failed => ("✕", theme::RED),
        };
        let timing = stage
            .elapsed_ms
            .map(|ms| {
                if ms >= 1000 {
                    format!("{:.1}s", ms as f64 / 1000.0)
                } else {
                    format!("{ms} ms")
                }
            })
            .unwrap_or_default();

        let line = row![
            text(icon)
                .size(13)
                .font(theme::font(Weight::Bold))
                .color(color)
                .width(Fixed(18.0)),
            text(stage.title)
                .size(12.5)
                .font(theme::font(if stage.status == StageStatus::Active {
                    Weight::Semibold
                } else {
                    Weight::Medium
                }))
                .color(if stage.status == StageStatus::Pending {
                    theme::DIM
                } else {
                    theme::FG
                })
                .width(Fixed(172.0)),
            text(&stage.detail)
                .size(12)
                .color(if stage.status == StageStatus::Failed {
                    theme::RED
                } else {
                    theme::MUTED
                })
                .width(Fill),
            text(timing).size(11).font(theme::mono()).color(theme::DIM),
        ]
        .spacing(8)
        .align_y(Center);
        stage_col = stage_col.push(line);
    }

    let stages_card = container(stage_col)
        .width(Fill)
        .padding([11, 14])
        .style(theme::panel_style);

    // Live detailed monospace log console.
    let mut log_rows = column![].spacing(3);
    for entry in &app.logs {
        let (tag, color) = match entry.level {
            LogLevel::Info => ("INFO", theme::MUTED),
            LogLevel::Ok => (" OK ", theme::MINT),
            LogLevel::Warn => ("WARN", theme::GOLD),
            LogLevel::Err => ("ERR ", theme::RED),
        };
        log_rows = log_rows.push(
            row![
                text(&entry.elapsed)
                    .size(11)
                    .font(theme::mono())
                    .color(theme::DIM),
                text(tag)
                    .size(11)
                    .font(theme::mono())
                    .color(color)
                    .width(Fixed(34.0)),
                text(&entry.text)
                    .size(11.5)
                    .font(theme::mono())
                    .color(if entry.level == LogLevel::Info {
                        theme::FG.scale_alpha(0.86)
                    } else {
                        color
                    })
                    .width(Fill),
            ]
            .spacing(8),
        );
    }

    let log_header = row![
        text("Ayrıntılı kurulum günlüğü")
            .size(12)
            .font(theme::font(Weight::Semibold))
            .color(theme::MUTED),
        space().width(Fill),
        text(format!("{} satır", app.logs.len()))
            .size(11)
            .font(theme::mono())
            .color(theme::DIM),
    ]
    .align_y(Center);

    let log_box = container(
        column![
            log_header,
            scrollable(log_rows.padding(Padding::ZERO.right(6)))
                .height(Fill)
                .style(theme::thin_scroll),
        ]
        .spacing(8),
    )
    .width(Fill)
    .height(Fill)
    .padding([10, 12])
    .style(theme::console_style);

    column![progress_card, stages_card, log_box]
        .spacing(10)
        .height(Fill)
        .into()
}

fn footer_view(app: &App) -> Element<'_, Action> {
    let mut bar = row![].spacing(8).align_y(Center);
    let in_progress_view = app.running || app.result.is_some();

    if in_progress_view {
        let copy_label = if app.copied_note {
            "Kopyalandı ✓"
        } else {
            "Günlüğü kopyala"
        };
        bar = bar.push(
            button(
                text(copy_label)
                    .size(12.5)
                    .font(theme::font(Weight::Medium)),
            )
            .padding([8, 12])
            .style(theme::ghost_button)
            .on_press_maybe((!app.logs.is_empty()).then_some(Action::CopyLog)),
        );
        if !app.running {
            bar = bar
                .push(
                    button(
                        text("Klasörü aç")
                            .size(12.5)
                            .font(theme::font(Weight::Medium)),
                    )
                    .padding([8, 12])
                    .style(theme::ghost_button)
                    .on_press(Action::Folder),
                )
                .push(
                    button(
                        text("Seçenekler")
                            .size(12.5)
                            .font(theme::font(Weight::Medium)),
                    )
                    .padding([8, 12])
                    .style(theme::ghost_button)
                    .on_press(Action::Back),
                );
        }
    }

    bar = bar.push(space().width(Fill));
    bar = bar.push(
        button(text("Kapat").size(13).font(theme::font(Weight::Medium)))
            .padding([9, 16])
            .style(theme::ghost_button)
            .on_press_maybe((!app.running).then_some(Action::Close)),
    );

    match &app.result {
        Some(Ok(summary)) => {
            if summary.can_launch {
                bar = bar.push(
                    button(
                        text("Huddlemux’u aç")
                            .size(13)
                            .font(theme::font(Weight::Semibold)),
                    )
                    .padding([9, 18])
                    .style(theme::primary_button(false))
                    .on_press(Action::Launch),
                );
            }
        }
        _ => {
            let danger = app.selected == Mode::Remove;
            let cta = if app.running {
                "Kuruluyor…"
            } else if app.result.is_some() {
                "Yeniden dene"
            } else if !app.probed {
                "Denetleniyor…"
            } else {
                app.env.action(app.selected)
            };
            bar = bar.push(
                button(text(cta).size(13).font(theme::font(Weight::Semibold)))
                    .padding([9, 20])
                    .style(theme::primary_button(danger))
                    .on_press_maybe((!app.running && app.probed).then_some(Action::Install)),
            );
        }
    }

    bar.into()
}

fn view(app: &App) -> Element<'_, Action> {
    let body = if app.running || app.result.is_some() {
        progress_view(app)
    } else {
        config_view(app)
    };
    container(
        column![header_view(app), body, footer_view(app)]
            .spacing(14)
            .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .padding(20)
    .style(theme::canvas_style)
    .into()
}

fn main() -> ExitCode {
    // The window of a running Huddlemux says this word: `desktop/src/preferences/about/setup.rs`.
    let renews = std::env::args().skip(1).eq(["--update"]);
    if !renews && let Some(arg) = std::env::args().nth(1) {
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
        let (folders, auto_close) = match rest[..] {
            ["--quiet"] => (true, false),
            ["--quiet", "--no-menu"] => (false, false),
            ["--quiet", "--close-running"] => (true, true),
            ["--quiet", "--no-menu", "--close-running"]
            | ["--quiet", "--close-running", "--no-menu"] => (false, true),
            _ => return 2.into(),
        };
        return u8::from(install::run(m, folders, auto_close).is_err()).into();
    }

    let result = iced::application(
        move || {
            (
                App {
                    renews,
                    ..App::default()
                },
                Task::batch([
                    app_icon::show(),
                    Task::perform(async { install::probe_env() }, Action::EnvReady),
                ]),
            )
        },
        update,
        view,
    )
    .title("Huddlemux Kurulumu")
    .theme(|_: &App| theme::app_theme())
    .font(INTER_REGULAR)
    .font(INTER_MEDIUM)
    .font(INTER_SEMIBOLD)
    .font(INTER_BOLD)
    .settings(iced::Settings {
        default_font: theme::font(Weight::Normal),
        antialiasing: true,
        ..Default::default()
    })
    .window(iced::window::Settings {
        size: iced::Size::new(760., 660.),
        min_size: Some(iced::Size::new(660., 540.)),
        exit_on_close_request: false,
        ..Default::default()
    })
    .subscription(subscription)
    .run();
    u8::from(result.is_err()).into()
}
