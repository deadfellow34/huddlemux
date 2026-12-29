//! Pictures of the page in its states, over a real repository. Never compiled
//! into the shipped app.
mod crowd;
mod notes;
mod wishes;
use super::{
    Call, Pane, Side,
    run::{Last, Run, What},
    save::BRANCH,
    scribe::{Pen, Work},
    solve::Act,
};
use crate::{
    app::{App, Msg, Page, Popup},
    palette::{Level, Move},
    visual::showcase::{Scene, scene},
};
use huddlemux_core::{
    connection::Connection,
    git::{
        message::{self, Request, Suggestion},
        tear::Keep,
        write::{Done, Failure, Phase, Source, Step},
    },
    time,
};
use iced::{
    Task,
    widget::{operation, text_editor::Content},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const FORM: &str = "import { tutar } from \"../sepet\";\n\nexport interface Kart {\n  no: string;\n  ay: number;\n  yil: number;\n}\n\nexport function denetle(kart: Kart): string[] {\n  const hatalar = [];\n  if (kart.no.length < 16) hatalar.push(\"Kart numarası eksik\");\n  if (kart.ay > 12) hatalar.push(\"Ay geçersiz\");\n  return hatalar;\n}\n\nexport function ozet(): string {\n  return `Toplam ${tutar()} TL`;\n}\n\nexport async function gonder(kart: Kart) {\n  const yanit = await fetch(\"/api/odeme\", {\n    method: \"POST\",\n    body: JSON.stringify(kart),\n  });\n  return yanit.json();\n}\n";
const STYLE: &str =
    ".form {\n  display: grid;\n  gap: 12px;\n}\n\n.form .hata {\n  color: #c0392b;\n}\n";
const TEST: &str = "import { denetle } from \"../src/odeme/form\";\n\ntest(\"boş kart geçmez\", () => {\n  expect(denetle({ no: \"\", ay: 1, yil: 27 })).toHaveLength(1);\n});\n";
const GUIDE: &str = "# Kurulum\n\n1. `npm install`\n2. `npm run gelistir`\n3. Tarayıcıda 5173 numaralı kapıyı aç.\n";

pub(crate) fn dir(name: &str) -> PathBuf {
    PathBuf::from(huddlemux_core::model::home().unwrap())
        .join("projeler")
        .join(name)
}
pub(crate) fn write(dir: &Path, name: &str, text: impl AsRef<[u8]>) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap()
}
/// `age` is that of a commit, in hours.
pub(crate) fn git(dir: &Path, age: i64, args: &[&str]) {
    let at = format!("{} +0300", time::now() - age * 3600);
    let done = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Deniz", "-c", "user.email=test@example.org"])
        .args(["-c", "commit.gpgsign=false"])
        .env("GIT_AUTHOR_DATE", &at)
        .env("GIT_COMMITTER_DATE", &at)
        .args(args)
        .output()
        .unwrap();
    let words = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{args:?}\n{words}");
}

