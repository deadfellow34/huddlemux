//! Pictures of a project that is in no repository itself.
use super::super::{
    Call,
    scenes::{come, dir, git, write},
};
use crate::{
    app::{App, Msg, Page},
    visual::showcase::Scene,
};
use huddlemux_core::connection::Connection;
use iced::Task;
use std::fs;

/// Name, open branch, and how many hours ago somebody worked there.
const ALL: [(&str, &str, i64); 8] = [
    ("magaza-web", "odeme-ekrani", 1),
    ("magaza-api", "main", 30),
    ("ortak-parcalar", "main", 200),
    ("belgeler/kurulum", "main", 26),
    ("belgeler/tasarım notları", "yeni-renkler", 700),
    (".geçici/parçalar/odeme", "main", 3),
    (".geçici/parçalar/kargo", "deneme", 3),
    (".geçici/eski/magaza-web", "main", 9000),
];

fn project(app: &mut App) -> Task<Msg> {
    let all = dir("magaza-hepsi");
    let _ = fs::remove_dir_all(&all);
    for (name, branch, age) in ALL {
        let place = all.join(name);
        write(&place, "src/sepet.ts", "export const sepet = [];\n");
        write(&place, "README.md", format!("# {name}\n"));
        git(&place, 0, &["init", "-q", "-b", branch]);
        git(&place, age, &["add", "-A"]);
        git(&place, age, &["commit", "-q", "-m", "Sepeti ekle"]);
        let log = fs::File::open(place.join(".git/logs/HEAD")).unwrap();
        let at = std::time::SystemTime::now();
        let past = std::time::Duration::from_secs(age as u64 * 3600);
        log.set_modified(at - past).unwrap()
    }
    let web = all.join("magaza-web");
    write(&web, "src/sepet.ts", "export const sepet: Urun[] = [];\n");
    let _ = app.update(Msg::Seen);
    let _ = app.update(Msg::New(Connection::Claude));
    (app.right, app.tasks) = (false, false);
    let t = app.tab();
    t.title = "Mağazanın parçalarını düzenle".into();
    t.chat.cwd = all;
    app.update(Msg::Page(Page::Git))
}
pub(crate) const SCENES: &[Scene] = &[
    Scene {
        name: "show-git-below",
        setup: project,
        ready: |app| app.knows_below(),
    },
    Scene {
        name: "show-git-below-open",
        setup: |app| app.update(Call::Into("magaza-web".into()).into()),
        ready: |app| come(app) && app.repo().is_some_and(|r| r.sheet.is_some()),
    },
    Scene {
        name: "show-git-below-list",
        setup: |app| app.update(Call::Repos.into()),
        ready: |app| app.palette_open() && !app.palette.items.is_empty(),
    },
];
