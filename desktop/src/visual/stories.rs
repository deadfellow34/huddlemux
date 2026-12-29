//! Showcase scenes of whole turns: what a provider reports, in the order it
//! reports it, fed through the code that shows it. Never compiled into the
//! shipped app.
use super::showcase::{Scene, back, scene};
use crate::{
    app::{App, Doc, Msg, Page},
    worker::{Output, Snapshot},
};
use huddlemux_core::{
    chat::Message,
    stream::{Event, Steering, Tool},
};
use iced::{Task, widget::scrollable};
use std::time::{Duration, Instant};

pub(super) enum Said<'a> {
    Text(&'a str),
    Remark(&'a str),
    /// Everything shared of the thinking so far.
    Thought(&'a str),
    Plan(&'a [&'a str]),
    Word(&'a str),
    /// Kind, detail, input, output, patch, exit code, milliseconds.
    Step([&'a str; 5], Option<i64>, u64),
    Running(&'a str, &'a str),
}
use Said::*;

pub(super) fn tell(app: &mut App, said: &[Said<'_>]) {
    let t = app.tab();
    let before = t.open_attempt().map_or(0, |a| a.steps.len());
    for (n, said) in said.iter().enumerate() {
        let notice = |t: &mut crate::app::Tab, event| t.apply_output(Output::Notice(event));
        let tool = |kind: &str, detail: &str, status: &str| Tool {
            id: format!("story-{before}-{n}"),
            kind: kind.into(),
            detail: detail.into(),
            status: status.into(),
            ..Default::default()
        };
        match *said {
            Text(text) => t.apply_output(Output::Delta(text.into())),
            Remark(text) => {
                notice(t, Event::Remark(String::new()));
                notice(t, Event::Remark(text.into()))
            }
            Thought(summary) => {
                let hud = Snapshot {
                    summary: summary.into(),
                    cut: Some(0),
                    thinking: true,
                    ..t.state.clone()
                };
                t.apply_output(Output::Hud(Box::new(hud)))
            }
            Plan(rows) => notice(t, Event::Plan(rows.iter().map(|r| r.to_string()).collect())),
            Word(text) => {
                t.followups.direction = Some(text.into());
                t.apply_output(Output::Steering(Steering::Accepted))
            }
            Step([kind, detail, input, output, patch], exit, ms) => {
                let failed = exit.is_some_and(|code| code != 0);
                let status = if failed { "failed" } else { "completed" };
                let tool = Tool {
                    input: input.into(),
                    output: output.into(),
                    patch: patch.into(),
                    exit,
                    duration: Some(ms),
                    ..tool(kind, detail, status)
                };
                notice(t, Event::Tool(tool))
            }
            Running(kind, detail) => notice(t, Event::Tool(tool(kind, detail, "in_progress"))),
        }
    }
}
pub(super) fn begin(app: &mut App, question: &str, seconds: u64) -> u64 {
    let t = app.tab();
    t.pending.clear();
    t.followups = Default::default();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(question.into(), None);
    let a = t.attempt().unwrap();
    a.start -= Duration::from_secs(seconds);
    a.id
}
pub(super) fn finish(app: &mut App) {
    let chat = Box::new(app.current().chat.clone());
    app.tab().apply_output(Output::Done(chat, Ok(())));
    app.filter()
}

const PATCH: &str = "src/takip.py\n@@ -4,3 +4,6 @@\n-def getir(no):\n-    b = depo.baglan()\n-    return depo.bul(b, no)\n+def getir(no: str) -> Kargo:\n+    if not no.strip():\n+        raise ValueError(\"Takip numarası gerekli\")\n+    with havuz.baglanti(timeout=3.0) as b:\n+        return depo.bul(b, no)\n";
const TESTS: &str = "tests/test_takip.py\n@@ -1,2 +1,7 @@\n def test_getir():\n     assert True\n+\n+\n+def test_bos_numara():\n+    with raises(ValueError):\n+        getir(\" \")\n";
const FAILED: &str = "............F.                                              [100%]\n=================================== FAILURES ===================================\n_______________________________ test_kopan_baglanti ____________________________\n\n    def test_kopan_baglanti():\n        with sunucu(kopar=True) as s:\n>           assert getir(\"TR000042\").durum == \"bilinmiyor\"\nE           AssertionError: assert 'yolda' == 'bilinmiyor'\n\ntests/test_takip.py:41: AssertionError\n1 failed, 13 passed in 2.31s\n";

fn codex(app: &mut App) -> u64 {
    let id = begin(
        app,
        "Listeleme ekranı da aynı hatayı veriyor. Onu da düzelt ve testleri çalıştır.",
        94,
    );
    tell(
        app,
        &[
            Thought(
                "**Bağlantı kodunu incelemek**\n\nListeleme `depo.gun` üzerinden geçiyor olabilir. Önce çağrıların hangi bağlantıyı açtığını görmem gerekiyor.",
            ),
            Remark("Önce listeleme ekranının bağlantıyı nerede açtığına bakıyorum."),
            Step(["read", "src/takip.py", "", "", ""], None, 40),
            Step(["read", "src/depo.py", "", "", ""], None, 35),
            Step(["read", "src/ekran/liste.py", "", "", ""], None, 38),
            Step(
                [
                    "search",
                    "",
                    "depo.baglan",
                    "src/ekran/liste.py:18\nsrc/takip.py:5\n",
                    "",
                ],
                None,
                120,
            ),
            Plan(&[
                "Tamamlandı · Bağlantı açan yerleri bul",
                "Sürüyor · Listelemeyi havuza taşı",
                "Bekliyor · Kopan bağlantı için test ekle",
                "Bekliyor · Tüm testleri çalıştır",
            ]),
            Remark(
                "Bağlantı iki yerde açılıyor: takip sorgusunda ve günlük listede. İkisini de havuza taşıyorum.",
            ),
            Step(["edit", "src/takip.py", "", "", PATCH], None, 210),
            Step(["edit", "tests/test_takip.py", "", "", TESTS], None, 180),
            Step(
                ["commandExecution", "pytest -q", "pytest -q", FAILED, ""],
                Some(1),
                2_900,
            ),
            Word("Kopan bağlantıda eski kaydı gösterme."),
            Remark(
                "Bir test kaldı: bağlantı koptuğunda eski kayıt dönüyor. Kopan bağlantıyı havuzdan çıkarıyorum.",
            ),
            Step(
                [
                    "edit",
                    "src/havuz.py",
                    "",
                    "",
                    "src/havuz.py\n@@ -21,3 +21,5 @@\n     def birak(self, b):\n+        if b.koptu:\n+            return\n         self.bos.append(b)\n",
                ],
                None,
                160,
            ),
            Step(
                [
                    "commandExecution",
                    "pytest -q",
                    "pytest -q",
                    "14 passed in 2.27s\n",
                    "",
                ],
                Some(0),
                2_800,
            ),
            Plan(&[
                "Tamamlandı · Bağlantı açan yerleri bul",
                "Tamamlandı · Listelemeyi havuza taşı",
                "Tamamlandı · Kopan bağlantı için test ekle",
                "Tamamlandı · Tüm testleri çalıştır",
            ]),
            Text(
                "Listeleme ekranı da artık havuzdan bağlanıyor. 14 testin hepsi geçiyor.\n\nKopan bir bağlantı havuza geri konmuyor, bu yüzden eski kayıt gösterilmiyor. İlgili kod `src/havuz.py` içinde, `birak` işlevinde.",
            ),
        ],
    );
    id
}
fn show_last(app: &mut App) -> Task<Msg> {
    let last = app.current().docs.len() - 1;
    app.tab().show(last)
}
/// The turn as it is found after it ended: one line and the answer.
fn folded(app: &mut App) -> Task<Msg> {
    let _ = back(app);
    let _ = app.update(Msg::Page(Page::Chat));
    ended(app)
}
pub(super) fn ended(app: &mut App) -> Task<Msg> {
    codex(app);
    finish(app);
    app.update(Msg::Latest)
}
fn unfolded(app: &mut App) -> Task<Msg> {
    let id = app
        .current()
        .docs
        .last()
        .unwrap()
        .attempt
        .as_ref()
        .unwrap()
        .id;
    let _ = app.update(Msg::Expand(id, true));
    show_last(app)
}
/// Two steps opened: the command that failed and a change.
fn opened(app: &mut App) -> Task<Msg> {
    let a = app.current().docs.last().unwrap().attempt.as_ref().unwrap();
    let id = a.id;
    let find = |name: &str, n: usize| {
        let mut steps = a.steps.iter().filter(|s| s.name == name);
        steps.nth(n).unwrap().id.clone()
    };
    let (change, command) = (find("Dosya değişikliği", 0), find("Komut", 0));
    let _ = app.update(Msg::Step(id, change));
    let _ = app.update(Msg::Step(id, command));
    let further = scrollable::AbsoluteOffset { x: 0., y: -430. };
    show_last(app).chain(iced::widget::operation::scroll_by(
        crate::steady::LIST,
        further,
    ))
}
fn running(app: &mut App) -> Task<Msg> {
    begin(app, "Aynı düzeltmeyi raporlama ekranına da uygula.", 41);
    tell(
        app,
        &[
            Thought("**Raporu incelemek**\n\nRapor sorgusu günlük listeyi kullanıyor olabilir."),
            Remark("Rapor ekranının sorgularını okuyorum."),
            Step(["read", "src/ekran/rapor.py", "", "", ""], None, 40),
            Step(["read", "src/ekran/ozet.py", "", "", ""], None, 40),
            Step(["read", "src/ekran/liste.py", "", "", ""], None, 40),
            Step(["read", "src/havuz.py", "", "", ""], None, 40),
            Step(["read", "src/depo.py", "", "", ""], None, 40),
            Step(["search", "", "depo.gun", "", ""], None, 90),
            Step(
                [
                    "commandExecution",
                    "git log --oneline -5",
                    "git log --oneline -5",
                    "",
                    "",
                ],
                Some(0),
                60,
            ),
            Plan(&[
                "Tamamlandı · Sorguları bul",
                "Sürüyor · Raporu havuza taşı",
                "Bekliyor · Testleri çalıştır",
            ]),
            Remark("Rapor aynı bağlantı koduna dayanıyor. Onu da havuza taşıyorum."),
            Step(["edit", "src/ekran/rapor.py", "", "", PATCH], None, 210),
            Running("commandExecution", "pytest -q tests/test_rapor.py"),
        ],
    );
    let t = app.tab();
    let a = t.attempt().unwrap();
    let step = a.steps.last_mut().unwrap();
    step.start = Instant::now() - Duration::from_secs(12);
    app.filter();
    app.update(Msg::Latest)
}
/// Claude Code with sub-agents: one still works after the others.
fn crew(app: &mut App) -> Task<Msg> {
    let _ = app.update(Msg::Cancel);
    finish(app);
    let t = app.tab();
    t.chat.connection = huddlemux_core::connection::Connection::Claude;
    t.chat.id = None;
    t.state.model = "claude-opus-5-6".into();
    t.chat.model = Some("claude-opus-5-6".into());
    begin(
        app,
        "Üç paketi paralel incele, sonra ortak sorunları listele.",
        128,
    );
    tell(
        app,
        &[
            Thought("Paketler birbirinden bağımsız, üç alt ajan aynı anda çalışabilir."),
            Text("Üç paketi aynı anda inceletiyorum."),
            Step(["Grep", "", "TODO|FIXME", "", ""], None, 90),
        ],
    );
    let rows = [
        r#"{"number":1,"role":"Explore","title":"Ödeme paketini incele","model":"claude-haiku-5-5","status":"Tamamlandı","tokens":18400,"tools":12,"ms":48000,"history":["src/odeme dizinini okuyor","İki yinelenen doğrulama buldu"]}"#,
        r#"{"number":2,"role":"Explore","title":"Kargo paketini incele","model":"claude-haiku-5-5","status":"Çalışıyor","tokens":9100,"tools":7,"ms":61000,"history":["tests/kargo_test.py okunuyor"]}"#,
        r#"{"number":3,"role":"Explore","title":"Rapor paketini incele","model":"claude-haiku-5-5","status":"Hata","tokens":2100,"tools":1,"ms":4000,"history":[]}"#,
    ];
    let rows = rows.map(|row| {
        let row = huddlemux_core::json::parse(row.as_bytes()).unwrap();
        huddlemux_core::agents::Agent::decode(&row).unwrap()
    });
    let t = app.tab();
    t.docs.last_mut().unwrap().agents(rows.to_vec());
    let a = t.attempt().unwrap();
    (a.roster_open, a.selected) = (true, Some(1));
    tell(
        app,
        &[
            Remark("TODO işaretlerini ve paket sınırlarını taradı"),
            Step(
                [
                    "mcp__github__get_issue",
                    "",
                    "github · get_issue\n{\"id\":42}",
                    "Havuz boyutu ayarlanabilsin",
                    "",
                ],
                None,
                1_400,
            ),
            Step(
                [
                    "Bash",
                    "",
                    "curl -H 'Authorization: Bearer gizli' https://ornek.dev",
                    "",
                    "",
                ],
                Some(0),
                700,
            ),
            Text(
                "\n\nÖdeme paketi bitti: aynı doğrulama iki yerde yazılmış. Kargo paketini bekliyorum.",
            ),
        ],
    );
    app.filter();
    app.update(Msg::Latest)
}
/// A chat read from the archive: one message per record, no steps.
fn history(app: &mut App) -> Task<Msg> {
    let trace: String = (1..=30)
        .map(|n| {
            format!(
                "  File \"src/kargo/sorgu_{n:02}.py\", line {}, in getir\n",
                n * 7
            )
        })
        .collect();
    let question = format!(
        "Sunucu günlüğünde şu hata çıkıyor, nedenini bulur musun?\n\nTraceback (most recent call last):\n{trace}TimeoutError: bağlantı 3 saniyede kurulamadı"
    );
    let at = |s: &str| huddlemux_core::time::parse(s);
    let t = app.tab();
    t.busy = false;
    t.response = None;
    t.docs.clear();
    t.heights.clear();
    for (user, text, time) in [
        (true, question.as_str(), "2026-12-21T07:10:00Z"),
        (false, "Günlükteki yolu izliyorum.", "2026-12-21T07:10:20Z"),
        (
            false,
            "Hata bağlantı açılırken oluşuyor, sorgunun kendisi hızlı.",
            "2026-12-21T07:11:02Z",
        ),
        (
            false,
            "Bağlantı havuzunu ekliyorum.",
            "2026-12-21T07:12:30Z",
        ),
        (
            false,
            "Neden, her sorguda yeni bir bağlantı açılması. Sunucu yoğunken yeni bağlantı 3 saniyede kurulamıyor.\n\nBağlantıları havuzda tutan `src/havuz.py` dosyasını ekledim ve iki ekranı ona taşıdım. Testlerin hepsi geçiyor.",
            "2026-12-21T07:14:41Z",
        ),
        (
            true,
            "Havuz boyutunu nereden değiştiririm?",
            "2026-12-21T07:20:00Z",
        ),
        (
            false,
            "Ortam değişkeninden: `HAVUZ_BOYU=16`. Verilmezse 8 kullanılır.",
            "2026-12-21T07:20:09Z",
        ),
    ] {
        t.add_doc(Doc::from_message(Message {
            user,
            text: text.into(),
            at: at(time),
            ..Default::default()
        }))
    }
    app.filter();
    app.update(Msg::Latest)
}

/// A server that Claude Code left running, and what it said when its tests were done.
fn chores(app: &mut App) -> Task<Msg> {
    app.page = Page::Chat;
    let _ = crew(app);
    finish(app);
    let t = app.tab();
    t.worker = Some(crate::worker::Handle::still());
    let row = |id: &str, title: &str, minutes: u64| huddlemux_core::chores::Chore {
        since: Instant::now() - Duration::from_secs(60 * minutes),
        ends: true,
        ..huddlemux_core::chores::Chore::new(id, title)
    };
    t.left_running(vec![row("b1", "npm run dev -- --port 5173", 14)]);
    app.right = true;
    app.sample_ledger();
    app.filter();
    app.update(Msg::Latest)
}
/// Two of them, and an answer that nobody has asked for.
fn own(app: &mut App) -> Task<Msg> {
    let t = app.tab();
    let mut rows = t.chores().to_vec();
    rows.push(huddlemux_core::chores::Chore {
        since: Instant::now(),
        ends: true,
        ..huddlemux_core::chores::Chore::new(
            "b2",
            "cargo watch -x \"test --workspace -- --nocapture\"",
        )
    });
    t.left_running(rows);
    let catalog = Default::default();
    t.listen(&catalog);
    tell(
        app,
        &[Text(
            "Testler bitti: 214 test geçti, hata yok. Sunucu 5173 portunda çalışmaya devam ediyor.",
        )],
    );
    finish(app);
    app.filter();
    app.update(Msg::Latest)
}

pub(super) const SCENES: &[Scene] = &[
    scene("show-chores", chores),
    scene("show-chores-own", own),
    scene("show-story", folded),
    scene("show-story-open", unfolded),
    scene("show-story-steps", opened),
    scene("show-story-end", |app| app.update(Msg::Latest)),
    scene("show-story-live", running),
    scene("show-story-agents", crew),
    scene("show-history", history),
    scene("show-history-open", |app| {
        let line = (0..app.current().docs.len()).find(|&i| app.current().earlier(i).is_some());
        app.update(Msg::Unfold(line.unwrap()))
    }),
];