/// A branch with two commits that were not sent, and changes of every kind.
fn shop() -> PathBuf {
    let shop = dir("magaza");
    let far = dir("uzak/magaza.git");
    fs::create_dir_all(&shop).unwrap();
    fs::create_dir_all(&far).unwrap();
    git(&far, 0, &["init", "-q", "--bare", "-b", "main"]);
    git(&shop, 0, &["init", "-q", "-b", "main"]);
    git(
        &shop,
        0,
        &["remote", "add", "origin", far.to_str().unwrap()],
    );
    write(&shop, "README.md", "# Mağaza\n\nKüçük bir mağaza sitesi.\n");
    write(&shop, "docs/kurulum.md", GUIDE);
    write(&shop, "src/eski/sepet.ts", "export const sepet = [];\n");
    write(&shop, "src/sepet.ts", "export const tutar = () => 0;\n");
    write(&shop, "public/logo.png", [0u8, 1, 2, 3]);
    let commit = |age: i64, words: &str| {
        git(&shop, age, &["add", "-A"]);
        git(&shop, age, &["commit", "-q", "--allow-empty", "-m", words]);
    };
    commit(24 * 41, "İlk sürüm");
    for (age, words) in [
        (
            24 * 33,
            "Sepete ürün eklemeyi hızlandır, çünkü her basışta bütün liste sunucudan yeniden okunuyordu ve düğme donuyordu",
        ),
        (24 * 20, "Arama kutusuna gecikme ekle"),
        (24 * 9, "Ürün resimlerini küçült"),
        (24 * 6, "Bağımlılıkları güncelle"),
    ] {
        commit(age, words)
    }
    git(&shop, 0, &["branch", "kargo-takibi"]);
    git(&shop, 0, &["checkout", "-q", "-b", "odeme-ekrani"]);
    write(&shop, "src/odeme/form.ts", FORM);
    commit(24 * 3, "Ödeme formunun iskeletini kur");
    write(&shop, "src/odeme/form.css", STYLE);
    commit(30, "Forma stil ver");
    git(
        &shop,
        0,
        &["push", "-q", "-u", "origin", "main", "odeme-ekrani"],
    );
    git(&shop, 0, &["push", "-q", "origin", "main:tema-denemesi"]);
    write(&shop, "tests/odeme.test.ts", TEST);
    commit(5, "Boş kart için test ekle");
    write(
        &shop,
        "src/odeme/form.ts",
        FORM.replace("\"Ay geçersiz\"", "\"Son kullanma ayı geçersiz\""),
    );
    git(
        &shop,
        2,
        &[
            "commit",
            "-q",
            "-am",
            "Hata metnini düzelt",
            "-m",
            "“Ay geçersiz” hangi alanın yanlış olduğunu söylemiyordu.\nMetin artık alanın adını taşıyor.",
        ],
    );
    changes(&shop);
    shop
}
fn changes(shop: &Path) {
    let form = FORM
        .replace("\"Ay geçersiz\"", "\"Son kullanma ayı geçersiz\"")
        .replace("  yil: number;\n", "  yil: number;\n  taksit: number;\n")
        .replace("  if (kart.no.length < 16) hatalar.push(\"Kart numarası eksik\");\n", "  const no = kart.no.replaceAll(\" \", \"\");\n  if (no.length !== 16) hatalar.push(\"Kart numarası 16 haneli olmalı\");\n")
        .replace("    body: JSON.stringify(kart),\n", "    headers: { \"Content-Type\": \"application/json\" },\n    body: JSON.stringify({ ...kart, no: kart.no.replaceAll(\" \", \"\") }),\n");
    write(shop, "src/odeme/form.ts", form);
    // Something of every kind for the check.
    let style = STYLE.replace("gap: 12px;", "gap: 16px;  ");
    write(shop, "src/odeme/form.css", style);
    write(
        shop,
        "src/odeme/taksit.ts",
        "export const TAKSITLER = [1, 3, 6, 9, 12];\n\nexport function aylik(tutar: number, taksit: number): number {\n  debugger;\n  return Math.ceil((tutar / taksit) * 100) / 100;\n}\n",
    );
    write(
        shop,
        "tests/odeme.test.ts",
        TEST.replace(
            "toHaveLength(1)",
            "toContain(\"Kart numarası 16 haneli olmalı\")",
        )
        .replace(
            "\n\ntest(",
            "\n\nconst password = \"deneme-parola\";\n\ntest(",
        ),
    );
    write(shop, "public/logo.png", [0u8, 9, 8, 7, 6]);
    fs::remove_file(shop.join("src/eski/sepet.ts")).unwrap();
    git(shop, 0, &["mv", "docs/kurulum.md", "docs/baslangic.md"]);
}

