//! HUDDLEMUX_CASE=live: a chat that a terminal writes. Made-up logs of Claude Code
//! and Codex grow line by line in HOME while the window is open. The scene
//! prints how long each line took to be seen. Never compiled into the shipped
//! app.
use super::shot;
use crate::{
    app::{App, Msg, Tab},
    turn::Phase,
    worker::{Command, Handle, Input, Output, Wire},
};
use huddlemux_core::{json::quote, model, time};
use iced::{Task, widget::text_editor::Content};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{Mutex, mpsc::Receiver},
    time::Instant,
};

pub(super) const CLAUDE: &str = ".claude/projects/-proje/terminal.jsonl";
const CODEX: &str = ".codex/sessions/2026/12/22/rollout-2026-12-22T10-00-00-kod.jsonl";
/// Sent while the terminal answers, and what is typed after that.
const HELD: &str = "Sonucu tabloya da yaz.";
const NEXT: &str = "Grafiği sonra konuşuruz.";
/// The end of the terminal's answer, and the answer to the message that waited for it.
const PASSED: &str = "Bütün testler geçti.";
const ADDED: &str = "Sonucu `olcumler.md` içindeki tabloya da yazdım.";

pub(super) fn home() -> PathBuf {
    PathBuf::from(model::home().unwrap())
}
pub(super) fn add(log: &str, lines: &[String]) {
    let path = home().join(log);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = fs::OpenOptions::new().create(true).append(true).open(path);
    let mut file = file.unwrap();
    for line in lines {
        writeln!(file, "{line}").unwrap()
    }
}
/// The time of a row that was written so many seconds ago.
fn ago(seconds: i64) -> String {
    let at = time::now() - seconds;
    let clock = at.rem_euclid(time::DAY);
    let mut day = time::parse("2026-01-01T00:00:00Z").unwrap();
    let (mut year, mut month) = (2026, 1);
    loop {
        let leap = year % 4 == 0;
        let days = match month {
            2 => 28 + i64::from(leap),
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        if at < day + days * time::DAY {
            break;
        }
        day += days * time::DAY;
        (year, month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        }
    }
    let date = (at - day) / time::DAY + 1;
    let (h, m, s) = (clock / 3600, clock / 60 % 60, clock % 60);
    format!("{year}-{month:02}-{date:02}T{h:02}:{m:02}:{s:02}Z")
}
pub(super) fn claude(seconds: i64, user: bool, stop: &str, content: &str) -> String {
    let kind = if user { "user" } else { "assistant" };
    let project = quote(&home().join("proje").display().to_string());
    format!(
        r#"{{"type":"{kind}","sessionId":"terminal","cwd":{project},"timestamp":"{}","message":{{"role":"{kind}","model":"claude-opus-4-6","stop_reason":"{stop}","usage":{{"input_tokens":9400,"output_tokens":310}},"content":{content}}}}}"#,
        ago(seconds)
    )
}
pub(super) fn says(seconds: i64, stop: &str, text: &str) -> String {
    let block = format!(r#"[{{"type":"text","text":{}}}]"#, quote(text));
    claude(seconds, false, stop, &block)
}
pub(super) fn runs(id: &str, command: &str) -> String {
    let command = quote(command);
    let block = format!(
        r#"[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{"command":{command}}}}}]"#
    );
    claude(0, false, "tool_use", &block)
}
pub(super) fn result(id: &str, output: &str) -> String {
    let output = quote(output);
    let block = format!(r#"[{{"type":"tool_result","tool_use_id":"{id}","content":{output}}}]"#);
    claude(0, true, "", &block)
}
fn codex(kind: &str, payload: &str) -> String {
    let at = ago(0);
    format!(r#"{{"timestamp":"{at}","type":"{kind}","payload":{payload}}}"#)
}
fn event(payload: &str) -> String {
    codex("event_msg", payload)
}
fn item(item: &str) -> String {
    event(&format!(r#"{{"type":"item_completed","item":{item}}}"#))
}

/// Writes lines and goes on to the stage that waits for them.
fn write(app: &mut App, log: &str, lines: &[String]) -> Task<Msg> {
    add(log, lines);
    app.visual.stage += 1;
    Task::none()
}
/// Takes a picture when something can be seen, and says how long that took.
fn seen(app: &mut App, name: &'static str, there: bool) -> Task<Msg> {
    if !there {
        return Task::none();
    }
    let since = app.visual.start.map_or_else(Instant::now, |(_, at)| at);
    println!("live: {name} after {} ms", since.elapsed().as_millis());
    let docs = app.current().docs.iter().map(|d| (d.user, d.raw.len()));
    println!("live: {name} {:?}", docs.collect::<Vec<_>>());
    shot(app, name)
}
fn listed(app: &App, id: &str) -> Option<usize> {
    let mut rows = app.library.rows.iter();
    rows.position(|r| r.chat.id.as_deref() == Some(id))
}
fn open(app: &mut App, id: &str) -> Task<Msg> {
    let i = listed(app, id).unwrap();
    app.visual.stage += 1;
    app.update(Msg::Open(i))
}

/// Stands in for the assistant that this window has for the chat of the terminal: what it
/// is asked, and all that it was asked before. It starts nothing.
static ASSISTANT: Mutex<Option<(Receiver<Input>, Vec<String>)>> = Mutex::new(None);
fn asked() -> Vec<String> {
    let mut assistant = ASSISTANT.lock().unwrap();
    let Some((inbox, all)) = assistant.as_mut() else {
        return Vec::new();
    };
    all.extend(inbox.try_iter().map(|input| match input.cmd {
        Command::Send(message) => message.text,
        other => format!("{other:?}"),
    }));
    all.clone()
}
/// The message went out once, and what was typed after it is still in the box.
fn sent_once(t: &Tab) -> bool {
    asked() == [HELD] && t.held.is_none() && t.draft.text().trim_end() == NEXT
}
/// The chat of the terminal on this computer, also while another one is open.
fn terminal(app: &App) -> Option<&Tab> {
    let own = |t: &&Tab| t.ssh.is_none() && t.chat.id.as_deref() == Some("terminal");
    app.tabs.iter().find(own)
}
/// A message that is sent into the running answer of the terminal. It waits for the end.
fn held(app: &mut App, stage: usize) -> Task<Msg> {
    let t = app.current();
    let runs = t.runs_there() && !t.busy;
    let message = t.held.as_ref().map(|held| held.message.text.as_str());
    let waits = runs && message == Some(HELD) && app.any_held() && asked().is_empty();
    match stage {
        10 if runs => {
            let (assistant, inbox) = Handle::idle();
            *ASSISTANT.lock().unwrap() = Some((inbox, Vec::new()));
            app.tab().worker = Some(assistant);
            app.tab().draft = Content::with_text(HELD);
            app.visual.stage += 1;
            app.update(Msg::Send)
        }
        11 => {
            let empty = t.draft.text().trim().is_empty();
            seen(app, "live-held", waits && empty)
        }
        12 if waits => {
            app.tab().draft = Content::with_text(NEXT);
            let text = format!(
                "Liste artık tek sorguyla geliyor.\n\n| Ölçüm | Önce | Şimdi |\n|---|---|---|\n| Açılış | 1,8 sn | 90 ms |\n| Sorgu | 214 | 1 |\n\n{PASSED}"
            );
            let lines = [
                result("t2", "38 passed in 2.10s"),
                says(0, "end_turn", &text),
            ];
            write(app, CLAUDE, &lines)
        }
        13 => {
            // Two old messages, the turn of the terminal, and the one that has just begun.
            let [_, _, _, answer, message, _] = t.docs.as_slice() else {
                return Task::none();
            };
            let complete = |a: &crate::turn::Attempt| a.observed && a.status == Phase::Complete;
            let over = answer.raw.contains(PASSED)
                && answer.attempt.as_deref().is_some_and(complete)
                && !t.runs_there()
                && !t.fresh;
            let goes = message.user && message.raw == HELD && t.busy;
            let there = over && goes && sent_once(t);
            seen(app, "live-after", there)
        }
        _ => Task::none(),
    }
}
/// The assistant of this window answers that message. Its log says so too.
fn answers(app: &mut App) -> Task<Msg> {
    let lines = [
        claude(0, true, "", &quote(HELD)),
        says(0, "end_turn", ADDED),
    ];
    add(CLAUDE, &lines);
    let t = app.current();
    let (id, turn, chat) = (t.id, t.turn, Box::new(t.chat.clone()));
    let tell = |value| {
        Msg::Wire(Wire {
            arrived: Instant::now(),
            id,
            turn,
            value,
        })
    };
    let told = app.update(tell(Output::Delta(ADDED.into())));
    let done = app.update(tell(Output::Done(chat, Ok(()))));
    Task::batch([told, done])
}

/// A sub-agent of that chat, with what it is for and what it has done until now.
pub(super) fn agent(id: &str, title: &str, lines: &[String]) {
    let folder = CLAUDE.replace(".jsonl", "/subagents");
    let about = format!(
        r#"{{"agentType":"Explore","description":{},"spawnDepth":1}}"#,
        quote(title)
    );
    add(&format!("{folder}/agent-{id}.jsonl"), lines);
    fs::write(home().join(format!("{folder}/agent-{id}.meta.json")), about).unwrap();
}
/// Sub-agents that are told what to do in the terminal. One goes on after the answer.
fn crew(app: &mut App, stage: usize) -> Task<Msg> {
    let turn = app.current().docs.last().and_then(|d| d.attempt.as_ref());
    let rows = turn.map_or(0, |a| a.agents.len());
    let runs = app.current().runs_there();
    match stage {
        23 => {
            let ask = |seconds| claude(seconds, true, "", &quote("İncele"));
            let used = |seconds, name: &str, input: &str| {
                let block =
                    format!(r#"[{{"type":"tool_use","id":"x","name":"{name}","input":{input}}}]"#);
                claude(seconds, false, "tool_use", &block)
            };
            let asked = quote("Üç paketi paralel incele, sonra ortak sorunları listele.");
            let lines = [
                claude(75, true, "", &asked),
                says(70, "tool_use", "Üç paketi aynı anda inceletiyorum."),
            ];
            let file = |name| format!(r#"{{"file_path":"{name}"}}"#);
            let look = r#"{"command":"rg TODO","description":"İşaretleri tara"}"#;
            agent(
                "a1",
                "Ödeme paketini incele",
                &[
                    ask(68),
                    says(60, "tool_use", "Önce giriş noktalarına bakıyorum."),
                    used(50, "Read", &file("src/odeme/fis.py")),
                    used(40, "Bash", look),
                    says(30, "tool_use", "Fiş toplamı iki yerde yuvarlanıyor."),
                ],
            );
            agent(
                "a2",
                "Kargo paketini incele",
                &[ask(68), used(9, "Read", &file("tests/kargo_test.py"))],
            );
            agent(
                "a3",
                "Rapor paketini incele",
                &[ask(67), says(20, "end_turn", "Sorun yok.")],
            );
            write(app, CLAUDE, &lines)
        }
        24 if runs && rows == 3 => {
            let id = turn.unwrap().id;
            let first = turn.unwrap().agents[0].number;
            let _ = app.update(Msg::AgentList(id));
            let _ = app.update(crate::aide::Act::Open(id, first).into());
            app.tab().follow = true;
            app.visual.stage += 1;
            crate::app::bottom()
        }
        25 => seen(app, "live-crew", true),
        26 => {
            let _ = app.update(crate::aide::Act::Leave.into());
            let end = [says(0, "end_turn", "Kargo paketinde bir test eksik.")];
            add(&CLAUDE.replace(".jsonl", "/subagents/agent-a2.jsonl"), &end);
            let text =
                "İkisi bitti. Ödeme paketine bakan arka planda sürüyor, bitince özetleyeceğim.";
            write(app, CLAUDE, &[says(0, "end_turn", text)])
        }
        27 => seen(app, "live-crew-on", !runs && app.current().crew_works()),
        28 => {
            // The window lets an assistant go that has had nothing to do for a while.
            app.tab().worker = None;
            app.visual.stage += 1;
            app.load(true)
        }
        29 => seen(app, "live-crew-later", !app.current().loading && rows == 3),
        _ => Task::none(),
    }
}

/// The same chat, seen from a window on another computer.
fn far(app: &mut App, stage: usize) -> Task<Msg> {
    let turn = app.current().docs.last().and_then(|d| d.attempt.as_ref());
    let rows = turn.map_or(0, |a| a.agents.len());
    let runs = app.current().runs_there();
    match stage {
        30 => {
            app.visual.stage += 1;
            app.far_real(&home().join("proje"), "terminal")
        }
        31 if rows == 3 => {
            let asked = quote("Kargo testini de yaz.");
            let lines = [
                claude(0, true, "", &asked),
                says(0, "tool_use", "Testi ayrı bir alt ajana yazdırıyorum."),
            ];
            agent(
                "a4",
                "Kargo testini yaz",
                &[claude(0, true, "", &quote("Yaz"))],
            );
            write(app, CLAUDE, &lines)
        }
        32 => seen(app, "live-far", runs && rows == 2),
        33 => {
            let end = [says(0, "end_turn", "Test yazıldı.")];
            for id in ["a1", "a4"] {
                add(
                    &CLAUDE.replace(".jsonl", &format!("/subagents/agent-{id}.jsonl")),
                    &end,
                )
            }
            write(
                app,
                CLAUDE,
                &[says(0, "end_turn", "Test yazıldı ve geçti.")],
            )
        }
        34 => {
            // Nothing more went out in the chat here, and no assistant was started for it.
            let still = |t: &Tab| sent_once(t) && t.worker.is_none();
            let still = terminal(app).is_some_and(still);
            let over = !runs && !app.current().crew_works();
            seen(app, "live-far-after", over && still)
        }
        _ => Task::none(),
    }
}

pub(super) fn run(app: &mut App) -> Task<Msg> {
    let last = app.current().docs.last().map_or("", |d| d.raw.as_str());
    let steps = {
        let a = app.current().docs.last().and_then(|d| d.attempt.as_ref());
        let done = |s: &&crate::turn::Step| s.status == "Tamamlandı";
        a.map_or((0, 0), |a| {
            (a.steps.len(), a.steps.iter().filter(done).count())
        })
    };
    let runs_there = app.current().runs_there();
    match app.visual.stage {
        0 => {
            fs::create_dir_all(home().join("proje")).unwrap();
            let asked = quote("Kargo listesi neden yavaş açılıyor?");
            let old = [
                claude(900, true, "", &asked),
                says(
                    840,
                    "end_turn",
                    "Liste her satır için ayrı bağlantı açıyor. Tek sorguya indirince **1,8 saniyeden 90 milisaniyeye** düşer.",
                ),
            ];
            write(app, CLAUDE, &old)
        }
        // Nobody asked for the list: the look every five seconds finds it.
        1 => {
            let there = listed(app, "terminal").is_some();
            seen(app, "live-list", there)
        }
        2 => open(app, "terminal"),
        3 => {
            let there = !app.current().loading && !last.is_empty();
            seen(app, "live-before", there)
        }
        4 => {
            let asked = quote("Tek sorguya indir ve testleri çalıştır.");
            write(app, CLAUDE, &[claude(0, true, "", &asked)])
        }
        5 => seen(app, "live-asked", runs_there && steps.0 == 0),
        6 => {
            let text = "Önce sorgunun kurulduğu yere ve onu kullanan testlere bakıyorum.";
            let lines = [
                says(0, "tool_use", text),
                runs("t1", "pytest -q tests/test_liste.py"),
            ];
            write(app, CLAUDE, &lines)
        }
        7 => seen(app, "live-step", steps == (1, 0)),
        8 => {
            let text = "Testler sorguyu zaten denetliyor. Döngüyü `IN` sorgusuyla değiştirdim, şimdi hepsini çalıştırıyorum.";
            let lines = [
                result("t1", "4 passed in 0.31s"),
                says(0, "tool_use", text),
                runs("t2", "pytest -q"),
            ];
            write(app, CLAUDE, &lines)
        }
        9 => seen(app, "live-more", steps == (2, 1)),
        stage @ 10..=13 => held(app, stage),
        14 => {
            let answered = answers(app);
            let project = quote(&home().join("proje").display().to_string());
            let lines = [
                codex(
                    "session_meta",
                    &format!(r#"{{"id":"kod","cwd":{project},"history_mode":"paginated"}}"#),
                ),
                event(r#"{"type":"task_started"}"#),
                item(
                    r#"{"type":"UserMessage","id":"1","content":[{"type":"text","text":"README’deki kurulum adımlarını denetle."}]}"#,
                ),
            ];
            Task::batch([answered, write(app, CODEX, &lines)])
        }
        15 => {
            let there = listed(app, "kod").is_some();
            seen(app, "live-codex-list", there)
        }
        16 => open(app, "kod"),
        17 => seen(
            app,
            "live-codex-asked",
            runs_there && app.current().docs.len() == 2,
        ),
        18 => {
            let lines = [
                item(
                    r#"{"type":"AgentMessage","id":"2","phase":"commentary","content":[{"type":"Text","text":"Adımları sırayla deniyorum."}]}"#,
                ),
                item(
                    r#"{"type":"CommandExecution","id":"exec-1","command":["/bin/zsh","-lc","make kur"],"aggregated_output":"tamam\n","exit_code":0,"duration":{"secs":3,"nanos":0},"status":"completed"}"#,
                ),
            ];
            write(app, CODEX, &lines)
        }
        19 => seen(app, "live-codex-step", steps == (1, 1)),
        20 => {
            let lines = [
                item(
                    r#"{"type":"AgentMessage","id":"3","phase":"final_answer","content":[{"type":"Text","text":"Kurulum adımları doğru. Yalnızca `make kur` satırındaki klasör adı eskimiş."}]}"#,
                ),
                event(r#"{"type":"task_complete"}"#),
            ];
            write(app, CODEX, &lines)
        }
        21 => {
            let over = !runs_there && last.contains("Kurulum adımları doğru.");
            seen(app, "live-codex-after", over)
        }
        // Its own answer is over, and it looks again at what the terminal writes.
        22 => {
            let rests = |t: &Tab| !t.busy && t.log.is_some() && sent_once(t);
            if !terminal(app).is_some_and(rests) {
                return Task::none();
            }
            open(app, "terminal")
        }
        stage @ 23..=29 => crew(app, stage),
        stage @ 30..=34 => far(app, stage),
        _ => app.update(Msg::Quit),
    }
}
