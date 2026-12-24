//! Pictures of everything behind an answer: of a chat that a terminal of another computer
//! works on, of a sub-agent there, and of a chat of this computer. The far ones are read
//! from made-up logs in HOME by the program that answers over SSH.
use super::{
    desk,
    live::{CLAUDE, add, agent, claude, home, result, runs, says},
    showcase::{Scene, scene},
    stories,
};
use crate::{
    aide::Act,
    app::{App, Msg, Tab},
    preferences::Depth,
    turn::Attempt,
};
use huddlemux_core::json::quote;
use iced::Task;
use std::fs;

const COUNT: &str = "docker compose exec -T db psql -U kargo -d kargo <<'SQL'\nSELECT durum, count(*) AS adet, max(guncellendi) AS son\nFROM gonderiler\nGROUP BY durum\nORDER BY adet DESC;\nSQL";
const ROWS: &str = "  durum     | adet  |         son\n------------+-------+---------------------\n teslim     | 48211 | 2026-12-22 21:40:03\n yolda      |  9120 | 2026-12-23 08:12:44\n bilinmiyor |   312 | 2026-12-23 08:11:09\n(3 rows)";
const EDIT: &str = r#"{"filePath":"src/kargo/sorgu.py","oldString":"a","newString":"b","structuredPatch":[{"oldStart":40,"oldLines":3,"newStart":40,"newLines":4,"lines":["     satir = bul(kod)","-    if satir is None:","-        return \"bilinmiyor\"","+    if satir is None or satir.eski():","+        return yenile(kod)","+    return satir.durum"]}]}"#;

const SCRIPT: &str = "python3 - <<'EOF'\nimport re, pathlib\nfor yol in ['src/kargo/ozet.py', 'src/kargo/liste.py']:\n    metin = pathlib.Path(yol).read_text()\n    pathlib.Path(yol).write_text(metin.replace('satir is None', 'eski(satir)'))\nEOF";
const CHANGED: &str = r#"{"stdout":"3 dosya düzeltildi","stderr":"","bashEditDiff":{"files":[{"filePath":"src/kargo/ozet.py","hunks":[{"oldStart":12,"oldLines":4,"newStart":12,"newLines":4,"lines":["     satir = bul(kod)","-    if satir is None:","+    if eski(satir):","         return \"bilinmiyor\"","     return satir.ozet"]}]},{"filePath":"src/kargo/yas.py","created":true,"hunks":[{"oldStart":1,"oldLines":0,"newStart":1,"newLines":3,"lines":["+def eski(satir):","+    \"\"\"Kayıt yoksa ya da bir günden eskiyse.\"\"\"","+    return satir is None or satir.yas > 86400"]}]}],"moreFiles":0,"changedFiles":["src/kargo/ozet.py","src/kargo/yas.py"]}}"#;

