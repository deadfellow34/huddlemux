//! HUDDLEMUX_CASE=showcase: one believable workspace for judging the design as a
//! whole: four projects, every kind of assistant, chats in each state, a long
//! answer with a table, code and lists, then every panel and settings page.
//! HUDDLEMUX_SCENE=a,b limits the run to the named scenes. No provider is
//! started; the Git scene reads a small repository made in HOME. Never
//! compiled into the shipped app.
use super::shot;
use crate::{
    app::{App, ArchiveRow, Doc, Menu, Msg, Page, Popup, SettingsTab},
    data::{Library, Row},
    find::Ask,
    follow::Action,
    palette::{Level, Move, hunt},
    preferences::{Depth, Set},
    sidebar::act::{Act, Which},
};
use huddlemux_core::{
    chat::Chat,
    connection::{Connection, Profile},
    failure::{Failure, Kind},
    stream::Tool,
};
use iced::{
    Size, Task,
    widget::{operation, scrollable, text_editor},
    window,
};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const AGY: Connection = Connection::LocalAcp(Profile::Antigravity);
/// Ticks between a scene's setup and its shot: layout, sensors, scrolling.
const SETTLE: usize = 4;

/// Title, project, connection, model, age. The first five are open tabs.
const CHATS: [(&str, &str, Connection, &str, i64); 16] = [
    (
        "Kargo takip hatasını düzelt",
        "kargo-takip",
        Connection::Codex,
        "gpt-6.3-codex",
        4 * MINUTE,
    ),
    (
        "Ödeme ekranındaki gecikme",
        "web-sitesi",
        Connection::Claude,
        "claude-opus-5-6",
        12 * MINUTE,
    ),
    (
        "Haftalık rapor taslağı",
        "notlar",
        AGY,
        "gemini-4-pro",
        26 * MINUTE,
    ),
    (
        "Karanlık tema renkleri",
        "web-sitesi",
        Connection::Claude,
        "claude-sonnet-5-6",
        HOUR,
    ),
    (
        "README bölümünü sadeleştir",
        "web-sitesi",
        Connection::Codex,
        "gpt-6.3-codex",
        3 * HOUR,
    ),
    (
        "Sürüm notlarını hazırla",
        "huddlemux",
        Connection::Codex,
        "gpt-6.3-codex",
        5 * HOUR,
    ),
    (
        "SSH bağlantısı kopunca yeniden dene",
        "huddlemux",
        Connection::Claude,
        "claude-opus-5-6",
        DAY + HOUR,
    ),
    (
        "Arama sonuçlarını sırala",
        "kargo-takip",
        Connection::LocalAcp(Profile::OpenCode),
        "qwen-4-coder",
        DAY + 3 * HOUR,
    ),
    (
        "Test kapsamını yükselt",
        "huddlemux",
        Connection::LocalAcp(Profile::Copilot),
        "gpt-6.3",
        2 * DAY,
    ),
    (
        "Fatura şablonu",
        "notlar",
        Connection::Anthropic,
        "claude-haiku-5-5",
        3 * DAY,
    ),
    (
        "Veritabanı göçünü gözden geçir",
        "kargo-takip",
        Connection::OpenAI,
        "gpt-6.3",
        5 * DAY,
    ),
    (
        "Görsel sıkıştırma betiği",
        "web-sitesi",
        Connection::Codex,
        "gpt-6.3-codex",
        8 * DAY,
    ),
    (
        "Erişilebilirlik denetimi",
        "web-sitesi",
        AGY,
        "gemini-4-pro",
        12 * DAY,
    ),
    (
        "Yedekleme planı",
        "notlar",
        Connection::Claude,
        "claude-sonnet-5-6",
        20 * DAY,
    ),
    (
        "Kurulum adımlarını yaz",
        "huddlemux",
        Connection::Codex,
        "gpt-6.3-codex",
        34 * DAY,
    ),
    (
        "Liman kodlarını içe aktar",
        "kargo-takip",
        Connection::Claude,
        "claude-opus-5-6",
        41 * DAY,
    ),
];
const PINNED: usize = 5;
/// Finished while the user was in another chat.
const FRESH: usize = 4;

const QUESTION: &str =
    "Kargo takip sorgusu bazen zaman aşımına düşüyor. Nedenini bul, düzelt ve bir test ekle.";
const ANSWER: &str = "Zaman aşımı, her sorguda yeni bir bağlantı açılmasından kaynaklanıyordu. Bağlantıyı yeniden kullanacak şekilde değiştirdim ve boş takip numarasını en başta eledim.

| Adım | Önce | Sonra |
|---|---|---|
| Sorgu | 420 ms | 180 ms |
| Test | 11 geçti | 14 geçti |

```python
def getir(no: str) -> Kargo:
    # Boş numara sunucuya hiç gitmez.
    if not no.strip():
        raise ValueError(\"Takip numarası gerekli\")
    with havuz.baglanti(timeout=3.0) as b:
        return depo.bul(b, no)
```

Yapılanlar:

1. `src/takip.py` içinde bağlantı havuzu eklendi.
2. `tests/test_takip.py` üç yeni durumu deniyor: boş numara, yavaş sunucu ve kopan bağlantı.

> Havuz boyutu 8. Sunucunuz daha azına izin veriyorsa `HAVUZ_BOYU` ile düşürün.