fn page(app: &mut App, dir: PathBuf) -> Task<Msg> {
    let _ = app.update(Msg::Seen);
    let _ = app.update(Msg::New(Connection::Claude));
    app.right = false;
    app.tasks = false;
    let t = app.tab();
    t.title = "Ödeme ekranını düzelt".into();
    t.chat.cwd = dir;
    app.update(Msg::Page(Page::Git))
}
pub(crate) fn come(app: &App) -> bool {
    app.repo().is_some_and(|r| !r.looking && r.run.is_none())
}
/// The lines of the open file or commit were read.
pub(crate) fn read(app: &App) -> bool {
    come(app) && app.repo().is_some_and(|r| r.sheet.is_some())
}
/// The page has come to rest. In a narrow window no file opens by itself.
fn rests(app: &App) -> bool {
    let listed = app.repo().is_some_and(|r| r.status.is_some());
    read(app) || !app.git_wide() && come(app) && listed
}
fn with(app: &mut App, set: impl FnOnce(&mut super::Repo)) {
    let dir = app.git_folder().unwrap();
    set(app.repos.get_mut(&dir).unwrap())
}
fn quiet(app: &mut App) {
    let _ = app.update(Msg::Popup(None));
    with(app, |r| {
        r.run = None;
        r.last = None;
        r.plan = None;
        r.branch = None;
        r.send = false;
        r.desk = Default::default()
    })
}
/// What an assistant could answer about these changes.
fn letter(request: &Request, _: &Arc<AtomicBool>) -> Result<Suggestion, message::Failure> {
    let status = huddlemux_core::git::status::status(&request.dir)?;
    Ok(Suggestion {
        subject: "Kart numarasını boşluksuz denetle".into(),
        body: "Numara dörtlü gruplar halinde yazılınca form geçerli bir kartı da geri çeviriyordu.\nTaksit sayısı da artık kartla birlikte gidiyor.".into(),
        note: "Gizli veri olabilecek 1 satır gönderilmedi.".into(),
        stamp: message::stamp(&status, &request.paths),
    })
}
fn unable(_: &Request, _: &Arc<AtomicBool>) -> Result<Suggestion, message::Failure> {
    Err(message::Failure {
        words:
            "Claude aboneliği doğrulanamadı. Terminalde claude aç ve /login yaz, sonra tekrar dene."
                .into(),
        assistant: true,
    })
}
/// Asks for a message with this text in the field.
fn ask(app: &mut App, typed: &str) -> Task<Msg> {
    quiet(app);
    with(app, |r| r.message = Content::with_text(typed));
    app.update(Call::Pen(Pen::Write).into())
}
fn told(app: &App) -> bool {
    let desk = app.repo().map(|r| &r.desk);
    come(app) && desk.is_some_and(|d| d.draft.is_some() || d.failure.is_some())
}