fn depth(app: &mut App, depth: Depth) -> Task<Msg> {
    app.update(depth.set(&app.prefs).into())
}
fn thinks(seconds: i64, text: &str) -> String {
    let block = format!(r#"[{{"type":"thinking","thinking":{}}}]"#, quote(text));
    claude(seconds, false, "tool_use", &block)
}
fn edited(id: &str) -> [String; 2] {
    let call = format!(
        r#"[{{"type":"tool_use","id":"{id}","name":"Edit","input":{{"file_path":"src/kargo/sorgu.py"}}}}]"#
    );
    let done = result(id, "ok").replacen('{', &format!(r#"{{"toolUseResult":{EDIT},"#), 1);
    [claude(0, false, "tool_use", &call), done]
}
fn answer(t: &Tab) -> Option<&Attempt> {
    t.docs.last()?.attempt.as_deref()
}
/// A terminal there works on a chat, with a sub-agent beside it.
fn far(app: &mut App) -> Task<Msg> {
    // These logs are never written beside those of a user.
    assert!(!home().join(".ssh").exists(), "only in a HOME for tests");
    let _ = app.update(Msg::Escape);
    app.toast = None;
    desk::home(app);
    let _ = depth(app, Depth::Full);
    fs::create_dir_all(home().join("proje")).unwrap();
    let asked = |text: &str| claude(90, true, "", &quote(text));
    let [edit, done] = edited("t2");
    let lines = [
        asked("312 gönderi neden “bilinmiyor” görünüyor? Nedenini bul ve düzelt."),
        thinks(
            80,
            "Önce veritabanında kaç kaydın bu durumda olduğuna bakmalıyım. Son güncelleme yakınsa sorun yazmada değil, okumada.",
        ),
        runs("t1", COUNT),
        result("t1", ROWS),
        says(
            40,
            "tool_use",
            "Kayıtlar güncel, durum okunurken kayboluyor. Sorguyu düzeltiyorum.",
        ),
        edit,
        done,
        runs(
            "t3",
            "DATABASE_URL=postgres://kargo@localhost/kargo pytest -q tests/test_sorgu.py tests/test_durum.py --maxfail=1",
        ),
    ];
    add(CLAUDE, &lines);
    agent(
        "a1",
        "Eski kayıtları tara",
        &[
            asked("Durumu “bilinmiyor” olan kayıtları say ve ortak yanlarını yaz."),
            thinks(70, "Hangi taşıyıcıdan geldiklerini saymak yeterli."),
            runs("a1", "rg -n \"bilinmiyor\" src tests | head -20"),
            result(
                "a1",
                "src/kargo/sorgu.py:42:        return \"bilinmiyor\"\ntests/test_durum.py:18:    assert durum(\"TR1\") == \"bilinmiyor\"",
            ),
            says(
                20,
                "tool_use",
                "Tek bir yerden dönüyor. Taşıyıcılara bakıyorum.",
            ),
            runs(
                "a2",
                "python -m kargo.rapor --durum bilinmiyor --grupla tasiyici",
            ),
            result("a2", "hizli-kargo 298\nyurt-ici     14"),
        ],
    );
    let opened = app.far_real(&home().join("proje"), "terminal");
    app.left = app.width >= 990.;
    opened
}
fn sheet(app: &mut App) -> Task<Msg> {
    let turn = answer(app.current()).unwrap();
    let (id, first) = (turn.id, turn.agents[0].number);
    app.update(Act::Open(id, first).into())
}

pub(super) const SCENES: &[Scene] = &[
    scene("show-full", |app| {
        let _ = app.update(Msg::Escape);
        app.toast = None;
        desk::home(app);
        app.left = app.width >= 990.;
        let _ = depth(app, Depth::Full);
        stories::ended(app)
    }),
    scene("show-full-top", |app| {
        let last = app.current().docs.len() - 1;
        app.tab().show(last)
    }),
    Scene {
        name: "show-far-steps",
        setup: far,
        ready: |app| {
            let t = app.current();
            let told = answer(t).is_some_and(|a| a.steps.len() == 3 && !a.agents.is_empty());
            told && t.runs_there()
        },
    },
    scene("show-far-steps-top", |app| {
        let last = app.current().docs.len() - 1;
        app.tab().show(last)
    }),
    Scene {
        name: "show-far-aide-full",
        setup: sheet,
        ready: |app| {
            let sheet = app.current().aides.open.as_ref();
            sheet.is_some_and(|s| s.docs.len() == 2)
        },
    },
    scene("show-far-aide-steps", |app| depth(app, Depth::Medium)),
    scene("show-far-steps-medium", |app| {
        let _ = app.update(Act::Leave.into());
        app.update(Msg::Latest)
    }),
    // The terminal is done, and then all of it is to be seen again.
    Scene {
        name: "show-far-steps-again",
        setup: |app| {
            let end = [
                result("t3", "31 passed in 4.02s"),
                says(
                    0,
                    "end_turn",
                    "Durum artık eski kayıttan okunmuyor. 312 gönderi bir sonraki sorguda yenilenecek.",
                ),
            ];
            add(CLAUDE, &end);
            depth(app, Depth::Full)
        },
        ready: |app| {
            let t = app.current();
            !t.runs_there() && !t.loading && t.docs.last().is_some_and(|d| d.raw.contains("312"))
        },
    },
    // A command that changes files, and a message that was sent while it worked.
    Scene {
        name: "show-far-steps-code",
        setup: |app| {
            let done = result("t4", "3 dosya düzeltildi").replacen(
                '{',
                &format!(r#"{{"toolUseResult":{CHANGED},"#),
                1,
            );
            // It is a record like that of a question, only of another kind.
            let words = "Testleri de çalıştır, sonra bana kısaca yaz.";
            let prompt = format!(
                r#""type":"attachment","attachment":{{"type":"queued_command","prompt":{},"commandMode":"prompt","origin":{{"kind":"human"}}}}"#,
                quote(words)
            );
            let along = claude(10, true, "", "null").replacen(r#""type":"user""#, &prompt, 1);
            let lines = [
                claude(
                    30,
                    true,
                    "",
                    &quote("Aynı düzeltmeyi diğer sorgulara da uygula."),
                ),
                says(
                    20,
                    "tool_use",
                    "Üç yerde aynı kalıp var, hepsini birlikte düzeltiyorum.",
                ),
                runs("t4", SCRIPT),
                done,
                along,
                runs("t5", "pytest -q tests/test_sorgu.py"),
            ];
            add(CLAUDE, &lines);
            depth(app, Depth::Medium)
        },
        ready: |app| {
            let t = app.current();
            t.runs_there() && answer(t).is_some_and(|a| a.steps.iter().any(|s| s.id == "t5"))
        },
    },
    scene("show-far-steps-code-top", |app| {
        let docs = &app.current().docs;
        let asked = docs
            .iter()
            .rposition(|d| d.raw.starts_with("Aynı düzeltmeyi"));
        app.tab().show(asked.unwrap())
    }),
];
