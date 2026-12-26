//! HUDDLEMUX_CASE=turns: consecutive answers of one provider turn. A Codex log
//! and a Claude log are written into HOME and loaded through the real
//! history path (App::load -> load_history -> story::past::read ->
//! Msg::Loaded). Shots: the end of the Codex conversation (a turn that
//! crosses midnight), its top (a turn with three answers, unfolded), that turn
//! in raw view, a word that was looked for and led into the first turn, and
//! the Claude text / tool / text pattern, folded and with its steps, and a question
//! that went out with pictures. Every time is pinned. Never compiled into the shipped
//! app.
use super::shot;
use crate::{
    app::{App, Msg},
    find::Ask,
    layout::{GAP, RUN_GAP},
};
use huddlemux_core::{chat::Chat, connection::Connection};
use iced::{
    Task,
    widget::{operation, scrollable},
};
use std::path::{Path, PathBuf};

/// Codex: turn 1 on 20 Aralık 10:40 (UTC+03) with three answers; turn 2
/// sent 23:58 whose second answer arrives after midnight (21 Aralık).
const CODEX: &str = r#"{"timestamp":"2026-12-20T07:39:58.000Z","type":"session_meta","payload":{"id":"turns","cwd":"/proje"}}
{"timestamp":"2026-12-20T07:40:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"Gece çalışan testleri incele ve durumu özetle."}}
{"timestamp":"2026-12-20T07:41:10.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Önce son üç çalıştırmanın kaydını açıyorum."}}
{"timestamp":"2026-12-20T07:42:20.000Z","type":"event_msg","payload":{"type":"agent_message","message":"İki çalıştırma temiz geçmiş. Üçüncüsünde bir ağ zaman aşımı var; test kodundan kaynaklanmıyor."}}
{"timestamp":"2026-12-20T07:43:30.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Sonuç: 214 test geçti, 2 test atlandı. Zaman aşımı yeniden denemede kayboldu."}}
{"timestamp":"2026-12-20T20:58:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"Yedekleme betiğini çalıştır, bitince haber ver."}}
{"timestamp":"2026-12-20T20:59:00.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Yedekleme başladı, arşiv 3,2 GB."}}
{"timestamp":"2026-12-20T21:01:30.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Yedekleme bitti. Sonuç: arşiv doğrulandı, eksik dosya yok."}}
"#;
/// Claude Code writes one record per content block: text, tool_use, the
/// tool_result as a user record (no text), then two more text blocks.
const CLAUDE: &str = r#"{"type":"user","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:10:00.000Z","message":{"role":"user","content":"Yapılandırma dosyasındaki eski anahtarları bul ve kaldır."}}
{"type":"assistant","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:10:20.000Z","message":{"role":"assistant","content":[{"type":"text","text":"Önce yapılandırma dosyasını okuyorum."}]}}
{"type":"assistant","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:10:21.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"config.toml"}}]}}
{"type":"user","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:10:22.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"[server]\nport = 8080"}]}}
{"type":"assistant","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:11:05.000Z","message":{"role":"assistant","content":[{"type":"text","text":"İki eski anahtar buldum: legacy_port ve old_token. İkisi de artık okunmuyor."}]}}
{"type":"assistant","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:11:40.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Edit","input":{"file_path":"/proje/config.toml","old_string":"legacy_port = 80\\nold_token = \"\"\\n","new_string":""}}]}}
{"type":"user","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:11:42.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","content":"ok"}]},"toolUseResult":{"filePath":"/proje/config.toml","structuredPatch":[{"oldStart":1,"oldLines":5,"newStart":1,"newLines":3,"lines":[" [server]"," port = 8080","-legacy_port = 80","-old_token = \"\""," host = \"0.0.0.0\""]}]}}
{"type":"assistant","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:11:50.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t3","name":"Bash","input":{"command":"cargo test --locked","description":"Testleri çalıştırır"}}]}}
{"type":"user","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:13:20.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t3","content":"test result: ok. 214 passed; 0 failed"}]}}
{"type":"assistant","sessionId":"claude-turns","cwd":"/proje","timestamp":"2026-12-20T06:13:32.000Z","message":{"role":"assistant","content":[{"type":"text","text":"İkisini de kaldırdım. Testler geçiyor."}]}}
"#;
/// Codex names a picture by its file and tells the model what it held. Of these two
/// files one is gone.
const PICTURES: &str = r#"{"timestamp":"2026-12-20T09:10:00.000Z","type":"session_meta","payload":{"id":"pictures","cwd":"/proje"}}
{"timestamp":"2026-12-20T09:10:01.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_image","image_url":"data:image/png;base64,@first"},{"type":"input_image","image_url":"data:image/png;base64,@second"}]}}
{"timestamp":"2026-12-20T09:10:01.000Z","type":"event_msg","payload":{"type":"user_message","message":"Bu iki ekran arasında ne değişmiş?","local_images":["/yok/a.png","/yok/b.png"]}}
{"timestamp":"2026-12-20T09:10:40.000Z","type":"event_msg","payload":{"type":"agent_message","message":"İkincisinde düğme sağa taşınmış, başlık da küçülmüş."}}
{"timestamp":"2026-12-20T09:12:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"Peki bu?","local_images":["/yok/c.png"]}}
{"timestamp":"2026-12-20T09:12:20.000Z","type":"event_msg","payload":{"type":"agent_message","message":"O görsele artık ulaşamıyorum. Yeniden ekler misin?"}}
"#;
/// Two pictures of a window, as text.
fn pictures() -> String {
    let screen = |at: u32| {
        let picture = image::RgbImage::from_fn(320, 200, |x, y| {
            let button = (at..at + 70).contains(&x) && (140..166).contains(&y);
            let title = (24..24 + at).contains(&x) && (28..42).contains(&y);
            image::Rgb(match (button, title) {
                (true, _) => [217, 119, 87],
                (_, true) => [90, 100, 112],
                _ => [232, 236, 240],
            })
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let mut text = String::new();
        huddlemux_core::picture::encode(bytes.get_ref(), &mut text);
        text
    };
    let log = PICTURES.replace("@first", &screen(200));
    log.replace("@second", &screen(90))
}
/// Roles of the loaded Codex and Claude pages (true = user).
const CODEX_ROLES: [bool; 7] = [true, false, false, false, true, false, false];
const CLAUDE_ROLES: [bool; 2] = [true, false];
/// The last answer of the Codex conversation's first turn.
const FIRST_TURN_END: usize = 3;
/// Stands in the last answer of the second turn and in a message of the first
/// one that is folded away.
const QUERY: &str = "çalıştırma";
/// Past the top of the whole conversation (clamped by the scrollable).
const TOP_OFFSET: f32 = 100_000.;

fn write(name: &str, log: &str) -> PathBuf {
    let home = PathBuf::from(huddlemux_core::model::home().unwrap());
    let path = home.join(name);
    std::fs::write(&path, log).unwrap();
    path
}

/// Point the current tab at an archive and load it through the real path.
fn open(app: &mut App, connection: Connection, path: &Path) -> Task<Msg> {
    let home = PathBuf::from(huddlemux_core::model::home().unwrap());
    let mut chat = Chat::at(connection, home, None).unwrap();
    chat.id = Some(path.file_stem().unwrap().to_string_lossy().into_owned());
    chat.source = Some(path.to_path_buf());
    let t = app.tab();
    t.chat = chat;
    t.title = "Gece testleri".into();
    app.load(true)
}

fn loaded(app: &App) -> bool {
    let t = app.current();
    !t.loading && !t.docs.is_empty()
}

fn drawn(app: &App) -> bool {
    app.current().docs[0].pictures.iter().all(|p| p.drawn())
}

fn roles(app: &App) -> Vec<bool> {
    app.current().docs.iter().map(|d| d.user).collect()
}

/// What each shot must show; checked right before the screenshot.
fn check(app: &App, name: &str) {
    let t = app.current();
    let n = t.docs.len();
    let heights: Vec<_> = t.docs.iter().map(|d| d.height).collect();
    let gaps: Vec<_> = (0..n).map(|i| t.gap(i)).collect();
    let ends: Vec<_> = (0..n).map(|i| t.ends_turn(i)).collect();
    let raw: Vec<_> = t.docs.iter().map(|d| d.raw_view).collect();
    println!(
        "turns: {name} roles={:?} gaps={gaps:?} ends={ends:?} raw={raw:?} heights={heights:?}",
        roles(app)
    );
    match name {
        "turns-latest" | "turns-top" | "turns-raw" => {
            assert_eq!(roles(app), CODEX_ROLES);
            // The answer after midnight opens a new block under its heading.
            if name == "turns-latest" {
                assert_eq!(gaps, [0., 0., 0., GAP, GAP, GAP, GAP]);
                assert_eq!(t.earlier(FIRST_TURN_END), Some((2, false)));
            } else {
                assert_eq!(gaps, [0., GAP, RUN_GAP, RUN_GAP, GAP, GAP, GAP]);
                assert_eq!(t.earlier(1), Some((2, true)));
            }
            assert_eq!(ends, [true, false, false, true, true, true, true]);
            // "Ham kaynak" on the turn's last answer switches the whole turn;
            // the drawn answers have their editors.
            for (i, r) in raw.iter().enumerate() {
                let shown = name == "turns-raw" && (1..=FIRST_TURN_END).contains(&i);
                assert_eq!(*r, shown, "{i}");
                assert_eq!(t.docs[i].selection.is_some(), shown, "{i}");
            }
        }
        // The words led into the first turn, which has opened for them.
        "turns-found" => {
            assert_eq!(roles(app), CODEX_ROLES);
            assert_eq!(gaps, [0., GAP, RUN_GAP, RUN_GAP, GAP, GAP, GAP]);
        }
        // What it did is known, so it is one turn.
        "turns-claude" | "turns-claude-open" => {
            assert_eq!(roles(app), CLAUDE_ROLES);
            assert_eq!((gaps, ends), (vec![0., GAP], vec![true, true]));
            assert_eq!(t.docs[1].attempt.as_ref().unwrap().steps.len(), 3);
        }
        _ => {}
    }
}

fn snap(app: &mut App, name: &'static str) -> Task<Msg> {
    check(app, name);
    shot(app, name)
}

fn top() -> Task<Msg> {
    operation::scroll_to(
        "messages",
        scrollable::AbsoluteOffset {
            x: 0.,
            y: TOP_OFFSET,
        },
    )
}

/// Moves to the next stage and runs `task`; used for idle ticks that let the
/// sensors measure and the visible window follow a scroll.
fn next(app: &mut App, task: Task<Msg>) -> Task<Msg> {
    app.visual.stage += 1;
    task
}

pub fn run(app: &mut App) -> Task<Msg> {
    match app.visual.stage {
        0 => {
            let path = write("turns.jsonl", CODEX);
            app.visual.stage += 1;
            open(app, Connection::Codex, &path)
        }
        1 if !loaded(app) => Task::none(),
        1 => {
            let msg = app.update(Msg::Latest);
            next(app, msg)
        }
        2 | 3 => next(app, Task::none()),
        4 => snap(app, "turns-latest"),
        5 => {
            let _ = app.update(Msg::Unfold(FIRST_TURN_END));
            next(app, top())
        }
        6 | 7 => next(app, Task::none()),
        8 => snap(app, "turns-top"),
        9 => {
            let _ = app.update(Msg::Select(FIRST_TURN_END));
            next(app, top())
        }
        // A fresh text editor can miss its text in the first frame.
        10..=12 => next(app, top()),
        13 => snap(app, "turns-raw"),
        14 => {
            let path = write("turns.jsonl", CODEX);
            app.visual.stage += 1;
            open(app, Connection::Codex, &path)
        }
        15 if !loaded(app) => Task::none(),
        15 => {
            let msg = app.update(Msg::Latest);
            next(app, msg)
        }
        16 | 17 => next(app, Task::none()),
        18 => {
            let open = app.update(Ask::Open.into());
            let words = app.update(Ask::Text(QUERY.into()).into());
            next(app, Task::batch([open, words]))
        }
        19 => next(app, Task::none()),
        20 => snap(app, "turns-found"),
        21 => {
            let _ = app.update(Ask::Close.into());
            let path = write("claude-turns.jsonl", CLAUDE);
            app.visual.stage += 1;
            open(app, Connection::Claude, &path)
        }
        22 if !loaded(app) => Task::none(),
        22 => {
            let msg = app.update(Msg::Latest);
            next(app, msg)
        }
        23 | 24 => next(app, Task::none()),
        25 => snap(app, "turns-claude"),
        26 => {
            let turn = app.current().docs[1].attempt.as_ref().unwrap().id;
            let msg = app.update(Msg::Expand(turn, true));
            next(app, msg)
        }
        27 | 28 => next(app, Task::none()),
        29 => snap(app, "turns-claude-open"),
        30 => {
            let path = write("pictures.jsonl", &pictures());
            app.visual.stage += 1;
            open(app, Connection::Codex, &path)
        }
        31 if !loaded(app) || !drawn(app) => Task::none(),
        31 => {
            let msg = app.update(Msg::Latest);
            next(app, msg)
        }
        32 | 33 => next(app, Task::none()),
        34 => snap(app, "turns-pictures"),
        _ => app.update(Msg::Quit),
    }
}