Sıradaki adım: `pytest -q` sonucunu CI üzerinde doğrulamak.";

fn home() -> PathBuf {
    PathBuf::from(huddlemux_core::model::home().unwrap()).join("projeler")
}

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=Huddlemux",
            "-c",
            "user.email=test@example.org",
        ])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
}

/// A repository with one commit and edits in two files plus a new one.
fn repository(dir: &Path) {
    let write = |name: &str, text: &str| {
        let file = dir.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap()
    };
    let body = "import depo\n\n\ndef getir(no):\n    b = depo.baglan()\n    return depo.bul(b, no)\n\n\ndef listele(gun):\n    return depo.gun(gun)\n";
    write("src/takip.py", body);
    write("src/depo.py", "def baglan():\n    ...\n");
    write(
        "tests/test_takip.py",
        "def test_getir():\n    assert True\n",
    );
    write(
        "README.md",
        "# Kargo takip\n\nKargoların durumunu gösterir.\n",
    );
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "İlk sürüm"]);
    write(
        "src/takip.py",
        &body.replace(
            "def getir(no):\n    b = depo.baglan()\n    return depo.bul(b, no)\n",
            "def getir(no: str) -> Kargo:\n    # Boş numara sunucuya hiç gitmez.\n    if not no.strip():\n        raise ValueError(\"Takip numarası gerekli\")\n    with havuz.baglanti(timeout=3.0) as b:\n        return depo.bul(b, no)\n",
        ),
    );
    write(
        "tests/test_takip.py",
        "def test_getir():\n    assert True\n\n\ndef test_bos_numara():\n    with raises(ValueError):\n        getir(\" \")\n",
    );
    write("docs/havuz.md", "Havuz boyutu 8.\n");
}

fn chat(i: usize) -> Chat {
    let (_, project, connection, model, _) = CHATS[i];
    let mut chat = Chat::at(connection, home().join(project), None).unwrap();
    chat.id = Some(format!("show-{i}"));
    chat.model = Some(model.into());
    chat
}

pub(super) fn tool(id: &str, kind: &str, detail: &str, status: &str) -> Tool {
    Tool {
        id: id.into(),
        status: status.into(),
        kind: kind.into(),
        detail: detail.into(),
        duration: Some(1200),
        ..Default::default()
    }
}

/// Fills the archive and opens the first four chats, each in its own state.
fn workspace(app: &mut App) -> Task<Msg> {
    let now = huddlemux_core::time::now();
    for project in ["kargo-takip", "web-sitesi", "huddlemux", "notlar"] {
        std::fs::create_dir_all(home().join(project)).unwrap();
    }
    repository(&home().join("kargo-takip"));
    let rows = CHATS
        .iter()
        .enumerate()
        .map(|(i, (title, project, connection, model, age))| Row {
            title: (*title).into(),
            query: huddlemux_core::archive::fold(&format!("{title} {project} {model}")),
            key: format!("{connection}:show-{i}"),
            chat: chat(i),
            last: now - age,
        })
        .collect::<Vec<_>>();
    app.prefs.pinned = vec![rows[PINNED].key.clone()];
    for i in [12, 14] {
        app.notes.put_away(&rows[i].key, Some(now));
    }
    app.editors = crate::open::Editors::of(&["vscode", "cursor", "zed", "idea"]);
    app.prefs.recent = ["kargo-takip", "web-sitesi", "huddlemux", "notlar"]
        .map(|p| home().join(p))
        .to_vec();
    app.library = Arc::new(Library {
        rows,
        cards: app.library.cards.clone(),
        catalog: app.library.catalog.clone(),
        ..Default::default()
    });
    for i in [1, 2, 3, FRESH, 0] {
        let _ = app.update(Msg::New(CHATS[i].2));
        let t = app.tab();
        t.chat = chat(i);
        t.title = CHATS[i].0.into();
        t.state.model = CHATS[i].3.into();
        t.turn += 1;
        t.begin_attempt(
            if i == 0 {
                QUESTION
            } else {
                "Devam et ve bitince özetle."
            }
            .into(),
            None,
        );
        match i {
            1 => {
                t.busy = true;
                t.attempt()
                    .unwrap()
                    .step(&tool("a", "Read", "src/odeme.ts", "Çalışıyor"))
            }
            2 => {
                t.busy = true;
                let ask = crate::worker::Request::new(
                    t.id,
                    t.turn,
                    7,
                    "Write".into(),
                    r##"{"file_path":"rapor.md","content":"# Rapor\n"}"##.into(),
                );
                t.pending.push(ask)
            }
            3 => {
                let a = t.attempt().unwrap();
                a.failure = Some(Failure::of(Kind::Quota));
                a.finish(true, true, false);
                t.response = None;
                t.unread = true
            }
            FRESH => {
                let answer = "Kurulum bölümü üç adıma indi, bağlantılar güncel.";
                t.docs.last_mut().unwrap().append(answer);
                t.attempt().unwrap().finish(false, true, false);
                t.response = None;
                t.fresh = true
            }
            _ => {
                let d = t.docs.last_mut().unwrap();
                d.think(
                    "Zaman aşımının bağlantı açma süresinden geldiğini doğruladım.",
                    None,
                );
                let a = d.attempt.as_mut().unwrap();
                a.step(&tool("1", "Read", "src/takip.py", "Tamamlandı"));
                a.step(&tool("2", "Edit", "src/takip.py", "Tamamlandı"));
                a.step(&tool("3", "Bash", "pytest -q", "Tamamlandı"));
                d.append(ANSWER);
                let a = t.attempt().unwrap();
                a.start -= Duration::from_secs(74);
                a.finish(false, true, false);
                t.response = None;
                t.state.context = Some(106_296);
                t.state.capacity = Some(258_400);
                let limits = huddlemux_core::json::parse(br#"{"rateLimits":{"primary":{"usedPercent":58,"windowDurationMins":10080},"secondary":{"usedPercent":26,"windowDurationMins":300}}}"#).unwrap();
                t.limits = huddlemux_core::allowance::codex(&limits, now)
            }
        }
    }
    app.filter();
    app.update(Msg::Latest)
}

/// The Codex chat gets a second turn that is still running.
/// A model that belongs to the assistant.
pub(super) fn model(who: Connection) -> &'static str {
    match who {
        Connection::Codex | Connection::OpenAI => "gpt-6.3-codex",
        Connection::Claude | Connection::Anthropic => "claude-opus-5-6",
        Connection::LocalAcp(_) => "",
    }
}
pub(super) fn live(app: &mut App) -> Task<Msg> {
    let t = app.tab();
    t.full_code = None;
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Aynı düzeltmeyi listeleme ekranına da uygula.".into(), None);
    t.docs
        .last_mut()
        .unwrap()
        .append("Listeleme ekranı aynı bağlantı koduna dayanıyor. Önce onu havuza taşıyorum.");
    let a = t.attempt().unwrap();
    a.start -= Duration::from_secs(41);
    a.plan = [
        "Tamamlandı · Bağlantı kullanan yerleri bul",
        "Sürüyor · Listelemeyi havuza taşı",
        "Bekliyor · Yavaş sunucu testini ekle",
        "Bekliyor · Tüm testleri çalıştır",
    ]
    .map(String::from)
    .to_vec();
    a.step(&tool("1", "Grep", "depo.baglan", "Tamamlandı"));
    a.step(&tool("2", "Edit", "src/liste.py", "Çalışıyor"));
    for text in [
        "Bitince değişiklikleri kısaca özetle.",
        "Sonra README dosyasına havuz boyutunu ekle.",
    ] {
        t.followups.queue.add(text.into(), t.turn).unwrap();
    }
    t.followups.show = true;
    app.filter();
    app.update(Msg::Latest)
}