/// A file with two conflicts.
const TORN: &str = "src/odeme/form.ts";
/// Merges a branch that has changed the same lines, a picture, and a file that
/// is not there any more.
fn merge(shop: &Path) {
    git(shop, 0, &["checkout", "-q", "-b", "taksit", "HEAD~1"]);
    let form = FORM
        .replace("\"Ay geçersiz\"", "\"Son kullanma ayı geçersiz\"")
        .replace("  if (kart.no.length < 16) hatalar.push(\"Kart numarası eksik\");\n", "  if (kart.no.length < 16) {\n    hatalar.push(\"Kart numarası en az 16 haneli olmalı\");\n  }\n")
        .replace("    body: JSON.stringify(kart),\n", "    body: JSON.stringify({ kart, taksit: 1 }),\n");
    write(shop, TORN, form);
    write(shop, "src/odeme/form.css", STYLE.replace("12px", "20px"));
    write(
        shop,
        "src/eski/sepet.ts",
        "export const sepet: Urun[] = [];\n",
    );
    write(shop, "public/logo.png", [0u8, 5, 5, 5]);
    git(shop, 0, &["commit", "-q", "-am", "Aralığı artır"]);
    let merged = Command::new("git")
        .current_dir(shop)
        .args(["-c", "user.name=Deniz", "-c", "user.email=test@example.org"])
        .args(["merge", "-q", "odeme-ekrani"])
        .output();
    assert!(!merged.unwrap().status.success(), "there is no conflict")
}
/// Somebody else adds commits to a branch, which is not opened here for that.
fn others(shop: &Path, branch: &str, commits: &[(i64, &str, &str)]) {
    let away = dir("magaza-baska");
    let place = away.to_str().unwrap();
    git(
        shop,
        0,
        &["worktree", "add", "-q", "--detach", place, branch],
    );
    for (age, file, words) in commits {
        write(&away, file, format!("// {words}\n"));
        git(&away, *age, &["add", "-A"]);
        git(&away, *age, &["commit", "-q", "-m", words]);
    }
    git(&away, 0, &["update-ref", branch, "HEAD"]);
    git(shop, 0, &["worktree", "remove", "--force", place]);
}
const MAIN: &str = "refs/heads/main";
const SENT: &str = "refs/remotes/origin/odeme-ekrani";
/// What the others did is gone again.
fn alone(shop: &Path) {
    git(shop, 0, &["update-ref", MAIN, "main~2"]);
    git(shop, 0, &["update-ref", SENT, "origin/odeme-ekrani~1"]);
}
/// The question before a merge stands there.
fn planned(app: &App) -> bool {
    app.repo().is_some_and(|r| r.plan.is_some())
}
/// This file was read, and nothing is being chosen in it.
fn shows(app: &App, path: &str) -> bool {
    let open = |r: &super::Repo| r.side == Side::File(path.into());
    read(app) && app.repo().is_some_and(open)
}
fn left(app: &App) -> usize {
    app.repo().map_or(0, |r| r.places().len())
}
fn choose(app: &mut App, place: usize, keep: Keep) -> Task<Msg> {
    let line = app.repo().unwrap().places()[place];
    app.update(Act::Choose(line, keep).into())
}

/// The files of the branch are there, and the first one is open where it fits.
fn brings(repo: &super::Repo) -> bool {
    !repo.brought.files().is_empty()
}
/// The other computer has no request left.
pub(crate) fn answered(app: &App) -> bool {
    app.current().ssh.as_ref().is_some_and(|s| !s.working)
}

fn read_far(app: &App) -> bool {
    app.current().far.sheet.is_some()
}

pub use wishes::SCENES as MORE;

