//! What the page can do with changes besides a commit: throw them away, add
//! them to the last commit, put them aside.
use super::{Call, Pane, come, dir, git, page, planned, quiet, read, rests, shows, with, write};
use crate::{
    app::{App, Msg, Page, Popup},
    git::request::{Ask, Eye, Hub},
    touched::Records,
    visual::showcase::{Scene, scene},
};
use huddlemux_core::git::request::Gh;
use iced::{Task, widget::text_editor::Content};
use std::{fs, path::PathBuf, sync::Arc};

const LIST: &str = "import { kitaplar } from \"./veri\";\n\nexport function ara(soz: string) {\n  return kitaplar.filter((k) => k.ad.includes(soz));\n}\n";

/// A main branch that was sent, another one that has gone on, and open changes.
fn library() -> PathBuf {
    let place = dir("kitaplik");
    let far = dir("uzak/kitaplik.git");
    fs::create_dir_all(&place).unwrap();
    fs::create_dir_all(&far).unwrap();
    git(&far, 0, &["init", "-q", "--bare", "-b", "main"]);
    git(&place, 0, &["init", "-q", "-b", "main"]);
    git(
        &place,
        0,
        &["remote", "add", "origin", far.to_str().unwrap()],
    );
    write(&place, "src/liste.ts", LIST);
    write(&place, "src/veri.ts", "export const kitaplar = [];\n");
    write(&place, "docs/eski-notlar.md", "Eskide kaldı.\n");
    write(&place, "README.md", "# Kitaplık\n");
    git(&place, 90, &["add", "-A"]);
    git(&place, 90, &["commit", "-q", "-m", "İlk sürüm"]);
    git(&place, 0, &["push", "-q", "-u", "origin", "main"]);
    git(&place, 0, &["switch", "-q", "-c", "odunc-verme"]);
    write(
        &place,
        "src/liste.ts",
        LIST.replace("k.ad", "!k.odunc && k.ad"),
    );
    git(
        &place,
        40,
        &["commit", "-q", "-am", "Ödünçteki kitapları gizle"],
    );
    git(&place, 0, &["switch", "-q", "main"]);
    write(
        &place,
        "README.md",
        "# Kitaplık\n\nEvdeki kitapların listesi.\n",
    );
    git(&place, 3, &["commit", "-q", "-am", "Tanıtımı yaz"]);
    write(
        &place,
        "src/liste.ts",
        LIST.replace("soz)", "soz.toLowerCase())"),
    );
    write(
        &place,
        "src/veri.ts",
        "export const kitaplar = [\n  { ad: \"kuyucaklı yusuf\" },\n];\n",
    );
    write(&place, "src/deneme.ts", "console.log(\"deneme\");\n");
    git(&place, 0, &["mv", "docs/eski-notlar.md", "docs/notlar.md"]);
    place
}

