//! Pictures of the page with what the assistants find: full, empty, and for a chat on
//! another computer.
use super::{
    desk,
    showcase::{Scene, scene},
};
use crate::app::{App, Msg, SettingsTab};
use huddlemux_core::{
    doctor::tools::{Kind, Origin, Row, Tools},
    model::Provider,
};
use iced::Task;
use std::path::PathBuf;

fn row(kind: Kind, origin: Origin, name: &str, about: &str, path: PathBuf) -> Row {
    Row {
        kind,
        name: name.into(),
        about: about.into(),
        origin,
        path,
        off: false,
        trouble: None,
    }
}
fn home(path: &str) -> PathBuf {
    crate::platform::home().unwrap_or_default().join(path)
}
fn claude(dir: PathBuf) -> Tools {
    use Kind::*;
    use Origin::*;
    let own = |path: &str| dir.join(path);
    let local = || own(".claude/settings.local.json");
    let skill = |name: &str, about| {
        row(
            Skills,
            User,
            name,
            about,
            home(&format!(".claude/skills/{name}/SKILL.md")),
        )
    };
    let mut rows = vec![
        row(
            Instructions,
            User,
            "CLAUDE.md",
            "",
            home(".claude/CLAUDE.md"),
        ),
        row(Instructions, Project, "CLAUDE.md", "", own("CLAUDE.md")),
        skill(
            "belge-hazirla",
            "Toplantı notundan karar ve görev listesi çıkarır, eksikleri sorar",
        ),
        skill("ceviri", "Arayüz metinlerini İngilizceden Türkçeye çevirir"),
        skill(
            "erisilebilirlik",
            "Bir sayfanın klavye ve ekran okuyucu ile kullanımını denetler",
        ),
        skill(
            "surum-notu",
            "İki etiket arasındaki commit’lerden sürüm notu yazar",
        ),
        skill("tablo", "CSV dosyasından özet tablo ve grafik üretir"),
        skill("veri-temizle", "Yinelenen ve bozuk satırları bulur"),
        row(
            Agents,
            Project,
            "kod-inceleyen",
            "Değişiklikleri hata ve güvenlik için inceler",
            own(".claude/agents/kod-inceleyen.md"),
        ),
        row(
            Commands,
            Project,
            "/surum:hazirla",
            "",
            own(".claude/commands/surum/hazirla.md"),
        ),
        row(
            Servers,
            User,
            "takvim",
            "Adres · mcp.example.com",
            home(".claude.json"),
        ),
        row(
            Servers,
            Project,
            "veritabani",
            "Program · uvx",
            own(".mcp.json"),
        ),
        row(
            Servers,
            Project,
            "tarayici",
            "Program · npx",
            own(".mcp.json"),
        ),
        row(Rules, Project, "Bash(npm run test:*)", "", local()),
        row(Rules, Project, "Bash(git push origin main)", "", local()),
        row(
            Rules,
            Project,
            "Bash(curl …)",
            "Gizli olabilecek bir değer içeriyor, tamamı dosyada.",
            local(),
        ),
    ];
    rows[12].off = true;
    Tools {
        of: Provider::Claude,
        rows,
        cut: false,
    }
}
fn codex(dir: PathBuf) -> Tools {
    use Kind::*;
    use Origin::*;
    let mut bad = row(
        Servers,
        Project,
        "config.toml",
        "",
        dir.join(".codex/config.toml"),
    );
    bad.trouble = Some("TOML olarak okunamadı.");
    let rows = vec![
        row(
            Instructions,
            User,
            "AGENTS.md",
            "",
            home(".codex/AGENTS.md"),
        ),
        row(
            Servers,
            User,
            "takvim",
            "Adres · mcp.example.com",
            home(".codex/config.toml"),
        ),
        bad,
        row(
            Rules,
            User,
            "cargo test",
            "",
            home(".codex/rules/default.rules"),
        ),
        row(
            Rules,
            User,
            "git push|pull origin",
            "",
            home(".codex/rules/default.rules"),
        ),
    ];
    Tools {
        of: Provider::Codex,
        rows,
        cut: false,
    }
}
fn show(app: &mut App, all: fn(PathBuf) -> Vec<Tools>) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    app.toast = None;
    let _ = app.update(Msg::Preferences(SettingsTab::Tools));
    let project = app.current().chat.cwd.clone();
    let told = app.tools.told(Some(project.clone()), all(project));
    app.update(told)
}

pub(super) const SCENES: &[Scene] = &[
    scene("show-tools", |app| {
        desk::home(app);
        show(app, |dir| vec![claude(dir.clone()), codex(dir)])
    }),
    scene("show-tools-end", |_| {
        iced::widget::operation::snap_to_end(crate::preferences::PREFERENCES)
    }),
    scene("show-tools-none", |app| {
        show(app, |_| {
            let none = |of| Tools {
                of,
                rows: Vec::new(),
                cut: false,
            };
            vec![none(Provider::Claude), none(Provider::Codex)]
        })
    }),
];
