//! HUDDLEMUX_CASE=type: text rendering specimen and the screens with the densest
//! small text, for 400% crops. Deterministic: fixed seeds and no clock text.
//! Never compiled into the shipped app.
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, SettingsTab},
    theme::{Ink, face, surface, weight},
    view::El,
    visual::shot,
};
use huddlemux_core::connection::Connection;
use iced::{
    Color, Font,
    Length::Fill,
    font::Weight,
    widget::{Column, column, container, operation, row, scrollable, text::Wrapping},
};
use std::time::Duration;

/// Text every row repeats: Turkish letters, digits, diagonals, thin verticals
/// and the punctuation of the status line.
pub const SAMPLE: &str = "İıŞşĞğÇçÖöÜü 0123456789 vwxyAVWX il1| · Dosyalar inceleniyor… \
                          (1dk 12sn · ↓ 2,4K token · yüksek çaba)";
/// Left edge and row pitch of the specimen, in logical pixels. Crops rely on them.
pub const LEFT: f32 = 24.;
pub const ROW: f32 = 26.;
const HEADER: f32 = 14.;
const LABEL: f32 = 96.;

struct Line {
    name: &'static str,
    size: f32,
    weight: Weight,
    muted: bool,
}
const LINES: [Line; 6] = [
    Line {
        name: "12 normal",
        size: 12.,
        weight: Weight::Normal,
        muted: true,
    },
    Line {
        name: "12 medium",
        size: 12.,
        weight: Weight::Medium,
        muted: true,
    },
    Line {
        name: "13 normal",
        size: 13.,
        weight: Weight::Normal,
        muted: true,
    },
    Line {
        name: "13 düğme",
        size: 13.,
        weight: Weight::Normal,
        muted: false,
    },
    Line {
        name: "14 etiket",
        size: 14.,
        weight: Weight::Normal,
        muted: false,
    },
    Line {
        name: "20 yarı kalın",
        size: 20.,
        weight: Weight::Semibold,
        muted: false,
    },
];

fn font(w: Weight) -> Font {
    if w == Weight::Normal {
        face()
    } else {
        weight(w)
    }
}

fn block<'a>(name: &'static str, bg: Color, c: Ink) -> El<'a> {
    let mut rows = Column::new().push(
        container(text(name).size(11).color(c.muted).font(face()))
            .height(HEADER)
            .center_y(HEADER),
    );
    for line in LINES {
        let tone = if line.muted { c.muted } else { c.fg };
        rows = rows.push(
            container(
                row![
                    text(line.name)
                        .size(12)
                        .color(c.muted)
                        .font(face())
                        .width(LABEL),
                    text(SAMPLE)
                        .size(line.size)
                        .font(font(line.weight))
                        .color(tone)
                        .wrapping(Wrapping::None)
                ]
                .align_y(iced::Alignment::Center),
            )
            .height(ROW)
            .center_y(ROW)
            .clip(true),
        );
    }
    container(rows)
        .padding([0., LEFT])
        .width(Fill)
        .clip(true)
        .style(move |_| surface(bg, Color::TRANSPARENT, 0.))
        .into()
}

/// The specimen screen: every text size the UI uses on the three surfaces.
pub fn specimen(app: &App) -> Option<El<'_>> {
    if !app.visual.specimen {
        return None;
    }
    let c = app.ink();
    Some(
        container(column![
            block("zemin (bg)", c.bg, c),
            block("panel", c.panel, c),
            block("katman (layer)", c.layer, c)
        ])
        .width(Fill)
        .height(Fill)
        .clip(true)
        .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.))
        .into(),
    )
}

const QUESTION: &str = "Türkçe başlıkları ve küçük metinleri kontrol eder misin?";
const ANSWER: &str = "## Çalışma notları\n\nTürkçe başlıktaki **İı Şş Ğğ Çç Öö Üü** \
                      çiftlerini kontrol ettim. Şimdi iki adımı birlikte ele alabiliriz: \
                      `cargo test` ve *ince* yazılar.\n\n1. Arşivdeki kayıtları gözden \
                      geçir.\n2. Değişiklikleri karşılaştır.\n\nKısa, uzun ve vwxy AVWX \
                      il1| karakterleri aynı satırda.";

/// A finished turn with markdown body, bold, a heading, inline code and the
/// muted meta row. The duration is fixed so the meta text never changes, and
/// message clocks (the time of the run) are off.
fn seed_chat(app: &mut App) {
    app.prefs.clock = false;
    let t = app.tab();
    t.title = "Yazı örneği".into();
    t.turn += 1;
    t.begin_attempt(QUESTION.into(), None);
    if let Some(doc) = t.docs.last_mut() {
        doc.think("Yazı boyutları ve ağırlıkları incelendi.", None);
        doc.append(ANSWER);
    }
    if let Some(a) = t.attempt() {
        a.start -= Duration::from_secs(6);
        a.finish(false, true, false);
    }
    t.response = None;
    app.filter();
}

/// Shots compare pixel density with Windows 100%, so the OS must draw one
/// physical pixel per logical pixel (HUDDLEMUX_SCALE then scales on top).
fn check_scale(app: &App) {
    let os = app.graphics.os_scale.unwrap_or_default();
    assert!(
        (os - 1.0).abs() < f32::EPSILON,
        "ekran ölçeği {os}: HUDDLEMUX_SCALE=1 artık Windows %100 yoğunluğu değil; 1x ekranda çalıştırın"
    );
}

fn shoot(app: &mut App, name: &'static str) -> iced::Task<Msg> {
    println!("graphics: {}", app.graphics.describe());
    shot(app, name)
}

/// desktop.log of this run, printed into run.log for the report.
fn print_log() {
    let path = crate::graphics::log_file().unwrap();
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(log.contains("özet: Huddlemux Desktop"), "{log}");
    println!("--- desktop.log\n{log}---");
}

pub fn run(app: &mut App) -> iced::Task<Msg> {
    let step = app.visual.stage;
    let task = match step {
        0 if app.graphics.backend.is_none() || app.graphics.os_scale.is_none() => {
            return iced::Task::none();
        }
        0 => {
            check_scale(app);
            println!("theme: {}", app.prefs.theme);
            for line in &app.graphics.fonts.lines {
                println!("font: {line}");
            }
            app.visual.specimen = true;
            iced::Task::none()
        }
        1 => return shoot(app, "type-specimen"),
        2 => {
            app.visual.specimen = false;
            seed_chat(app);
            operation::scroll_to("messages", scrollable::AbsoluteOffset { x: 0., y: 10_000. })
        }
        3 => return shoot(app, "type-chat"),
        4 => iced::Task::batch([
            app.update(Msg::Page(Page::Settings)),
            app.update(Msg::Preferences(SettingsTab::About)),
            app.update(crate::preferences::News::Facts.into()),
        ]),
        5 => return shoot(app, "type-general"),
        6 => iced::Task::batch([
            app.update(Msg::Page(Page::Connections)),
            app.update(Msg::ProbeDetail(Connection::Codex)),
        ]),
        7 if Connection::ALL.iter().any(|&c| app.diagnostics.pending(c)) => {
            return iced::Task::none();
        }
        7 => return shoot(app, "type-connections"),
        _ => {
            print_log();
            return app.update(Msg::Quit);
        }
    };
    app.visual.stage += 1;
    task
}