const VIEW: &str = r#"{"nameWithOwner":"elif/kitaplik","isFork":false,"parent":null,"isPrivate":false,"defaultBranchRef":{"name":"main"}}"#;
const REQUEST: &str = r#"[{"number":12,"title":"Ödünçteki kitapları aramada gizle","state":"OPEN","isDraft":false,"url":"https://github.com/elif/kitaplik/pull/12","baseRefName":"main","headRepositoryOwner":{"login":"elif"},"statusCheckRollup":[
{"name":"Birim testleri (Windows)","workflowName":"Denetim","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/elif/kitaplik/actions/runs/1/job/3"},
{"name":"Birim testleri (Linux)","workflowName":"Denetim","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/elif/kitaplik/actions/runs/1/job/4"},
{"name":"Yayın paketi","workflowName":"Denetim","status":"IN_PROGRESS","conclusion":"","detailsUrl":"https://github.com/elif/kitaplik/actions/runs/1/job/5"},
{"context":"lisans","state":"SUCCESS","targetUrl":"https://example.org/lisans"}]}]"#;
const WATCH: &str = r#"{"data":{"repository":{"autoMergeAllowed":true,"mergeCommitAllowed":true,"squashMergeAllowed":true,"rebaseMergeAllowed":true,"viewerPermission":"ADMIN","pullRequest":{"number":12,"state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","mergeStateStatus":"BLOCKED","reviewDecision":"CHANGES_REQUESTED","headRefOid":"4f1c2a90be5d7731c2a90be5d7731c2a90be5d77","autoMergeRequest":null,"commits":{"nodes":[{"commit":{"oid":"4f1c2a90be5d7731c2a90be5d7731c2a90be5d77","statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false},"nodes":[
{"__typename":"CheckRun","name":"Birim testleri (Windows)","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/elif/kitaplik/actions/runs/1/job/3","checkSuite":{"workflowRun":{"workflow":{"name":"Denetim"}}}},
{"__typename":"CheckRun","name":"Birim testleri (Linux)","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/elif/kitaplik/actions/runs/1/job/4","checkSuite":{"workflowRun":{"workflow":{"name":"Denetim"}}}}]}}}}]},"reviewThreads":{"nodes":[
{"isResolved":false,"isOutdated":false,"path":"src/liste.ts","line":4,"comments":{"nodes":[{"author":{"login":"mert"},"body":"Ödünçteki kitap aramada hiç mi çıkmasın, yoksa soluk mu görünsün?"}]}},
{"isResolved":false,"isOutdated":false,"path":"README.md","line":3,"comments":{"nodes":[{"author":{"login":"zeynep"},"body":"Bu cümle kılavuzda da var."}]}}]}}}}}"#;
/// A script that answers in the place of GitHub's program.
#[cfg(unix)]
fn pretended(app: &mut App, list: &str) {
    use std::os::unix::fs::PermissionsExt;
    let place = dir("gh");
    fs::create_dir_all(&place).unwrap();
    write(&place, "view", VIEW);
    write(&place, "list", list);
    write(&place, "graphql", WATCH);
    let gh = place.join("gh");
    let script =
        "#!/bin/sh\ncd \"$(dirname \"$0\")\"\ncase $2 in view|list|graphql) cat $2;; esac\n";
    fs::write(&gh, script).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    app.forge.find = Arc::new(move |_| Some(Gh::at(gh.clone())))
}
#[cfg(not(unix))]
fn pretended(_: &mut App, _: &str) {}
/// The branch as GitHub would have it, with one more commit here.
fn hosted() {
    let place = dir("kitaplik");
    git(&place, 0, &["switch", "-q", "odunc-verme"]);
    git(&place, 0, &["stash", "clear"]);
    let url = "git@github.com:elif/kitaplik.git";
    git(&place, 0, &["remote", "set-url", "origin", url]);
    let sent = "refs/remotes/origin/odunc-verme";
    git(&place, 0, &["update-ref", sent, "HEAD"]);
    let more = "# Kitaplık\n\nÖdünç verilenler listede görünmez.\n";
    write(&place, "README.md", more);
    git(&place, 5, &["commit", "-q", "-am", "Ödünç vermeyi anlat"]);
}

/// A file that has changed in three places, and another one.
fn longer() {
    let place = dir("kitaplik");
    let sorted = "\nexport function sirala(liste: Kitap[]) {\n  return [...liste].sort((a, b) => a.ad.localeCompare(b.ad));\n}\n";
    let counted = "\nexport function say(liste: Kitap[]) {\n  const oduncte = liste.filter((k) => k.odunc);\n  return { hepsi: liste.length, oduncte: oduncte.length };\n}\n";
    // Far enough from each other for a block each.
    let rows = |word: &str| {
        format!(
            "\nexport const {word} = [\n  \"roman\",\n  \"öykü\",\n  \"şiir\",\n  \"deneme\",\n];\n"
        )
    };
    let old = [LIST, &rows("turler"), sorted, &rows("raflar"), counted].concat();
    write(&place, "src/liste.ts", &old);
    git(&place, 1, &["commit", "-q", "-am", "Sırala ve say"]);
    let new = old
        .replace("soz)", "soz.toLowerCase())")
        .replace("b.ad)", "b.ad, \"tr\")")
        .replace(
            "oduncte: oduncte.length",
            "oduncte: oduncte.length, bos: !liste.length",
        );
    write(&place, "src/liste.ts", new);
    write(&place, "README.md", "# Kitaplık\n\nEvdeki kitaplar.\n");
}