fn approval(app: &mut App) -> Task<Msg> {
    let dir = huddlemux_core::json::quote(&app.current().chat.cwd.to_string_lossy());
    ask(
        app,
        "Komut",
        &format!(
            r#"{{"itemId":"i","threadId":"t","turnId":"u","command":"pytest -q tests/test_takip.py --maxfail=1","cwd":{dir},"reason":"Testler yerel veritabanına bağlanıyor."}}"#
        ),
    );
    let t = app.tab();
    t.pending[0].at -= std::time::Duration::from_secs(97);
    app.update(Msg::Latest)
}
fn ask(app: &mut App, action: &str, detail: &str) {
    let t = app.tab();
    let key = 17 + t.pending.len() as u64;
    let request =
        crate::worker::Request::new(t.id, t.turn, key, action.to_owned(), detail.to_owned());
    t.pending.push(request)
}
/// Two waiting requests; the first one changes a file.
fn approval_edit(app: &mut App) -> Task<Msg> {
    app.tab().pending.clear();
    ask(app, "Dosya değişikliği", PATCH);
    ask(app, "Bash", r#"{"command":"ls"}"#);
    app.update(Msg::Latest)
}
/// Messages in which a search has found its words.
const HITS: &[(usize, bool, &str)] = &[
    (
        0,
        true,
        "Takip numarası boş gelince sayfa çöküyor. Nedenini bulup düzelt, testini de yaz.",
    ),
    (
        7,
        false,
        "Sıralamayı üç ölçüte böldüm:\n\n1. **Takip numarası** birebir uyanlar en üstte\n2. Alıcı adında geçenler",
    ),
    (
        10,
        false,
        "Göç betiği `kargo` tablosunu kilitlemeden çalışıyor ve eski satırlardaki boşluklu takip numarası değerlerini tek tek temizledikten sonra yeni sütuna yazıyor. Geri dönüş betiği de hazır.",
    ),
    (7, true, "Arama sonuçları neden tarihe göre gelmiyor?"),
];
const PATCH: &str = "--- a/src/takip.py\n+++ b/src/takip.py\n@@ -12,8 +12,10 @@ class Depo:\n     def getir(self, no):\n-        b = baglan()\n-        kayit = b.bul(no)\n-        return Kargo(kayit)\n+        if not no.strip():\n+            raise ValueError(\"Kargo numarası boş olamaz\")\n+        with havuz() as b:\n+            kayit = b.bul(no)\n+            return Kargo(kayit)\n \n     def listele(self):\n-        b = baglan()\n-        return [Kargo(k) for k in b.hepsi()]\n+        with havuz() as b:\n+            return [Kargo(k) for k in b.hepsi()]\n--- a/tests/test_takip.py\n+++ b/tests/test_takip.py\n@@ -1,2 +1,7 @@\n def test_getir():\n     assert True\n+\n+\n+def test_bos_numara():\n+    with raises(ValueError):\n+        getir(\" \")\n";

/// Types into the message box.
fn write(app: &mut App, text: &str) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    app.tab().draft = Default::default();
    let text = std::sync::Arc::new(text.to_owned());
    let paste = text_editor::Edit::Paste(text);
    app.update(Msg::Edit(text_editor::Action::Edit(paste)))
}
/// The palette at one of its lists, with this in its field.
fn palette(app: &mut App, level: Level, typed: &str) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    if app.palette_open() {
        let _ = app.update(Msg::Popup(None));
    }
    app.update(Move::Open(level, typed.into()).into())
}
fn settled(app: &mut App) -> Task<Msg> {
    let t = app.tab();
    t.pending.clear();
    t.followups = Default::default();
    t.busy = false;
    t.response = None;
    if let Some(a) = t.attempt() {
        a.finish(false, true, false)
    }
    app.filter();
    app.update(Msg::Latest)
}

