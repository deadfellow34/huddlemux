//! Native, isolated acceptance runner. Never compiled into the shipped app.
mod active;
mod aides;
mod asks;
mod bar;
mod beside;
mod branch;
mod busy;
mod daily;
mod depth;
pub(crate) mod desk;
mod diffs;
mod effort;
pub(crate) mod fail;
mod far;
mod first;
mod forms;
mod keys;
mod live;
mod newest;
mod plans;
mod settings;
pub(crate) mod showcase;
mod stories;
mod times;
mod tools;
mod turns;
mod usage_age;
mod works;
use crate::{
    app::{App, Msg},
    palette::{Level, Move},
};
use huddlemux_core::{
    connection::{Connection, Profile},
    stream::Answer,
};
use iced::{Size, Subscription, Task, widget::text_editor, window};
use std::{
    env,
    path::PathBuf,
    time::{Duration, Instant},
};
#[derive(Debug, Clone)]
pub enum Frame {
    Tick,
    Focused(bool),
    Shot(&'static str, window::Screenshot),
    Geometry(crate::preferences::Geometry),
}
#[derive(Default)]
pub struct State {
    pub(crate) stage: usize,
    pub(crate) specimen: bool,
    /// The stage that runs, and since when.
    start: Option<(usize, Instant)>,
    pub(crate) taking: bool,
    last: Option<Instant>,
    pub deltas: Vec<Instant>,
    /// settings-size: one JSON row per measured step.
    pub(crate) dialogs: Vec<serde_json::Value>,
    /// busy-line: tick counter and geometry rows.
    pub(crate) busy: busy::Record,
    /// summaries: the busy-line checks that ran (see SUMMARY_CHECKS).
    summary_checks: Vec<String>,
}
/// Busy-line checks summaries() must have run before it quits. Every peer
/// holds its turn until the summary was looked at, and Antigravity always asks
/// for permission, so a missing check means it was skipped, not unneeded.
const SUMMARY_CHECKS: [&str; 4] = [
    "codex summaries off",
    "claude summaries off",
    "agy summaries off",
    "agy approval",
];
/// The same fixtures can still be launched with the previous test scripts.
fn option(key: &str) -> Option<std::ffi::OsString> {
    env::var_os(format!("HUDDLEMUX_{key}")).or_else(|| env::var_os(format!("ORTAK_{key}")))
}
pub(crate) fn setting(key: &str) -> Result<String, env::VarError> {
    option(key)
        .ok_or(env::VarError::NotPresent)?
        .into_string()
        .map_err(env::VarError::NotUnicode)
}
pub fn size(default: Size) -> Size {
    setting("WINDOW")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some(Size::new(w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or(default)
}
pub fn subscription() -> Subscription<Msg> {
    if setting("PERF").as_deref() == Ok("cycles") {
        return iced::time::every(Duration::from_millis(40)).map(|_| Msg::Visual(Frame::Tick));
    }
    if option("PERF").is_some() {
        return window::frames().map(|_| Msg::Visual(Frame::Tick));
    }
    iced::time::every(Duration::from_millis(90)).map(|_| Msg::Visual(Frame::Tick))
}
pub fn shot(app: &mut App, name: &'static str) -> Task<Msg> {
    app.visual.taking = true;
    // Every message rebuilds the window, and until it is drawn again iced has
    // no text to show in an editor. No tick disturbs it meanwhile.
    let drawn = || std::thread::sleep(Duration::from_millis(220));
    Task::perform(
        async move { tokio::task::spawn_blocking(drawn).await },
        |_| (),
    )
    .then(|()| window::oldest())
    .and_then(window::screenshot)
    .map(move |s| Msg::Visual(Frame::Shot(name, s)))
}
pub fn process(app: &mut App, event: Frame) -> Task<Msg> {
    fail::look(app);
    if let Ok(mode) = setting("PERF") {
        return perf(app, event, &mode);
    }
    let Some(dir) = option("SCREENSHOTS").map(PathBuf::from) else {
        return Task::none();
    };
    if let Frame::Shot(name, s) = event {
        let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
        let mut png = png::Encoder::new(file, s.size.width, s.size.height);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.write_header()
            .unwrap()
            .write_image_data(&s.rgba)
            .unwrap();
        println!(
            "{name} {}x{} scale {}",
            s.size.width, s.size.height, s.scale_factor
        );
        fail::taken(name);
        app.visual.taking = false;
        app.visual.stage += 1;
        return Task::none();
    }
    if let Frame::Geometry(g) = event {
        settings::measured(app, g);
        return Task::none();
    }
    if !app.ready || app.scanning || app.visual.taking {
        return Task::none();
    }
    let case = setting("CASE").unwrap_or_default();
    if case == "prefs-reopen" {
        assert!(!app.prefs.summary);
        assert!(app.current().draft.text().is_empty());
        return app.update(Msg::Quit);
    }
    if is_browser() {
        return app.browser_fixture(&dir);
    }
    let stage = app.visual.stage;
    let start = app.visual.start.filter(|(at, _)| *at == stage);
    let (_, since) = *app
        .visual
        .start
        .insert(start.unwrap_or_else(|| (stage, Instant::now())));
    if since.elapsed().as_secs() > 32 {
        panic!("stage {stage} failed, what it waits for did not come within 32 s")
    }
    let cmd = |s: &str| {
        Msg::Edit(text_editor::Action::Edit(text_editor::Edit::Paste(
            std::sync::Arc::new(s.to_owned()),
        )))
    };
    match case.as_str() {
        "agents" => return agent_cases(app),
        "ssh-layout" => return ssh_cases(app),
        "layout" => return layout_cases(app),
        "type" => return crate::typecase::run(app),
        "settings-size" => return settings::run(app, &dir),
        "summaries" => return summaries(app),
        "busy-line" => return busy::run(app, &dir),
        "times" => return times::run(app),
        "turns" => return turns::run(app),
        "live" => return live::run(app),
        "effort-menu" => return effort::run(app),
        "pictures" => return crate::pictures::live(app),
        "touched" => return crate::touched::live(app),
        "showcase" => return showcase::run(app),
        "fail-stage" | "fail-assert" | "fail-thread" => return fail::run(app, &case),
        _ => {}
    }
    if case == "summaries-reopen" {
        assert!(app.prefs.show_summary(Connection::Codex));
        assert!(app.prefs.show_summary(Connection::Claude));
        assert!(
            !app.prefs
                .show_summary(Connection::LocalAcp(Profile::Antigravity))
        );
        return app.update(Msg::Quit);
    }
    if matches!(case.as_str(), "failure" | "partial") {
        let stage = app.visual.stage;
        if stage == 0 {
            let _ = app.update(cmd("Bu projenin test sonuçlarını özetle."));
            app.visual.stage = 1;
            return app.update(Msg::Send);
        }
        if app.current().busy {
            return Task::none();
        }
        if stage == 1 {
            let docs = &app.current().docs;
            assert_eq!(docs.len(), 2);
            let a = docs[1].attempt.as_ref().unwrap();
            assert_eq!(
                a.failure.as_ref().unwrap().kind,
                huddlemux_core::failure::Kind::Model
            );
            assert_eq!(docs[1].raw.contains("Parça 12"), case == "partial");
            assert!(!docs[1].raw.contains("private"));
            return shot(app, "error");
        }
        if stage == 2 {
            app.visual.stage += 1;
            let _ = app.update(crate::preferences::Set::Summary(false).into());
            return app.update(Msg::Page(crate::app::Page::Settings));
        }
        if stage == 3 {
            return shot(app, "settings");
        }
        if stage == 4 {
            let _ = app.update(Msg::Page(crate::app::Page::Chat));
            let _ = app.update(cmd("Sıradaki taslak"));
            let _ = app.update(Msg::Pick("model".into(), "retry-ok".into()));
            let t = app.current();
            let retry = Msg::Retry(t.id, t.turn);
            app.visual.stage += 1;
            let _ = app.update(retry.clone());
            return app.update(retry);
        }
        if stage == 5 {
            assert_eq!(app.current().docs.len(), 3);
            assert!(
                app.current().docs[2]
                    .attempt
                    .as_ref()
                    .unwrap()
                    .failure
                    .is_none()
            );
            assert_eq!(app.current().draft.text(), "Sıradaki taslak");
            assert!(!app.prefs.summary);
            return shot(app, "retry");
        }
        return app.update(Msg::Quit);
    }
    match app.visual.stage {
        0 => {
            assert!(
                !PathBuf::from(huddlemux_core::model::home().unwrap())
                    .join("capture")
                    .exists()
            );
            return shot(app, "empty");
        }
        1 => {
            for c in [
                Connection::Codex,
                Connection::LocalAcp(Profile::Antigravity),
            ] {
                let path =
                    huddlemux_core::system::resolve(c.provider(), &app.current().chat.cwd).unwrap();
                assert!(
                    std::fs::read_to_string(path)
                        .unwrap()
                        .contains("Test-only line-oriented peer")
                );
            }
            if app.current().chat.id.is_none()
                && let Some(i) = app
                    .library
                    .rows
                    .iter()
                    .position(|s| s.chat.id.as_deref() == Some("demo"))
            {
                return app.update(Msg::Open(i));
            }
            if app.current().loading {
                return Task::none();
            }
            if app.current().chat.id.is_some() {
                assert!(
                    app.current()
                        .docs
                        .iter()
                        .any(|d| d.raw.contains("Önceki mesaj"))
                );
                let _ = app.update(Msg::Pick("model".into(), "gpt-6-luna".into()));
                let _ = app.update(Msg::Pick("effort".into(), "high".into()));
            }
            app.visual.stage += 1;
            let _ = app.update(cmd(
                "Arşiv değişikliklerini ve test sonuçlarını özetler misin?",
            ));
            return app.update(Msg::Send);
        }
        2 if app.current().streaming
            && app
                .current()
                .docs
                .last()
                .is_some_and(|d| d.raw.contains("Kapsam")) =>
        {
            return shot(app, "stream");
        }
        3 => {
            app.visual.stage += 1;
            return app.update(Msg::New(Connection::LocalAcp(Profile::Antigravity)));
        }
        4 => {
            app.visual.stage += 1;
            let _ = app.update(cmd("Dosya yolunu okurken hatayı güvenle işle."));
            return app.update(Msg::Send);
        }
        5 if app.current().waiting() => return shot(app, "approval"),
        6 => {
            app.visual.stage += 1;
            let r = app.current().pending[0].clone();
            return app.respond(r.id, r.turn, r.key, Answer::Allow);
        }
        7 if !app.current().busy => {
            app.visual.stage += 1;
            return app.update(crate::details::Act::Open.into());
        }
        8 => return shot(app, "diff"),
        9 if !app.tabs[0].busy => {
            app.visual.stage += 1;
            app.prefs.theme = 2;
            let id = app
                .tabs
                .iter()
                .find(|t| t.chat.connection == Connection::Codex && !t.docs.is_empty())
                .unwrap()
                .id;
            return app.update(Msg::Focus(id));
        }
        10 => return shot(app, "light"),
        11 => {
            app.visual.stage += 1;
            return app.update(Msg::New(Connection::Claude));
        }
        12 => {
            app.visual.stage += 1;
            return app.update(cmd("Taslak · henüz gönderilmedi"));
        }
        13 => {
            app.visual.stage += 1;
            return app.update(Msg::Cycle(false));
        }
        14 => {
            assert!(app.current().draft.text().is_empty());
            let tab = app
                .tabs
                .iter()
                .find(|t| t.chat.connection == Connection::Claude)
                .unwrap();
            assert_eq!(tab.draft.text(), "Taslak · henüz gönderilmedi");
            let id = app
                .tabs
                .iter()
                .find(|t| t.chat.connection.profile().is_some())
                .unwrap()
                .id;
            app.visual.stage += 1;
            return app.update(Msg::Close(id));
        }
        15 if setting("WORK_CASE").as_deref() == Ok("git") => {
            let cwd = app.current().chat.cwd.canonicalize().unwrap();
            let home = PathBuf::from(huddlemux_core::model::home().unwrap())
                .canonicalize()
                .unwrap();
            let folder = home.file_name().unwrap().to_string_lossy();
            assert!(
                folder.starts_with("huddlemux-desktop-") || folder.starts_with("ortak-desktop-")
            );
            assert_eq!(cwd, home.join("Türkçe Proje"));
            assert_eq!(
                std::fs::canonicalize(cwd.join(".git")).unwrap(),
                cwd.join(".git")
            );
            app.visual.stage += 1;
            return app.update(Msg::Work("/review codex".into()));
        }
        15 => return app.update(Msg::Quit),
        16 | 18 | 22 | 24 | 27 | 29 if app.current().approval.is_some() => {
            let (key, a) = app.current().approval.as_ref().unwrap();
            let yes = app.visual.stage != 22;
            if matches!(app.visual.stage, 22 | 24) {
                assert!(a.detail.contains("iki kelime.txt"))
            }
            if app.visual.stage == 27 {
                assert!(a.detail.contains("sonra") && !a.detail.contains("önce"))
            }
            let msg = Msg::Decide(app.current().id, *key, yes);
            app.visual.stage += 1;
            return app.update(msg);
        }
        17 if app.list.active == 1 => {
            app.visual.stage += 1;
            return app.update(Msg::Work("/review codex".into()));
        }
        19 if app.list.active == 2 => return shot(app, "tasks"),
        20 => {
            app.visual.stage += 1;
            return app.update(Msg::Work("/stop 1".into()));
        }
        21 if app.list.active == 1
            && app
                .list
                .rows
                .iter()
                .any(|(id, name, _)| *id == 1 && name.contains("Durduruldu")) =>
        {
            assert!(
                app.list
                    .rows
                    .iter()
                    .any(|(id, _, running)| *id == 2 && *running)
            );
            app.visual.stage += 1;
            return app.update(Msg::Work(
                "/run /usr/bin/printf '%s' 'iki kelime.txt'".into(),
            ));
        }
        23 => {
            assert_eq!(app.list.rows.len(), 2);
            app.visual.stage += 1;
            return app.update(Msg::Work(
                "/run /usr/bin/printf '%s' \"iki kelime.txt\"".into(),
            ));
        }
        25 if app.list.active == 0 && app.list.rows.len() == 3 => {
            assert!(
                app.list.output.contains("iki kelime.txt"),
                "{}",
                app.list.output
            );
            assert!(
                app.list
                    .rows
                    .iter()
                    .any(|(id, name, _)| *id == 2 && name.contains("Bitti"))
            );
            app.tasks = false;
            app.visual.stage += 1;
            return app.update(Msg::Work("/diff -- iki kelime.txt".into()));
        }
        26 if app.current().git.count == 2 => {
            assert_eq!(app.current().git.files, ["iki kelime.txt"]);
            app.visual.stage += 1;
            return app.update(Msg::Work("/undo -h 2 iki kelime.txt".into()));
        }
        28 if !changed(app).contains("sonra") => {
            assert!(changed(app).contains("önce"));
            app.visual.stage += 1;
            return app.update(Msg::Work("/redo".into()));
        }
        30 if changed(app).contains("sonra") => return shot(app, "git"),
        31 => {
            app.visual.stage += 1;
            return app.update(Msg::Work("/review claude --select".into()));
        }
        32 if app.current().git.selection.is_some() => {
            use crate::along::{Act, typed};
            let _ = app.update(Act::Pick(1..2).into());
            let _ = app.update(Act::Pick(3..4).into());
            app.visual.stage += 1;
            return app.update(typed("Veri yoksa ne olur?"));
        }
        33 => return shot(app, "review"),
        34 => {
            app.visual.stage += 1;
            return app.update(Msg::ReviewPreview);
        }
        35 if app.current().approval.is_some() => return shot(app, "review-confirm"),
        36 => return app.update(Msg::Quit),
        _ => {}
    }
    Task::none()
}

/// The file of the sample project that was edited, as it is on disk.
fn changed(app: &App) -> String {
    let file = app.current().chat.cwd.join("iki kelime.txt");
    std::fs::read_to_string(file).unwrap()
}

fn perf(app: &mut App, event: Frame, mode: &str) -> Task<Msg> {
    use crate::{
        app::Doc,
        data::{Library, Row},
        worker::Command,
    };
    use iced::widget::{operation, scrollable};
    use std::sync::Arc;
    if mode == "startup" {
        if matches!(event, Frame::Focused(true)) {
            println!("READY");
            return iced::exit();
        }
        return operation::is_focused("composer").map(|ok| Msg::Visual(Frame::Focused(ok)));
    }
    if !app.ready || app.scanning {
        return Task::none();
    }
    if mode == "cycles" {
        let home = PathBuf::from(huddlemux_core::model::home().unwrap());
        let path = home.join("checkpoint");
        let n = app.visual.stage;
        let tick = n % 4;
        if tick == 0 && path.exists() {
            return Task::none();
        }
        if n == 400 {
            return app.update(Msg::Quit);
        }
        if tick == 2 && app.current().busy {
            return Task::none();
        }
        app.visual.stage += 1;
        return match tick {
            0 => app.update(Msg::New(Connection::Codex)),
            1 => {
                let bin = huddlemux_core::system::resolve(
                    Connection::Codex.provider(),
                    &app.current().chat.cwd,
                )
                .unwrap();
                assert!(
                    std::fs::read_to_string(bin)
                        .unwrap()
                        .contains("Test-only line-oriented peer")
                );
                app.update(Msg::Start(Command::Send("Döngü".into())))
            }
            2 => {
                assert!(app.current().error.is_empty(), "{}", app.current().error);
                app.update(Msg::Close(0))
            }
            _ => {
                let runs = (n + 1) / 4;
                if matches!(runs, 1 | 10 | 50 | 100) {
                    let tmp = home.join("next");
                    std::fs::write(&tmp, runs.to_string()).unwrap();
                    std::fs::rename(tmp, path).unwrap();
                }
                Task::none()
            }
        };
    }
    let n = app.visual.stage;
    app.visual.stage += 1;
    if n == 0 {
        let chat = app.current().chat.clone();
        let bin = huddlemux_core::system::resolve(chat.connection.provider(), &chat.cwd).unwrap();
        assert!(
            std::fs::read_to_string(bin)
                .unwrap()
                .contains("Test-only line-oriented peer")
        );
        let mut library = Library::default();
        for i in 0..10000 {
            library.rows.push(Row {
                title: format!("Oturum {i}"),
                query: format!("ödeme durumu {i}"),
                key: i.to_string(),
                chat: chat.clone(),
                last: huddlemux_core::time::now(),
            })
        }
        app.library = Arc::new(library);
        return app.update(Msg::Start(Command::Send("Birinci akış".into())));
    }
    if n == 1 {
        return app.update(Msg::New(Connection::Codex));
    }
    if n == 2 {
        let table = format!(
            "| Ad | Sonuç |\n|---|---|\n{}",
            "| Türkçe | Geçti |\n".repeat(64)
        );
        let code = format!("```rust\n{}```", "let değer = 3;\n".repeat(140));
        for i in 0..10000 {
            let s = match i % 23 {
                0 => code.clone(),
                1 => table.clone(),
                2 => "```diff\n-önce\n+sonra\n```".into(),
                _ => format!("Kayıt {i} · Akış ve arşiv performans testi"),
            };
            app.tab().add_doc(Doc::new(i % 2 == 0, s))
        }
        return app.update(Msg::Start(Command::Send("İkinci akış".into())));
    }
    let now = Instant::now();
    if let Some(prev) = app.visual.last {
        println!("FRAME {n} {}", now.duration_since(prev).as_micros())
    }
    for start in std::mem::take(&mut app.visual.deltas) {
        println!("DELTA {n} {}", start.elapsed().as_micros())
    }
    if n == 25 {
        println!("PROVIDERS {}", app.tabs.iter().filter(|t| t.busy).count());
    }
    if n == 420 {
        return iced::exit();
    }
    if n > 420 {
        return Task::none();
    }
    app.visual.last = Some(Instant::now());
    if n < 135 {
        return app.update(Msg::Edit(text_editor::Action::Edit(
            text_editor::Edit::Insert('i'),
        )));
    }
    if n < 260 {
        if !app.palette_open() {
            let _ = app.update(Move::Open(Level::All, String::new()).into());
        }
        return app.update(Move::Typed(format!("ödeme durumu {}", n % 9)).into());
    }
    let y = (n - 260) as f32 * 38.;
    let _ = app.update(Msg::Scrolled(100., y));
    operation::scroll_to("messages", scrollable::AbsoluteOffset { x: 0., y })
}

/// Whether a script has put made-up assistants in place. Nobody else may be asked.
/// Unit tests ask nobody: they give the answers themselves (usage/ask.rs, `next_check`).
pub(crate) fn has_peers() -> bool {
    cfg!(test) || setting("CASE").as_deref() == Ok("agents")
}
pub fn is_browser() -> bool {
    setting("CASE").as_deref() == Ok("browser")
        && env::var("OPENAI_API_KEY").as_deref() == Ok("local-test-only")
        && option("SCREENSHOTS").is_some()
}
pub struct Fixture;
impl huddlemux_core::http::Transport for Fixture {
    fn post(
        &mut self,
        _: &std::ffi::CStr,
        _: &[String],
        _: &str,
        on_data: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        use std::io::Write;
        let path = PathBuf::from(env::var_os("HOME").unwrap()).join("api-count");
        writeln!(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .unwrap(),
            "post"
        )
        .unwrap();
        on_data(b"data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"Test akisi\"}\n\n");
        for i in 1..=60 {
            if !on_data(
                format!(
                    "data: {{\"type\":\"response.output_text.delta\",\"delta\":\"Adım {i} \"}}\n\n"
                )
                .as_bytes(),
            ) {
                return Err("Durduruldu".into());
            }
            std::thread::sleep(Duration::from_millis(60))
        }
        on_data(b"data: {\"type\":\"response.completed\",\"response\":{}}\n\n");
        Ok(())
    }
}

/// Run each real adapter against a local peer. Stage advancement waits for the
/// matching message rather than assuming that a screenshot timer means success.
fn summaries(app: &mut App) -> Task<Msg> {
    use crate::{
        app::{Page, SettingsTab},
        story::Kind,
    };
    let agy = Connection::LocalAcp(Profile::Antigravity);
    let index = app.visual.stage / 8;
    let stage = app.visual.stage % 8;
    if index >= 3 {
        match stage {
            0 => {
                app.visual.stage += 1;
                return app.update(Msg::Preferences(SettingsTab::Chat));
            }
            1 => return shot(app, "options"),
            2 => {
                app.visual.stage += 1;
                return app.update(Msg::Preferences(SettingsTab::Look));
            }
            3 => return shot(app, "appearance"),
            _ => {
                let missing: Vec<_> = SUMMARY_CHECKS
                    .iter()
                    .filter(|c| !app.visual.summary_checks.iter().any(|s| s == *c))
                    .collect();
                assert!(missing.is_empty(), "busy-line checks skipped: {missing:?}");
                return app.update(Msg::Quit);
            }
        }
    }
    let (provider, key) = [
        (Connection::Codex, "codex"),
        (Connection::Claude, "claude"),
        (agy, "agy"),
    ][index];
    if stage == 0 {
        assert!(
            std::fs::read_to_string(
                huddlemux_core::system::resolve(provider.provider(), &app.current().chat.cwd)
                    .unwrap()
            )
            .unwrap()
            .contains("Test-only line-oriented peer")
        );
        app.visual.stage += 1;
        return app.update(Msg::New(provider));
    }
    if stage == 1 {
        app.visual.stage += 1;
        app.tab().draft =
            text_editor::Content::with_text("Arşivdeki Türkçe başlıkları kontrol eder misin?");
        return app.update(Msg::Send);
    }
    let tab = app.current();
    assert_eq!(tab.chat.connection, provider);
    let doc = tab.docs.last().unwrap();
    let a = doc.attempt.as_ref().unwrap();
    let told = |kind| {
        let mut pieces = doc.pieces.iter().filter(move |p| p.kind == kind);
        pieces.next().map_or("", |p| p.text.as_str())
    };
    assert!(!a.summary.contains("PRIVATE") && !a.phase.contains("PRIVATE"));
    assert!(doc.pieces.iter().all(|p| !p.text.contains("PRIVATE")));
    assert_eq!(tab.docs.len(), 2);
    match stage {
        2 => {
            if provider == agy {
                if a.plan.is_empty() {
                    return Task::none();
                }
                assert!(a.summary.is_empty() && a.plan[1].starts_with("Sürüyor"));
            } else if !a.summary.ends_with(if provider == Connection::Claude {
                "ediyorum."
            } else {
                "etmek."
            }) {
                return Task::none();
            }
            assert!(tab.busy && a.thinking);
            return shot(app, key);
        }
        3 => {
            let id = a.id;
            app.visual.stage += 1;
            let _ = app.update(Msg::Expand(id, true));
            return app.update(Msg::Pick("thinking".into(), "off".into()));
        }
        4 => {
            assert!(!app.prefs.show_summary(provider));
            assert_eq!(tab.draft.text(), "");
            // Summaries off: the busy line keeps a generic label and the time.
            if tab.busy && !tab.waiting() {
                let line = app.busy_line().unwrap();
                assert_eq!(line.label, "Çalışıyor…");
                assert!(line.meta.starts_with(|c: char| c.is_ascii_digit()));
                println!(
                    "busy-line {key} summaries off: {} ({})",
                    line.label, line.meta
                );
                app.visual
                    .summary_checks
                    .push(format!("{key} summaries off"));
            }
            // The peer goes on with its turn (hold() in scripts/test_peer.py).
            let home = std::path::PathBuf::from(huddlemux_core::model::home().unwrap());
            std::fs::write(home.join(format!("summaries-go-{key}")), "go").unwrap();
            app.visual.stage += 1;
            return app.update(Msg::Pick("thinking".into(), "on".into()));
        }
        5 if tab.waiting() => {
            let line = app.busy_line().unwrap();
            assert_eq!(line.tone, crate::busy_line::Tone::Approval);
            assert_eq!(line.label, "İzin bekleniyor…");
            println!("busy-line {key} approval: {} ({})", line.label, line.meta);
            app.visual.summary_checks.push(format!("{key} approval"));
            let r = app.current().pending[0].clone();
            return app.respond(r.id, r.turn, r.key, Answer::Deny);
        }
        5 if !tab.busy => {
            assert!(app.prefs.show_summary(provider));
            assert_eq!(a.expanded, Some(true));
            assert!(a.end.is_some() && a.failure.is_none());
            assert!(!tab.docs.last().unwrap().raw.contains("PRIVATE"));
            match provider {
                Connection::Claude => {
                    assert_eq!(told(Kind::Thought).matches("Önce").count(), 1);
                    assert_eq!(told(Kind::Remark), "Arşiv okuyucusu incelendi.");
                    assert_eq!(a.steps[0].name, "Read");
                    assert!(a.steps[0].detail.is_empty());
                    return shot(app, "claude-done");
                }
                Connection::Codex => {
                    assert_eq!(told(Kind::Thought).matches("Sınır").count(), 1)
                }
                _ => assert!(a.summary.is_empty()),
            }
            app.visual.stage += 1;
        }
        6 => {
            app.visual.stage += 1;
            if provider == agy {
                return app
                    .update(crate::preferences::Set::Thoughts(provider.provider(), false).into());
            }
        }
        7 => {
            assert_eq!(app.page, Page::Chat);
            app.visual.stage += 1;
        }
        _ => {}
    }
    Task::none()
}

fn layout_cases(app: &mut App) -> Task<Msg> {
    use crate::app::{Menu, Page, Popup};
    use huddlemux_core::failure::{Failure, Kind};
    use iced::widget::{operation, scrollable};
    let step = app.visual.stage;
    let msg = match step {
        0 => return shot(app, "empty"),
        1 => Msg::Menu(Menu::Model),
        2 => return shot(app, "model-new"),
        3 => {
            let _ = app.update(Msg::Escape);
            let t = app.tab();
            t.title = "Proje notları".into();
            t.state.context = Some(106296);
            t.state.capacity = Some(258400);
            let v=huddlemux_core::json::parse(br#"{"rateLimits":{"primary":{"usedPercent":91,"windowDurationMins":10080},"secondary":{"usedPercent":26,"windowDurationMins":300}}}"#).unwrap();
            t.limits = huddlemux_core::allowance::codex(&v, huddlemux_core::time::now());
            t.turn += 1;
            t.begin_attempt("Tamam".into(), None);
            t.docs
                .last_mut()
                .unwrap()
                .think("Okunabilir özet ve proje adımları incelendi.", None);
            t.docs.last_mut().unwrap().append("## Çalışma notları\n\nTürkçe başlıktaki **İı Şş Ğğ Çç Öö Üü** çiftlerini kontrol ettim. Şimdi iki adımı birlikte ele alabiliriz.\n\n1. Arşivdeki kayıtları gözden geçir.\n2. Değişiklikleri karşılaştır.");
            let a = t.attempt().unwrap();
            a.start -= Duration::from_secs(6);
            a.finish(false, true, false);
            t.response = None;
            app.filter();
            // Include the short user bubble in the geometry check even when
            // the answer and its meters fill a short window.
            app.visual.stage += 1;
            return operation::scroll_to(
                "messages",
                scrollable::AbsoluteOffset { x: 0., y: 10_000. },
            );
        }
        4 => return shot(app, "conversation"),
        5 => Msg::Menu(Menu::Model),
        6 => return shot(app, "model"),
        7 => {
            let _ = app.update(Msg::Escape);
            Msg::Expand(1, true)
        }
        8 => return shot(app, "summary"),
        9 => Msg::Page(Page::Settings),
        10 => return shot(app, "settings"),
        11 => Msg::Page(Page::Connections),
        12 => return shot(app, "connections"),
        13 => {
            let _ = app.update(Msg::Escape);
            Msg::Palette(Move::Open(Level::All, String::new()))
        }
        14 => return shot(app, "search"),
        15 => {
            let _ = app.update(Msg::Escape);
            Msg::Popup(Some(Popup::Chat))
        }
        16 => return shot(app, "menu"),
        17 => {
            let _ = app.update(Msg::Escape);
            let t = app.tab();
            t.turn += 1;
            t.begin_attempt("Bir kez daha kontrol et.".into(), None);
            t.docs
                .last_mut()
                .unwrap()
                .append("Yanıtın ilk bölümü burada.");
            let a = t.attempt().unwrap();
            a.failure = Some(Failure::of(Kind::Model));
            a.finish(true, true, false);
            t.response = None;
            Msg::Latest
        }
        18 => return shot(app, "error"),
        19 => {
            let t = app.tab();
            t.busy = true;
            t.pending.push(crate::worker::Request::new(
                t.id,
                t.turn,
                17,
                "Komut çalıştırma".into(),
                "cargo test\nProje testleri çalıştırılacak.\n- let sınır = 3;\n+ let sınır = 4;"
                    .into(),
            ));
            Msg::Latest
        }
        20 => return shot(app, "approval"),
        21 => {
            let t = app.tab();
            t.pending.clear();
            t.busy = false;
            t.add_doc(crate::app::Doc::new(
                true,
                format!(
                    "Arşiv 👋 שלום https://example.org/{}",
                    "uzunbiradres".repeat(12)
                ),
            ));
            t.add_doc(crate::app::Doc::new(false,"```rust\nlet şehir = \"İstanbul\";\n```\n\n| Gün | Şehir |\n|---|---|\n| Bugün | İzmir |".into()));
            Msg::Latest
        }
        22 => return shot(app, "code"),
        23 => {
            let t = app.tab();
            t.followups
                .queue
                .add("İlk bulguyu açıkla".into(), t.turn)
                .unwrap();
            t.followups
                .queue
                .add("Son testi özetle".into(), t.turn)
                .unwrap();
            t.followups.queue.pause();
            Msg::Queue(crate::follow::Action::Show)
        }
        24 => return shot(app, "queue"),
        25 => {
            app.tab().followups.show = false;
            Msg::Switch(huddlemux_core::connection::Connection::Claude)
        }
        26 => return shot(app, "transfer"),
        27 => {
            let _ = app.update(Msg::Escape);
            crate::ssh::page(crate::ssh::Access::Ssh)
        }
        28 => Msg::Tick,
        29 => return shot(app, "ssh-guide"),
        30 => crate::ssh::message(crate::ssh::Ui::Step(crate::ssh::Step::Key)),
        31 => return shot(app, "ssh-key"),
        32 => {
            let _ = app.update(crate::ssh::message(crate::ssh::Ui::Field(
                1,
                "tester@fixture.invalid".into(),
            )));
            crate::ssh::message(crate::ssh::Ui::Step(crate::ssh::Step::Verify))
        }
        33 => return shot(app, "ssh-verify"),
        _ => return usage_age::run(app, step - usage_age::FIRST),
    };
    app.visual.stage += 1;
    app.update(msg)
}
/// What stands in the place of OpenSSH. scripts/ssh_window_smoke.py has no second computer.
#[cfg(not(windows))]
pub(crate) fn ssh_program() -> Option<PathBuf> {
    env::var_os("TEST_SSH_PROGRAM").map(PathBuf::from)
}
fn ssh_cases(app: &mut App) -> Task<Msg> {
    use crate::ssh::{Access, Ui, message};
    if app.is_far() {
        // The window of that computer is on its way there by itself.
        app.visual.stage = app.visual.stage.max(6)
    }
    let step = app.visual.stage;
    let pick = |app: &App| {
        app.ssh_link()
            .unwrap()
            .rows
            .iter()
            .find(|v| v["session"] == "demo")
            .unwrap()["key"]
            .as_u64()
            .unwrap()
    };
    let msg = match step {
        0 => message(Ui::Page(Access::Ssh)),
        1 => {
            for (i, key) in ["NAME", "HOST", "USER", "PORT"].iter().enumerate() {
                let _ = app.update(message(Ui::Field(
                    i as u8,
                    env::var(format!("TEST_SSH_{key}")).unwrap(),
                )));
            }
            Msg::Tick
        }
        2 => return shot(app, "ssh-settings"),
        3 => message(Ui::Test(None)),
        4 if app.ssh.testing => return Task::none(),
        4 => {
            assert!(app.ssh.error.is_empty(), "{}", app.ssh.error);
            assert_eq!(
                app.ssh.hello["user_install"] == true,
                env::var("TEST_SSH_FALLBACK").as_deref() == Ok("1")
            );
            return shot(app, "ssh-project");
        }
        5 => message(Ui::Select(
            app.ssh.hello["projects"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["dir"].as_str().unwrap().ends_with("/test"))
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .into(),
        )),
        6 if !app.is_far() => {
            // The computer is saved and gets a window of its own. This build only says so.
            if app.toast.is_none() {
                return Task::none();
            }
            assert!(app.current().ssh.is_none() && app.ssh_link().is_none());
            app.visual.stage = 99;
            return shot(app, "ssh-window");
        }
        6 if app.ssh_link().is_none() => {
            assert!(app.ssh.error.is_empty(), "{}", app.ssh.error);
            return Task::none();
        }
        6 => Msg::Projects,
        7 => return shot(app, "ssh-devices"),
        8 => {
            let _ = app.update(Msg::Escape);
            message(Ui::Open(pick(app)))
        }
        9 if app.current().loading => return Task::none(),
        9 => {
            assert!(!app.current().docs.is_empty());
            return shot(app, "ssh-history");
        }
        10 => message(Ui::Grant(true)),
        11 if !app.ssh_link().unwrap().write => return Task::none(),
        11 if !app.current().ssh.as_ref().unwrap().terminal.is_empty() => {
            app.visual.stage = 29;
            Msg::Latest
        }
        11 => {
            app.tab().draft = text_editor::Content::with_text("izin · Masaüstü SSH");
            Msg::Send
        }
        12 if app.current().pending.is_empty() => return Task::none(),
        12 => return shot(app, "ssh-approval"),
        13 => {
            let p = &app.current().pending[0];
            let (id, turn, key) = (p.id, p.turn, p.key);
            app.visual.stage += 1;
            return app.respond(id, turn, key, Answer::Allow);
        }
        14 if app.current().busy => return Task::none(),
        14 => {
            assert!(
                app.current()
                    .docs
                    .last()
                    .unwrap()
                    .raw
                    .contains("Değişiklik")
            );
            return shot(app, "ssh-chat");
        }
        15 => Msg::New(Connection::Codex),
        16 => {
            app.tab().draft = text_editor::Content::with_text("bekle · Durdurma");
            Msg::Send
        }
        17 if !app
            .current()
            .docs
            .last()
            .is_some_and(|d| d.raw.contains("Değişiklik")) =>
        {
            return Task::none();
        }
        17 => Msg::Cancel,
        18 if app.current().busy => return Task::none(),
        18 => {
            assert!(
                app.current()
                    .docs
                    .last()
                    .unwrap()
                    .attempt
                    .as_ref()
                    .unwrap()
                    .failure
                    .is_some()
            );
            message(Ui::Open(pick(app)))
        }
        19 => {
            app.tab().draft = text_editor::Content::with_text("Taslağım");
            message(Ui::Disconnect(app.ssh_link().unwrap().profile.id()))
        }
        20 => return shot(app, "ssh-disconnected"),
        21 => message(Ui::Reconnect),
        22 if app.ssh.testing || app.current().loading => return Task::none(),
        22 => {
            assert_eq!(app.current().draft.text(), "Taslağım");
            assert!(!app.ssh_link().unwrap().write);
            return shot(app, "ssh-reconnected");
        }
        23 => message(Ui::Grant(true)),
        24 if !app.ssh_link().unwrap().write => return Task::none(),
        24 => {
            app.tab().draft = text_editor::Content::with_text("yönlendir");
            Msg::Send
        }
        25 if app.current().busy && !app.current().followups.can_steer => return Task::none(),
        25 => {
            assert!(app.current().busy, "{}", app.current().error);
            app.tab().draft = text_editor::Content::with_text("İkinci kontrol");
            Msg::Queue(crate::follow::Action::Add)
        }
        26 if app.current().followups.pending.is_some() => return Task::none(),
        26 => {
            assert_eq!(
                app.current().followups.queue.rows().len(),
                1,
                "{}",
                app.current().error
            );
            assert!(app.current().draft.text().is_empty());
            Msg::Queue(crate::follow::Action::Toggle)
        }
        27 if app.current().followups.pending.is_some() => return Task::none(),
        27 => {
            assert!(app.current().followups.queue.paused);
            if !app.current().followups.show {
                return app.update(Msg::Queue(crate::follow::Action::Show));
            }
            return shot(app, "ssh-queue");
        }
        28 => {
            if app.current().followups.show {
                return app.update(Msg::Queue(crate::follow::Action::Show));
            }
            app.tab().draft = text_editor::Content::with_text("İlk bulgu");
            Msg::Queue(crate::follow::Action::Steer)
        }
        29 if app.current().busy => return Task::none(),
        29 => {
            assert!(
                app.current().draft.text().is_empty(),
                "{}",
                app.current().error
            );
            assert!(
                app.current()
                    .docs
                    .last()
                    .unwrap()
                    .raw
                    .contains("Tamamlandı")
            );
            app.visual.stage = 39;
            message(Ui::Disconnect(app.ssh_link().unwrap().profile.id()))
        }
        40 => message(Ui::Reconnect),
        41 if app.ssh.testing || app.current().loading => return Task::none(),
        41 => {
            let q = &app.current().followups.queue;
            assert!(q.paused && q.rows().len() == 1 && q.rows()[0].text == "İkinci kontrol");
            message(Ui::Grant(true))
        }
        42 if !app.ssh_link().unwrap().write => return Task::none(),
        42 => Msg::Queue(crate::follow::Action::Toggle),
        43 if app.current().busy
            || app.current().followups.pending.is_some()
            || app.current().followups.ready =>
        {
            return Task::none();
        }
        43 => {
            assert!(
                app.current().followups.queue.rows().is_empty(),
                "{}",
                app.current().error
            );
            assert!(
                app.current()
                    .docs
                    .last()
                    .unwrap()
                    .raw
                    .contains("Değişiklik")
            );
            return shot(app, "ssh-queue-complete");
        }
        // A picture and a file of this computer go to the other one.
        44 => {
            let dir = std::path::PathBuf::from(env::var("TEST_SSH_FILES").unwrap());
            let files = ["ekran.png", "iş planı.md"].map(|name| dir.join(name));
            app.visual.stage += 1;
            return app.drop_files(&files);
        }
        45 if app.current().pictures.len() < 2 => return Task::none(),
        45 => {
            app.tab().draft = text_editor::Content::with_text("Eklere bak");
            Msg::Send
        }
        46 if app.current().busy || app.current().brings() => return Task::none(),
        46 => {
            let t = app.current();
            assert!(t.pictures.is_empty() && t.error.is_empty(), "{}", t.error);
            let last = t.docs.last().unwrap().attempt.as_ref().unwrap();
            assert!(last.failure.is_none(), "{:?}", last.failure);
            return shot(app, "ssh-files");
        }
        30 if !app
            .current()
            .docs
            .last()
            .is_some_and(|d| d.raw.contains("Değişiklik")) =>
        {
            return Task::none();
        }
        30 => {
            assert!(!app.ssh_writable());
            return shot(app, "ssh-terminal");
        }
        31 if !app.current().ssh.as_ref().unwrap().released => return Task::none(),
        31 => message(Ui::Handoff),
        32 if app.current().loading || app.current().ssh.as_ref().unwrap().previous => {
            return Task::none();
        }
        32 => {
            assert!(app.ssh_writable());
            app.tab().draft = text_editor::Content::with_text("Terminalden devam");
            Msg::Send
        }
        33 if app.current().busy => return Task::none(),
        33 => {
            assert_eq!(app.current().chat.id.as_deref(), Some("demo"));
            assert!(
                app.current()
                    .docs
                    .last()
                    .unwrap()
                    .attempt
                    .as_ref()
                    .unwrap()
                    .failure
                    .is_none()
            );
            return shot(app, "ssh-handoff");
        }
        _ => Msg::Quit,
    };
    app.visual.stage += 1;
    app.update(msg)
}

fn agent_cases(app: &mut App) -> Task<Msg> {
    use crate::app::Page;
    let stage = app.visual.stage;
    if stage == 0 {
        for c in [
            Connection::Claude,
            Connection::Codex,
            Connection::LocalAcp(Profile::Antigravity),
        ] {
            let exe =
                huddlemux_core::system::resolve(c.provider(), &app.current().chat.cwd).unwrap();
            assert!(
                std::fs::read_to_string(exe)
                    .unwrap()
                    .contains("Test-only line-oriented peer")
            );
        }
        app.visual.stage += 1;
        return app.update(Msg::New(Connection::Claude));
    }
    if stage == 1 {
        app.visual.stage += 1;
        app.tab().draft = text_editor::Content::with_text("Değişen dosyaları incele.");
        return app.update(Msg::Send);
    }
    // The page counts the archive first and then asks one assistant after the other.
    let asking = app.usage.loading || app.asked.busy();
    if stage >= 8 {
        if asking {
            return Task::none();
        }
        if stage == 8 {
            assert_eq!(app.usage.report.cards.len(), 3);
            assert_eq!(app.usage.report.cards[0].windows[0].remaining, Some(13.));
            return shot(app, "usage");
        }
        return app.update(Msg::Quit);
    }
    let t = app.current();
    let Some(doc) = t.docs.last() else {
        return Task::none();
    };
    let Some(a) = doc.attempt.as_ref() else {
        return Task::none();
    };
    assert!(!doc.raw.contains("PRIVATE") && !a.summary.contains("PRIVATE"));
    if a.steps.len() < 23 {
        return Task::none();
    }
    assert_eq!(a.steps.len(), 23);
    assert_eq!(a.agents.len(), 5);
    assert!(a.steps.iter().any(|s| s.detail == "src/progress.rs"));
    assert!(
        a.steps
            .iter()
            .any(|s| s.detail == "cargo test --locked --offline")
    );
    let id = a.id;
    let msg = match stage {
        2 => {
            assert!(doc.raw.is_empty());
            assert_eq!(
                huddlemux_core::agents::count(&a.agents),
                "2 çalışıyor · 2 tamamlandı · 1 hata"
            );
            return shot(app, "activity");
        }
        3 => Msg::AgentList(id),
        // A press on a row opens the sheet of that sub-agent.
        4 => crate::aide::Act::Open(id, 4).into(),
        5 => {
            let sheet = t.aides.open.as_ref().unwrap();
            assert_eq!((sheet.turn, sheet.row.number), (id, 4));
            return shot(app, "agents");
        }
        6 => {
            if t.busy || a.agents[3].status != huddlemux_core::agents::Status::Complete {
                return Task::none();
            }
            assert_eq!(a.agents[4].status, huddlemux_core::agents::Status::Running);
            Msg::Page(Page::Usage)
        }
        7 => {
            if asking {
                return Task::none();
            }
            Msg::QuotaRefresh
        }
        _ => unreachable!(),
    };
    app.visual.stage += 1;
    app.update(msg)
}