pub const SCENES: &[Scene] = &[
    Scene {
        name: "show-git-file-menu",
        setup: |app| {
            let _ = app.update(Msg::Page(Page::Chat));
            app.records = Records::at(&dir("kayit-git"));
            let task = page(app, library());
            app.tab().title = "Aramayı düzelt".into();
            task.chain(Task::done(Call::Aim("src/liste.ts".into()).into()))
        },
        ready: |app| read(app) && app.popup_at.is_some(),
    },
    Scene {
        name: "show-git-throw",
        setup: |app| app.update(Call::Throw(None).into()),
        ready: planned,
    },
    Scene {
        name: "show-git-thrown",
        setup: |app| {
            let _ = app.update(Call::Answer(false).into());
            let one = Call::Throw(Some("src/deneme.ts".into()));
            app.update(one.into())
                .chain(Task::done(Call::Answer(true).into()))
        },
        ready: |app| rests(app) && app.repo().is_some_and(|r| r.last.is_some()),
    },
    scene("show-git-wishes", |app| {
        app.update(Msg::Popup(Some(Popup::Git)))
    }),
    Scene {
        name: "show-git-amend",
        setup: |app| {
            quiet(app);
            app.update(Call::Amend.into())
        },
        ready: |app| come(app) && app.repo().is_some_and(|r| r.amend.is_some()),
    },
    scene("show-git-amend-menu", |app| {
        with(app, |r| {
            r.message = Content::with_text("Tanıtımı yaz\n\nKısa bir açıklama.")
        });
        app.update(Msg::Popup(Some(Popup::Commit)))
    }),
    Scene {
        name: "show-git-aside",
        setup: |app| {
            let _ = app.update(Msg::Popup(None));
            let off = app.update(Call::Amend.into());
            let switch = app.update(Call::Switch("odunc-verme".into(), false).into());
            off.chain(switch)
        },
        ready: planned,
    },
    Scene {
        name: "show-git-away",
        setup: |app| app.update(Call::Answer(true).into()),
        ready: |app| rests(app) && app.repo().is_some_and(|r| r.aside.is_some()),
    },
    Scene {
        name: "show-git-forget",
        setup: |app| {
            with(app, |r| r.pane = Pane::Changes);
            app.update(Call::Forget.into())
        },
        ready: planned,
    },
    Scene {
        name: "show-git-request",
        setup: |app| {
            let _ = app.update(Call::Answer(false).into());
            with(app, |r| r.aside = None);
            hosted();
            pretended(app, "[]");
            app.update(Ask::Look(true).into())
        },
        ready: |app| app.git_asks(),
    },
    Scene {
        name: "show-git-checks",
        setup: |app| {
            let _ = app.update(Ask::Answer(false).into());
            pretended(app, REQUEST);
            let look = app.update(Call::Look.into());
            Task::batch([look, app.update(Ask::Look(false).into())])
        },
        ready: |app| read(app) && app.repo().is_some_and(|r| r.hub.settled()),
    },
    Scene {
        name: "show-git-watch",
        setup: |app| {
            let _ = app.update(Ask::Checks.into());
            app.update(Eye::Show.into())
        },
        ready: |app| app.repo().is_some_and(|r| app.forge.has_seen(&r.hub)),
    },
    Scene {
        name: "show-git-merge",
        setup: |app| app.update(Eye::Merge.into()),
        ready: |app| app.git_asks(),
    },
    Scene {
        name: "show-git-boxes",
        setup: |app| {
            let _ = app.update(Ask::Answer(false).into());
            with(app, |r| {
                r.hub = Hub::default();
                r.last = None;
                r.message = Content::with_text("Aramada büyük küçük harfi ayırma")
            });
            longer();
            app.update(Call::Look.into())
                .chain(Task::done(Call::Open("src/liste.ts".into()).into()))
        },
        ready: |app| shows(app, "src/liste.ts"),
    },
    scene("show-git-blocks", |app| {
        app.update(Call::TickBlock(1).into())
    }),
];