/// `msg` once the page has been drawn, as if someone clicked it.
fn later(msg: Msg) -> Task<Msg> {
    let wait = || std::thread::sleep(std::time::Duration::from_millis(120));
    crate::app::blocking(wait, move |()| msg.clone())
}
fn fresh(app: &mut App) -> Task<Msg> {
    let task = app.update(Msg::New(Connection::Claude));
    app.filter();
    task
}

pub(super) fn back(app: &mut App) -> Task<Msg> {
    let id = app
        .tabs
        .iter()
        .find(|t| t.title == CHATS[0].0)
        .map(|t| t.id)
        .unwrap();
    app.update(Msg::Focus(id))
}

fn long_code(app: &mut App) -> Task<Msg> {
    app.tab().add_doc(Doc::new(
        false,
        "```rust\nfn main() -> Result<(), Error> {\n    let şehir = \"İstanbul\"; // varsayılan\n    println!(\"{şehir}: {}\", 34 + 0x1F);\n    Ok(())\n}\n```\n\n```diff\n@@ -4,3 +4,6 @@\n-def getir(no):\n+def getir(no: str) -> Kargo:\n     return depo.bul(b, no)\n```\n\n```json\n{\"havuz\": {\"boyut\": 8, \"etkin\": true}}\n```".into(),
    ));
    app.update(Msg::Latest)
}

/// Every kind of block an answer can hold.
const BLOCKS: &str = "# Bağlantı havuzu nasıl çalışıyor