pub const SCENES: &[Scene] = &[
    Scene {
        name: "show-git-page",
        setup: |app| page(app, shop()),
        ready: come,
    },
    Scene {
        name: "show-git-file",
        setup: |app| app.update(Call::Open("src/odeme/form.ts".into()).into()),
        ready: read,
    },
    // Notes on lines: one that stands there, and one that is being written.
    scene("show-git-note", notes::write),
    scene("show-git-notes", |app| {
        use crate::along::Act;
        let _ = app.update(Act::Done.into());
        app.update(Act::Go.into())
    }),
    scene("show-git-notes-all", |app| {
        app.update(crate::along::Act::List(true).into())
    }),
    scene("show-git-menu", |app| {
        let _ = app.update(crate::along::Act::Clear.into());
        app.toast = None;
        let page = app.update(Msg::Page(Page::Git));
        Task::batch([page, app.update(Msg::Popup(Some(Popup::Git)))])
    }),
    scene("show-git-review", |app| {
        app.update(Msg::Popup(Some(Popup::Review)))
    }),
    Scene {
        name: "show-git-check",
        setup: |app| {
            let _ = app.update(Msg::Popup(None));
            app.update(Call::Check.into())
        },
        ready: |app| app.repo().is_some_and(|r| r.check.is_some()),
    },
    Scene {
        name: "show-git-found",
        setup: |app| app.update(Call::Find("src/odeme/taksit.ts".into(), 4).into()),
        ready: read,
    },
    // A review has found something: how much, and a finding under its line.
    Scene {
        name: "show-git-finds",
        setup: notes::found,
        ready: |app| !app.finds().is_empty(),
    },
    Scene {
        name: "show-git-find",
        setup: |app| app.update(crate::along::Act::ToFind(None).into()),
        ready: read,
    },
    scene("show-git-message", |app| {
        app.finds.clear();
        // Not back to the check.
        with(app, |r| r.trail = None);
        let close = app.update(Call::Close.into());
        with(app, |r| {
            r.message = Content::with_text(
                "Kart numarasını boşluksuz denetle\n\nKullanıcılar numarayı dörtlü gruplar halinde yazıyor.",
            );
            r.left_out.insert("public/logo.png".into());
            r.branch = Some("kart denetimi".into())
        });
        Task::batch([close, operation::focus(BRANCH)])
    }),
    scene("show-git-choices", |app| {
        with(app, |r| r.send = true);
        app.update(Msg::Popup(Some(Popup::Commit)))
    }),
    scene("show-git-writing", |app| {
        quiet(app);
        with(app, |r| {
            r.message = Content::new();
            let mut work = Work::new(Connection::Claude, Vec::new(), mpsc::channel().1);
            work.since = Instant::now() - Duration::from_secs(72);
            r.desk.work = Some(work)
        });
        Task::none()
    }),
    scene("show-git-stopping", |app| {
        app.update(Call::Pen(Pen::Stop).into())
    }),
    Scene {
        name: "show-git-written",
        setup: |app| {
            app.scribe.write = Arc::new(letter);
            ask(app, "")
        },
        ready: told,
    },
    Scene {
        name: "show-git-offer",
        setup: |app| ask(app, "Kart formunu düzelt"),
        ready: told,
    },
    scene("show-git-taken", |app| {
        let _ = app.update(Call::Pen(Pen::Take).into());
        // The message is about one file more than the commit now.
        app.update(Call::Tick("public/logo.png".into()).into())
    }),
    Scene {
        name: "show-git-unwritten",
        setup: |app| {
            app.scribe.write = Arc::new(unable);
            ask(app, "Kart formunu düzelt")
        },
        ready: told,
    },
    Scene {
        name: "show-git-again",
        setup: |app| {
            // The second try fails, and the offer of the first one stays.
            let first = AtomicBool::new(true);
            app.scribe.write = Arc::new(move |request, cancel| {
                let answer = if first.swap(false, Ordering::Relaxed) {
                    letter
                } else {
                    unable
                };
                answer(request, cancel)
            });
            let again = Task::done(Call::Pen(Pen::Write).into());
            ask(app, "Kart formunu düzelt").chain(again)
        },
        ready: |app| told(app) && app.repo().is_some_and(|r| r.desk.failure.is_some()),
    },
    scene("show-git-held", |app| {
        with(app, |r| {
            r.desk.failure = None;
            r.run = Some(Run::new(What::Commit, false, mpsc::channel().1))
        });
        Task::none()
    }),
    scene("show-git-run", |app| {
        quiet(app);
        with(app, |r| {
            let mut run = Run::new(What::Commit, false, mpsc::channel().1);
            run.since = Instant::now() - Duration::from_secs(72);
            run.step = Some(Step {
                phase: Phase::Hook("pre-commit".into()),
                line: "tests/odeme.test.ts: 14 test geçti, 3 test bekliyor".into(),
            });
            r.run = Some(run)
        });
        Task::none()
    }),
    scene("show-git-failure", |app| {
        quiet(app);
        with(app, |r| {
            let failure = Failure {
                message: "pre-commit hook’u işlemi durdurdu.".into(),
                output: "> magaza@1.4.0 denetle\n> eslint src tests\n\nsrc/odeme/taksit.ts\n  4:3  error  Unexpected 'debugger' statement  no-debugger\n\n1 sorun (1 hata, 0 uyarı)\n".into(),
            };
            r.last = Some(Last::new(What::Commit, Err(failure)));
            r.turn(Side::Output);
        });
        Task::none()
    }),
    Scene {
        name: "show-git-push",
        setup: |app| {
            quiet(app);
            app.update(Call::Send.into())
        },
        ready: |app| app.git_asks(),
    },
    Scene {
        name: "show-git-past",
        setup: |app| {
            quiet(app);
            app.update(Call::Pane(Pane::Past).into())
        },
        ready: |app| app.repo().is_some_and(|r| !r.past.is_empty()),
    },
    scene("show-git-past-filter", |app| {
        app.update(Call::Seek(super::Seek::Fields).into())
    }),
    Scene {
        name: "show-git-commit",
        setup: |app| {
            let id = app.repo().unwrap().past[0].id.clone();
            app.update(Call::Commit(id).into())
        },
        ready: read,
    },
    scene("show-git-branches", |app| {
        app.update(Move::Open(Level::Branches, String::new()).into())
    }),
    scene("show-git-new-branch", |app| {
        app.update(Move::Typed("kargo takibi 2".into()).into())
    }),
    scene("show-git-other-branch", |app| {
        app.update(Call::Merge.into())
    }),
    Scene {
        name: "show-git-select",
        setup: |app| {
            quiet(app);
            app.update(Msg::Work("/review codex --select --all".into()))
        },
        ready: |app| {
            let r = app.repo().unwrap();
            app.current().git.selection.is_some() || r.last.is_some()
        },
    },
    scene("show-git-selected", |app| {
        use crate::along::{Act, typed};
        let _ = app.update(Act::Pick(1..2).into());
        let _ = app.update(Act::Pick(4..5).into());
        let _ = app.update(typed("Boşluk dışındaki karakterler ne olacak?"));
        app.update(Act::Done.into())
    }),
    // The line over it has no question yet.
    scene("show-git-select-over", |app| {
        app.update(crate::along::Act::Pick(3..4).into())
    }),
    Scene {
        name: "show-git-clean",
        setup: |app| {
            let shop = dir("magaza");
            git(&shop, 0, &["add", "-A"]);
            git(
                &shop,
                0,
                &["commit", "-q", "-m", "Kart numarasını boşluksuz denetle"],
            );
            app.update(Call::Pane(Pane::Changes).into())
        },
        ready: |app| come(app) && app.repo().is_some_and(|r| r.changes().is_empty()),
    },
    Scene {
        name: "show-git-sent",
        setup: |app| {
            with(app, |r| {
                let words = "3 commit origin/odeme-ekrani dalına gönderildi.";
                let done = Done::new(words, "");
                let mut last = Last::new(What::Push, Ok(done));
                last.page = Some("https://example.org/magaza/compare/odeme-ekrani".into());
                r.last = Some(last)
            });
            Task::none()
        },
        ready: come,
    },
    Scene {
        name: "show-git-whole",
        setup: |app| {
            quiet(app);
            app.update(Call::Pane(Pane::Whole).into())
        },
        ready: |app| app.repo().is_some_and(brings),
    },
    Scene {
        name: "show-git-whole-file",
        setup: |app| app.update(Call::Part("src/odeme/form.ts".into()).into()),
        ready: |app| app.repo().is_some_and(brings),
    },
    Scene {
        name: "show-git-whole-review",
        setup: |app| app.update(Msg::Popup(Some(Popup::Review))),
        ready: |app| app.popup.is_some(),
    },
    Scene {
        name: "show-git-whole-check",
        setup: |app| {
            let _ = app.update(Msg::Popup(None));
            app.update(Call::CheckWhole.into())
        },
        ready: |app| app.repo().is_some_and(|r| r.findings().is_some()),
    },
    Scene {
        name: "show-git-land",
        setup: |app| {
            quiet(app);
            let _ = app.update(Call::Pane(Pane::Whole).into());
            write(&dir("magaza"), "notlar.md", "Kargo ücretini sor.\n");
            let look = app.update(Call::Look.into());
            look.chain(Task::done(Call::Land.into()))
        },
        ready: planned,
    },
    Scene {
        name: "show-git-landed",
        setup: |app| {
            let _ = app.update(Call::Answer(false).into());
            fs::remove_file(dir("magaza").join("notlar.md")).unwrap();
            with(app, |r| {
                let done = Done::new("5 commit main dalına birleştirildi.", "");
                let mut last = Last::new(What::Land, Ok(done));
                let open = Call::Switch("main".into(), false);
                last.then = Some(("main dalına geç".into(), open.into()));
                r.last = Some(last)
            });
            app.update(Call::Look.into())
        },
        ready: |app| come(app) && app.repo().is_some_and(|r| r.changes().is_empty()),
    },
    Scene {
        name: "show-git-behind",
        setup: |app| {
            quiet(app);
            let commits = [
                (20, "src/arama.ts", "Aramada büyük harfi ayırma"),
                (3, "src/kargo.ts", "Sepette kargo ücretini göster"),
            ];
            others(&dir("magaza"), MAIN, &commits);
            app.update(Call::Look.into())
        },
        ready: |app| {
            let whole = app.repo().and_then(super::Repo::whole);
            come(app) && whole.is_some_and(|w| w.behind == 2)
        },
    },
    Scene {
        name: "show-git-take",
        setup: |app| app.update(Call::Take(Source::Main).into()),
        ready: planned,
    },
    Scene {
        name: "show-git-apart",
        setup: |app| {
            let _ = app.update(Call::Answer(false).into());
            let commits = [(2, "src/odeme/adres.ts", "Fatura adresini ekle")];
            others(&dir("magaza"), SENT, &commits);
            app.update(Call::Look.into())
        },
        ready: |app| {
            let status = app.repo().and_then(|r| r.status.as_ref());
            come(app) && status.is_some_and(|s| s.behind == 1)
        },
    },
    Scene {
        name: "show-git-conflict",
        setup: |app| {
            quiet(app);
            alone(&dir("magaza"));
            with(app, |r| r.leaves_whole());
            merge(&dir("magaza"));
            let look = app.update(Call::Look.into());
            // The page opens the first one by itself, which is a picture.
            look.chain(Task::done(Call::Open(TORN.into()).into()))
        },
        ready: |app| shows(app, TORN),
    },
    Scene {
        name: "show-git-conflict-chosen",
        setup: |app| choose(app, 0, Keep::There),
        ready: |app| shows(app, TORN) && left(app) == 1,
    },
    Scene {
        name: "show-git-conflict-whole",
        setup: |app| choose(app, 0, Keep::Both),
        ready: |app| shows(app, TORN) && left(app) == 0,
    },
    Scene {
        name: "show-git-conflict-gone",
        setup: |app| app.update(Call::Open("src/eski/sepet.ts".into()).into()),
        ready: |app| shows(app, "src/eski/sepet.ts"),
    },
    Scene {
        name: "show-git-conflict-picture",
        setup: |app| app.update(Call::Open("public/logo.png".into()).into()),
        ready: |app| shows(app, "public/logo.png"),
    },
    Scene {
        name: "show-git-conflict-quit",
        setup: |app| app.update(Act::Quit.into()),
        ready: |app| app.git_asks(),
    },
    Scene {
        name: "show-git-conflict-over",
        setup: |app| {
            let _ = app.update(Act::Answer(false).into());
            git(&dir("magaza"), 0, &["add", "-A"]);
            app.update(Call::Look.into())
        },
        ready: |app| rests(app) && app.repo().is_some_and(|r| r.torn() == 0),
    },
    Scene {
        name: "show-git-none",
        setup: |app| {
            let _ = app.update(Msg::Page(Page::Chat));
            fs::create_dir_all(dir("yeni-proje")).unwrap();
            page(app, dir("yeni-proje"))
        },
        ready: come,
    },
    // Commits, but nobody else has them.
    Scene {
        name: "show-git-untied",
        setup: |app| {
            let _ = app.update(Msg::Page(Page::Chat));
            let fresh = dir("yeni-proje");
            write(&fresh, "README.md", "# Yeni proje\n");
            git(&fresh, 0, &["init", "-q", "-b", "main"]);
            git(&fresh, 0, &["add", "-A"]);
            git(&fresh, 0, &["commit", "-q", "-m", "İlk sürüm"]);
            write(
                &fresh,
                "README.md",
                "# Yeni proje\n\nKurulum notları burada.\n",
            );
            page(app, fresh)
        },
        ready: rests,
    },
    scene("show-git-tie", |app| {
        let _ = app.update(Call::Bind.into());
        app.update(Call::Address("https://github.com/deniz/".into()).into())
    }),
    scene("show-git-tie-wrong", |app| {
        let _ = app.update(Call::Address("http://ornek.org/deniz/magaza.git".into()).into());
        app.update(Call::Tie(true).into())
    }),
    scene("show-git-nowhere", |app| {
        let _ = app.update(Msg::Page(Page::Chat));
        page(app, PathBuf::new())
    }),
    Scene {
        name: "show-git-crowd",
        setup: |app| {
            let _ = app.update(Msg::Page(Page::Chat));
            let task = page(app, crowd::project());
            app.tab().title = "Faturaları topla".into();
            task
        },
        ready: read,
    },
    Scene {
        name: "show-git-crowd-open",
        setup: |app| app.update(Call::Fold(String::new()).into()),
        ready: read,
    },
    Scene {
        name: "show-git-far",
        setup: |app| {
            let _ = app.update(Msg::Page(Page::Chat));
            let shop = dir("magaza");
            git(&shop, 0, &["reset", "-q", "--hard"]);
            git(&shop, 0, &["checkout", "-q", "odeme-ekrani"]);
            git(&shop, 0, &["reset", "-q", "HEAD~1"]);
            app.far("Ofis bilgisayarı", shop);
            app.tab().title = "Ödeme ekranını düzelt".into();
            app.update(Msg::Page(Page::Git))
        },
        ready: |app| answered(app) && app.current().far.status.is_some(),
    },
    Scene {
        name: "show-git-far-file",
        setup: |app| app.update(Call::Open("src/odeme/form.ts".into()).into()),
        ready: answered,
    },
    Scene {
        name: "show-git-far-ready",
        setup: |app| {
            app.tab().far.message = Content::with_text("Kart numarasını denetle");
            app.update(Call::Open("src/odeme/form.ts".into()).into())
        },
        ready: |app| answered(app) && read_far(app),
    },
    scene("show-git-far-menu", |app| {
        app.update(Msg::Popup(Some(Popup::Git)))
    }),
    Scene {
        name: "show-git-far-past",
        setup: |app| app.update(Call::Pane(Pane::Past).into()),
        ready: |app| answered(app) && !app.current().far.past.is_empty(),
    },
    Scene {
        name: "show-git-far-chat",
        setup: |app| {
            if let Some(far) = &mut app.tab().ssh {
                far.key = 7
            }
            let look = app.update(Call::Look.into());
            look.chain(Task::done(Call::Pane(Pane::Chat).into()))
        },
        ready: |app| answered(app) && app.current().far.pane == Pane::Chat && read_far(app),
    },
    Scene {
        name: "show-git-far-whole",
        setup: |app| app.update(Call::Pane(Pane::Whole).into()),
        ready: |app| answered(app) && brings(&app.current().far),
    },
    Scene {
        name: "show-git-far-review",
        setup: |app| {
            let list = app.update(Call::Pane(Pane::Changes).into());
            Task::batch([list, app.update(Call::Check.into())])
        },
        ready: |app| answered(app) && app.current().far.check.is_some(),
    },
    Scene {
        name: "show-git-crowd-away",
        setup: |app| {
            let _ = app.update(Msg::Page(Page::Chat));
            app.far("Ofis", dir("kargo-arsiv"));
            app.right = false;
            app.update(Msg::Page(Page::Git))
        },
        ready: |app| answered(app) && app.current().far.sheet.is_some(),
    },
];