Havuz ilk istekte kurulur ve **en çok 8 bağlantı** tutar. Ayarın adı `HAVUZ_BOYU`, belgesi [bağlantı sayfasında](https://ornek.dev/havuz). *Eski* davranış ~~her sorguda yeni bağlantı~~ kaldırıldı.

## Yapılacaklar

- [x] Havuzu `src/havuz.py` içinde kur
- [x] Takip sorgusunu taşı
- [ ] Listeleme ekranını taşı
  - Günlük liste `depo.gun(gun)` üzerinden geçiyor, bu yüzden bağlantıyı iki kez açıyor ve yavaş sunucuda bekliyor.
  - Aylık liste aynı kodu kullanıyor.

### Adımlar

9. Havuzu başlat:

   ```sh
   HAVUZ_BOYU=8 python -m kargo.sunucu --port 8080
   ```
10. Durumu denetle ve sonucu ekle.

> **Not:** Sunucunuz daha az bağlantıya izin veriyorsa önce sınırı öğrenin.
>
> Sınırı aşan istekler `429` ile döner.

| Dosya | Değişiklik | Neden |
|:--|:--|--:|
| `src/takip.py` | Bağlantı havuzdan alınıyor, boş numara en başta eleniyor ve hata iletisi Türkçe | +18 |
| `src/havuz.py` | Yeni dosya | +42 |

---

![Bekleme süresi grafiği](grafik.png)
";
fn blocks(app: &mut App) -> Task<Msg> {
    let lines: String = (1..=400)
        .map(|n| {
            format!("INSERT INTO kargo (no, durum) VALUES ('TR{n:06}', 'yolda'); -- {n}. kayıt\n")
        })
        .collect();
    let long = "```ts\nexport const sorgula = async (no: string, zamanAsimi = 3000): Promise<Kargo | undefined> => havuz.sorgula({ no, zamanAsimi, yeniden: true });\n```";
    app.tab().add_doc(Doc::new(
        false,
        format!("{BLOCKS}\n```sql\n{lines}```\n\n{long}\n"),
    ));
    app.update(Msg::Latest)
}

pub(crate) struct Scene {
    pub name: &'static str,
    pub setup: fn(&mut App) -> Task<Msg>,
    pub ready: fn(&App) -> bool,
}
pub(crate) const fn scene(name: &'static str, setup: fn(&mut App) -> Task<Msg>) -> Scene {
    Scene {
        name,
        setup,
        ready: |_| true,
    }
}
const SCENES: &[Scene] = &[
    scene("show-chat", |app| {
        // The news of the workspace would lie over the first pictures.
        app.toast = None;
        Task::none()
    }),
    scene("show-chat-top", |_| {
        operation::scroll_to(
            "messages",
            scrollable::AbsoluteOffset { x: 0., y: 100_000. },
        )
    }),
    scene("show-chat-above", |_| {
        operation::scroll_to("messages", scrollable::AbsoluteOffset { x: 0., y: 120. })
    }),
    scene("show-code", long_code),
    scene("show-blocks", |app| {
        let latest = blocks(app);
        // The answer from its first line on.
        let last = app.current().docs.len() - 1;
        latest.chain(app.tab().show(last))
    }),
    scene("show-blocks-table", |app| {
        let last = app.current().docs.len() - 1;
        let further = scrollable::AbsoluteOffset { x: 0., y: -500. };
        app.tab()
            .show(last)
            .chain(operation::scroll_by(crate::steady::LIST, further))
    }),
    scene("show-blocks-end", |app| app.update(Msg::Latest)),
    scene("show-full-code", |app| {
        let last = app.current().docs.len() - 1;
        app.update(Msg::FullCode(Some((app.current().docs[last].key, 1))))
    }),
    scene("show-live", live),
    scene("show-approval", approval),
    scene("show-approval-edit", approval_edit),
    Scene {
        name: "show-model",
        setup: |app| Task::batch([settled(app), later(Msg::Menu(Menu::Model))]),
        ready: |app| app.menu.is_some(),
    },
    scene("show-editors", |app| {
        let _ = app.update(Msg::Escape);
        app.update(crate::open::Open::Menu.into())
    }),
    scene("show-find", |app| {
        let _ = app.update(Msg::Escape);
        let open = app.update(Ask::Open.into());
        Task::batch([open, app.update(Ask::Text("takip".into()).into())])
    }),
    scene("show-find-code", |app| {
        let _ = app.update(Ask::Text("havuz".into()).into());
        let steps = (0..4).map(|_| app.update(Ask::Step(true).into()));
        let last = steps.last();
        last.unwrap()
    }),
    scene("show-find-none", |app| {
        app.update(Ask::Text("samanlık".into()).into())
    }),
    scene("show-commands", |app| {
        let _ = app.update(Msg::Escape);
        app.update(Msg::Menu(Menu::Commands))
    }),
    scene("show-commands-typed", |app| {
        let info = |name: &str, description: &str| huddlemux_core::stream::CommandInfo {
            name: name.into(),
            description: description.into(),
            hint: String::new(),
        };
        app.tab().commands = vec![
            info("compact", "Konuşmayı özetler ve bağlamda yer açar"),
            info("commit", "Değişiklikleri inceler ve commit hazırlar"),
            info("review", "Bir pull request’i inceler"),
        ];
        write(app, "/com")
    }),
    scene("show-mention", |app| {
        let dir = app.current().chat.cwd.clone();
        app.files = crate::composer::Listing::of(
            dir,
            &[
                "README.md",
                "docs/",
                "docs/takip-kurallari.md",
                "src/",
                "src/liste.py",
                "src/takip.py",
                "src/tasarim/",
                "src/tasarim/tablo.css",
                "tests/",
                "tests/test_takip.py",
            ],
        );
        write(app, "Şu dosyadaki sorguyu da havuza taşı: @ta")
    }),
    scene("show-mention-sent", |app| {
        let _ = write(app, "");
        for (user, text) in [
            (
                true,
                "/review @src/takip.py ve @\"docs/iş kuralları.md\" dosyalarını karşılaştır",
            ),
            (
                false,
                "İki dosya uyumlu, yalnız boş takip numarası için kural eksik.",
            ),
        ] {
            app.tab().add_doc(crate::app::Doc::new(user, text.into()))
        }
        crate::app::bottom()
    }),
    scene("show-mention-none", |app| {
        write(app, "Bunu @src/takip.py içine de ekler misin?")
    }),
    Scene {
        name: "show-queue-edit",
        setup: |app| {
            let _ = app.update(Msg::Escape);
            app.tab().draft = Default::default();
            app.tab().busy = true;
            app.tab().response = Some(app.current().docs.len() - 1);
            for text in [
                "Bitince değişiklikleri kısaca özetle.",
                "Sonra README’ye ekle.",
            ] {
                app.tab().followups.queue.add(text.into(), 1).unwrap();
            }
            let id = app.current().followups.queue.rows()[1].id;
            app.update(Msg::Queue(Action::Edit(id)))
        },
        ready: |_| true,
    },
    scene("show-chat-end", settled),
    scene("show-palette", |app| palette(app, Level::All, "")),
    scene("show-palette-found", |app| {
        // One chat has a log, so its messages can be looked through.
        let library = Arc::make_mut(&mut app.library);
        library.rows[13].chat.source = Some(home().join("kayit.jsonl"));
        palette(app, Level::All, "kargo")
    }),
    scene("show-palette-orders", |app| palette(app, Level::All, ">")),
    scene("show-palette-mixed", |app| palette(app, Level::All, "te")),
    scene("show-palette-none", |app| palette(app, Level::All, "qwx")),
    scene("show-palette-chats", |app| palette(app, Level::Chats, "")),
    scene("show-palette-hits", |app| {
        let _ = palette(app, Level::Chats, "");
        hunt::sample(app, "takip numarası", &HITS[..3], true)
    }),
    scene("show-palette-hits-end", |app| {
        let _ = palette(app, Level::Chats, "");
        hunt::sample(app, "arama", &HITS[3..], false)
    }),
    scene("show-palette-themes", |app| palette(app, Level::Themes, "")),
    scene("show-menu", |app| {
        let _ = app.update(Msg::Escape);
        app.update(Msg::Popup(Some(Popup::Chat)))
    }),
    scene("show-rename", |app| {
        let _ = app.update(Msg::Escape);
        app.update(Act::NameThis.into())
    }),
    // The sidebar is closed and another chat waits for an answer.
    scene("show-flags", |app| {
        let _ = app.update(Msg::Escape);
        app.left = false;
        Task::none()
    }),
    scene("show-projects", |app| {
        let _ = app.update(Msg::Escape);
        app.left = true;
        app.update(Msg::Projects)
    }),
    scene("show-row-menu", |app| {
        let _ = app.update(Msg::Projects);
        let row = app.rows.iter().find_map(|row| match *row {
            ArchiveRow::Open(id, i) if id == app.current().id => Some((Some(id), i)),
            _ => None,
        });
        let (id, i) = row.unwrap();
        app.update(Msg::Popup(Some(Popup::Row(id, i, 300))))
    }),
    // Another chat than the open one, and one that is marked for later.
    scene("show-row-later", |app| {
        let rows = app.rows.iter().filter_map(|row| match *row {
            ArchiveRow::Session(i) => Some(i),
            _ => None,
        });
        let rows: Vec<_> = rows.take(2).collect();
        let which = Which {
            tab: None,
            row: Some(rows[0]),
        };
        let _ = app.update(Act::Later(which, true).into());
        app.update(Msg::Popup(Some(Popup::Row(None, Some(rows[1]), 300))))
    }),
    scene("show-sidebar", |app| {
        let _ = app.update(Msg::Escape);
        let _ = app.update(Act::Shelf.into());
        app.update(Act::NameThis.into())
    }),
    scene("show-archived", |app| {
        let _ = app.update(Msg::Escape);
        let which = Which {
            tab: None,
            row: Some(7),
        };
        let away = app.update(Act::PutAway(which).into());
        Task::batch([away, operation::snap_to_end("recent")])
    }),
    // The list by project, one of them folded, and two chats chosen.
    scene("show-list-projects", |app| {
        let _ = app.update(Msg::Escape);
        let top = app.update(Act::Group(true).into());
        if let Some(dir) = app.groups.last().map(|g| g.dir.clone()) {
            let _ = app.update(Act::Fold(dir).into());
        }
        top
    }),
    scene("show-list-chosen", |app| {
        let chats = app.rows.iter().filter_map(|row| match *row {
            ArchiveRow::Session(i) => Some(app.library.rows[i].key.clone()),
            _ => None,
        });
        for key in chats.take(2).collect::<Vec<_>>() {
            let _ = app.update(Act::Pick(key, false).into());
        }
        Task::none()
    }),
    scene("show-list-menu", |app| {
        let _ = app.update(Msg::Escape);
        app.update(Msg::Projects)
    }),
    scene("show-details", |app| {
        let _ = app.update(Msg::Escape);
        let _ = app.update(Act::Group(false).into());
        let _ = app.update(Msg::Seen);
        let _ = app.update(Act::Shelf.into());
        app.left = app.width >= 990.;
        app.right = false;
        app.update(Msg::ToggleRight)
    }),
    scene("show-tasks", |app| {
        app.right = false;
        app.update(Msg::Tasks)
    }),
    Scene {
        name: "show-git",
        setup: |app| {
            app.tasks = false;
            app.update(Msg::Page(Page::Git))
        },
        ready: |app| app.repo().is_some_and(|r| r.status.is_some()),
    },
    scene("show-new", |app| {
        let _ = app.update(Msg::Page(Page::Chat));
        fresh(app)
    }),
    scene("show-settings-general", |app| {
        let _ = back(app);
        app.update(Msg::Preferences(SettingsTab::General))
    }),
    scene("show-settings-look", |app| {
        app.update(Msg::Preferences(SettingsTab::Look))
    }),
    scene("show-settings-accent", |app| {
        let _ = app.update(Set::Face("Verdana".into()).into());
        let _ = app.update(Set::CodeFace("Monaco".into()).into());
        app.update(Set::Accent(1).into())
    }),
    scene("show-settings-own", |app| {
        let dark = app.prefs.dark(app.system_dark);
        let ready = crate::theme::paint::READY.iter().position(|r| r.1 == dark);
        let paint = crate::theme::Paint::ready(ready.unwrap_or(0) + 1);
        app.update(Set::Paint(dark, paint).into())
    }),
    scene("show-settings-persona", |app| {
        use crate::preferences::PersonaAct as Do;
        let mut own = huddlemux_core::persona::Persona::default();
        own.choose(0, "candid");
        own.choose(6, "tr");
        own.name = "Ada".into();
        own.rules = "Önce sonucu söyle, sonra nedenini.".into();
        let _ = own.remember("Projelerim /srv altında durur.");
        let _ = own.remember("Testler geçmeden commit yok.");
        let _ = app.update(Do::Looked(own).into());
        app.update(Msg::Preferences(SettingsTab::Persona))
    }),
    scene("show-settings-persona-end", |app| {
        use crate::preferences::PersonaAct as Do;
        let _ = app.update(Do::Work("Yazılımcı".into()).into());
        let _ = app.update(Do::Words.into());
        iced::widget::operation::snap_to_end(crate::preferences::PREFERENCES)
    }),
    scene("show-own-chat", |app| app.update(Msg::Page(Page::Chat))),
    scene("show-accent-chat", |app| {
        let _ = app.update(Set::Accent(1).into());
        let dark = app.prefs.dark(app.system_dark);
        let _ = app.update(Set::Paint(dark, Default::default()).into());
        let _ = app.update(Set::Face(String::new()).into());
        let _ = app.update(Set::CodeFace(String::new()).into());
        app.update(Msg::Page(Page::Chat))
    }),
    scene("show-zoom-large", |app| {
        let _ = app.update(Set::Accent(0).into());
        let _ = app.update(Msg::Preferences(SettingsTab::Look));
        app.update(Set::Zoom(150).into())
    }),
    scene("show-zoom-large-chat", |app| {
        app.update(Msg::Page(Page::Chat))
    }),
    scene("show-zoom-small", |app| {
        let small = app.update(Set::Zoom(90).into());
        Task::batch([small, app.update(Msg::Preferences(SettingsTab::Look))])
    }),
    scene("show-settings-changed", |app| {
        let zoom = app.update(Set::Zoom(100).into());
        // At 150 percent a small window had to grow.
        let first = super::size(Size::new(app.width, app.height));
        let small = window::oldest().and_then(move |id| window::resize(id, first));
        let undo = app.update(Msg::Defaults(SettingsTab::Look));
        Task::batch([zoom.chain(small), undo])
    }),
    scene("show-settings-about", |app| {
        // "Geri al" gives the theme of this run back.
        let undo = app.toast.take().and_then(crate::toast::Toast::pressed);
        let undo = undo.map_or(Task::none(), |undo| app.update(undo));
        Task::batch([undo, app.update(Msg::Preferences(SettingsTab::About))])
    }),
    scene("show-settings-about-new", |app| {
        let _ = app.update(Msg::Preferences(SettingsTab::About));
        let _ = app.update(crate::preferences::News::Facts.into());
        app.update(crate::preferences::About::sample())
    }),
    scene("show-settings-about-loads", |app| {
        app.about.sample_loading();
        app.update(Msg::Preferences(SettingsTab::About))
    }),
    scene("show-settings-chat-off", |app| {
        let _ = app.update(Msg::Preferences(SettingsTab::Chat));
        app.update(Depth::Off.set(&app.prefs).into())
    }),
    scene("show-settings-chat", |app| {
        let _ = app.update(Msg::Preferences(SettingsTab::Chat));
        app.update(Depth::Medium.set(&app.prefs).into())
    }),
    scene("show-settings-keys", |app| {
        app.update(Msg::Preferences(SettingsTab::Keys))
    }),
    scene("show-settings-connections", |app| {
        // The programs of this computer are not looked for.
        let _ = app.update(Msg::Page(Page::Connections));
        let dir = app.current().chat.cwd.clone();
        app.diagnostics = crate::probes::Probes::sample(&dir, huddlemux_core::time::now());
        app.versions.sample();
        Task::none()
    }),
    scene("show-settings-connection-versions", |_| {
        operation::snap_to(
            crate::preferences::PREFERENCES,
            scrollable::RelativeOffset { x: 0., y: 0.8 },
        )
    }),
    scene("show-settings-connection-open", |app| {
        app.update(Msg::ProbeDetail(Connection::Codex))
    }),
    scene("show-settings-connection-refused", |app| {
        Task::batch([
            app.update(Msg::ProbeDetail(AGY)),
            app.update(Msg::ProbePlaces),
        ])
    }),
    scene("show-settings-connection-missing", |app| {
        let _ = app.update(Msg::ProbeDetail(Connection::LocalAcp(Profile::Copilot)));
        operation::snap_to(
            crate::preferences::PREFERENCES,
            scrollable::RelativeOffset { x: 0., y: 0.6 },
        )
    }),
    scene("show-settings-connection-key", |app| {
        let _ = app.update(Msg::ProbeDetail(Connection::Anthropic));
        operation::snap_to_end(crate::preferences::PREFERENCES)
    }),
    scene("show-settings-usage", |app| {
        // No program is asked and no log is read.
        let _ = app.update(Msg::Page(Page::Usage));
        app.usage.report = crate::usage::sample_report(huddlemux_core::time::now(), 7);
        app.usage.loading = false;
        app.usage.error.clear();
        Task::none()
    }),
    scene("show-settings-usage-week", |_| {
        operation::snap_to_end(crate::preferences::USAGE)
    }),
    scene("show-settings-usage-month", |app| {
        let now = huddlemux_core::time::now();
        app.usage.days = 30;
        app.usage.report = crate::usage::sample_report(now, 30);
        // A day of work, seven days ago.
        app.usage.day = Some(huddlemux_core::time::since(now, 7));
        let to = scrollable::RelativeOffset { x: 0., y: 0.6 };
        operation::snap_to(crate::preferences::USAGE, to)
    }),
    scene("show-settings-usage-model", |app| {
        app.usage.model = "claude-opus-5-6".into();
        let report = &mut app.usage.report;
        report.models.retain(|(name, _)| name.ends_with("opus-5-6"));
        report
            .daily
            .retain(|d| d.1 == huddlemux_core::model::Provider::Claude);
        let total = report.models[0].1[4];
        report.split = [Some(total), Some(total), None, None];
        report.unpriced.clear();
        Task::none()
    }),
    scene("show-settings-usage-empty", |app| {
        app.usage.model.clear();
        app.usage.days = 7;
        app.usage.report = huddlemux_core::allowance::Dashboard {
            at: huddlemux_core::time::now(),
            ..Default::default()
        };
        Task::none()
    }),
];

fn wanted(name: &str) -> bool {
    super::setting("SCENE").map_or(true, |list| {
        list.split(',')
            .any(|s| name.strip_prefix("show-") == Some(s.trim()))
    })
}

/// Stage 0 builds the workspace. Then every scene takes SETTLE + 1 stages: its
/// setup, idle ticks and the shot, which moves the stage on by itself. Scenes
/// build on each other, so a skipped one is still set up.
pub fn run(app: &mut App) -> Task<Msg> {
    let stage = app.visual.stage;
    if stage == 0 {
        app.visual.stage = 1;
        let code = super::setting("LANGUAGE").unwrap_or_default();
        app.prefs.language = crate::lang::Language::read(&code);
        return workspace(app);
    }
    let from = super::setting("FROM").ok().filter(|_| stage == 1);
    let (index, phase) = ((stage - 1) / (SETTLE + 1), (stage - 1) % (SETTLE + 1));
    let scenes = SCENES.iter().chain(super::stories::SCENES);
    let scenes = scenes.chain(crate::git::SCENES).chain(super::asks::SCENES);
    let scenes = scenes.chain(crate::git::MORE);
    let scenes = scenes.chain(crate::git::below::scenes::SCENES);
    let scenes = scenes.chain(super::diffs::SCENES);
    let scenes = scenes.chain(super::far::SCENES);
    let scenes = scenes.chain(super::active::SCENES);
    let scenes = scenes.chain(super::desk::SCENES);
    let scenes = scenes.chain(super::plans::SCENES);
    let scenes = scenes.chain(super::forms::SCENES);
    let scenes = scenes.chain(super::first::SCENES);
    let scenes = scenes.chain(crate::touched::SCENES);
    let scenes = scenes.chain(crate::panel::scenes::SCENES);
    let scenes = scenes.chain(crate::reader::scenes::SCENES);
    let scenes = scenes.chain(crate::pictures::SCENES);
    let scenes = scenes.chain(crate::apart::SCENES);
    let scenes = scenes.chain(crate::shelf::scenes::SCENES);
    let scenes = scenes.chain(super::branch::SCENES);
    let scenes = scenes.chain(crate::returned::scenes::SCENES);
    let scenes = scenes.chain(crate::quote::SCENES);
    let scenes = scenes.chain(crate::along::SCENES);
    let scenes = scenes.chain(crate::renewed::scenes::SCENES);
    let scenes = scenes.chain(super::daily::SCENES);
    let scenes = scenes.chain(super::aides::SCENES);
    let scenes = scenes.chain(super::works::SCENES);
    let scenes = scenes.chain(super::beside::SCENES);
    let scenes = scenes.chain(super::tools::SCENES);
    let scenes = scenes.chain(crate::composer::tidy::scenes::SCENES);
    let scenes = scenes.chain(super::newest::SCENES);
    let scenes = scenes.chain(crate::shell::scenes::SCENES);
    let scenes = scenes.chain(super::keys::SCENES);
    let scenes = scenes.chain(crate::keep::SCENES);
    let scenes = scenes.chain(super::depth::SCENES);
    let scenes = scenes.chain(crate::storage::scenes::SCENES);
    let scenes = scenes.chain(crate::sketch::scenes::SCENES);
    let scenes = scenes.chain(crate::preview::scenes::SCENES);
    let scenes = scenes.chain(crate::size::scenes::SCENES);
    let scenes = scenes.chain(crate::alike::scenes::SCENES);
    let scenes = scenes.chain(crate::preferences::search::scenes::SCENES);
    let scenes = scenes.chain(crate::welcome::scenes::SCENES);
    let scenes = scenes.chain(crate::drawing::scenes::SCENES);
    let scenes = scenes.chain(crate::accounts::scenes::SCENES);
    // Last, for they change the window.
    let scenes = scenes.chain(super::bar::SCENES);
    // HUDDLEMUX_FROM begins with a scene that needs none of those before it.
    let first = from.and_then(|name| scenes.clone().position(|scene| scene.name == name));
    if let Some(first) = first {
        app.visual.stage = first * (SETTLE + 1) + 1;
        return Task::none();
    }
    let mut scenes = scenes.skip(index);
    // Nothing is set up any more once the last wanted picture is there.
    if phase == 0 && !scenes.clone().any(|scene| wanted(scene.name)) {
        return app.update(Msg::Quit);
    }
    let Some(scene) = scenes.next() else {
        return app.update(Msg::Quit);
    };
    if phase == SETTLE {
        if wanted(scene.name) {
            return shot(app, scene.name);
        }
    } else if phase > 0 && !(scene.ready)(app) {
        return Task::none();
    } else if phase == 1 && !wanted(scene.name) {
        // Nobody looks at it, so it needs no time to come to rest.
        app.visual.stage += SETTLE;
        return Task::none();
    }
    app.visual.stage += 1;
    if phase == 0 {
        (scene.setup)(app)
    } else {
        Task::none()
    }
}
