//! The states of the project that were kept after each answer: a list of them, what changed
//! between two, and the way back for a single file.
use super::prelude::*;
use crate::suite::history::{Action, State, msg};
use huddlemux_core::time;
use iced::widget::column;
use serde_json::{Value, json};

/// The host sends the changed files of two points in parts of this size, and those of one.
const RANGE: u64 = 30;
const FILES: u64 = 50;
const DAYS: [(&str, u64); 6] = [
    ("1 gün", 1),
    ("3 gün", 3),
    ("7 gün", 7),
    ("14 gün", 14),
    ("30 gün", 30),
    ("90 gün", 90),
];
const SPACE: [(&str, u64); 5] = [
    ("250 MB", 250),
    ("500 MB", 500),
    ("1 GB", 1024),
    ("2 GB", 2048),
    ("5 GB", 5120),
];

/// The list and what can be asked for now.
#[derive(Clone, Copy)]
struct Seen<'a> {
    h: &'a State,
    writes: bool,
    c: Ink,
}
impl Seen<'_> {
    fn act(&self, request: Value) -> Option<Msg> {
        self.writes
            .then(|| msg(Action::Apply(self.h.key.clone(), request)))
    }
    /// The list of all points, also when nothing may be written.
    fn home(&self) -> Msg {
        self.act(json!({"action":"status"}))
            .unwrap_or_else(|| msg(Action::Open))
    }
}
fn stamp(at: i64) -> String {
    format!("{} {}", time::calendar(at), time::clock(at))
}

impl App {
    pub(in crate::suite) fn history_page(&self, c: Ink) -> Page<'_> {
        let h = &self.extra.suite.history;
        let here = self.profile_key() == h.key;
        let writes = self.may_work() && !h.busy && here;
        let seen = Seen { h, writes, c };
        let page = |body| Page::new(body).refresh(msg(Action::Open), h.busy);
        if !h.error.is_empty() {
            let again = press_small("Yeniden dene", Look::Outline, Some(msg(Action::Open)));
            return page(column![trouble(h.error.as_str(), Some(again), c)]);
        }
        if !here || !h.status["enabled"].is_boolean() {
            return page(column![waits("Kayıtlar okunuyor…", c)]);
        }
        let review = &h.status["review"];
        if review["range"].is_array() {
            return match review["name"].as_str().filter(|name| !name.is_empty()) {
                Some(name) => between_file(name, self.tool_room(), seen),
                None => self.between(seen),
            };
        }
        if review["files"].is_array() {
            return point_files(seen);
        }
        if review["preview"].is_string() {
            return undo(seen);
        }
        let points = self.history_points(seen);
        let clears = h.status["points"].as_array().is_some_and(|p| !p.is_empty());
        let page = page(column![told_last(seen), points, keeping(self, seen)]);
        match (clears, h.confirm) {
            (false, _) => page,
            (true, false) => page.action(press(
                "Geçmişi temizle",
                Look::Remove,
                writes.then(|| msg(Action::Confirm)),
            )),
            (true, true) => {
                let clear = seen.act(json!({"action":"clear","confirmed":true}));
                page.action(press("Vazgeç", Look::Plain, Some(msg(Action::Confirm))))
                    .action(press("Sabitlenmeyenleri sil", Look::Danger, clear))
            }
        }
    }

    fn history_points<'a>(&'a self, seen: Seen<'a>) -> El<'a> {
        let (h, c) = (seen.h, seen.c);
        let points = h.status["points"].as_array().map_or(&[][..], Vec::as_slice);
        if points.is_empty() {
            let words = match h.status["enabled"] == true {
                true => "Henüz kayıt yok. İlki, sonraki yanıttan sonra gelir.",
                false => {
                    "Kayıt kapalı. Açarsan her yanıttan sonra projenin hali saklanır ve istediğin dosyayı geri alırsın."
                }
            };
            return nothing("clock", words, None, c);
        }
        let compares = points.len() >= 2 && self.supports_history_range();
        let words = match (&h.anchor, compares) {
            (Some(_), _) => "Şimdi karşılaştırılacak ikinci kaydı seç.",
            (None, false) if points.len() >= 2 => {
                "Kayıtları karşılaştırmak için uzak bilgisayardaki Huddlemux’u güncelle."
            }
            _ => {
                "Bir kaydı aç: içindeki dosyaları tek tek geri alabilir veya hepsini ayrı bir klasöre çıkarabilirsin."
            }
        };
        let rows = points.iter().map(|p| point(p, compares, seen));
        let list = part("Kayıtlar", Some(count(points.len(), c)), rows, c);
        column![hint(words, c), list].spacing(10).into()
    }

    /// What changed from one point to another.
    fn between<'a>(&'a self, seen: Seen<'a>) -> Page<'a> {
        let (c, r) = (seen.c, &seen.h.status["review"]);
        let at = |key: &str| r[key].as_i64().unwrap_or_default();
        let number = |key: &str| r[key].as_u64().unwrap_or_default();
        let (total, offset) = (number("total"), number("offset"));
        let title = format!("{} → {}", stamp(at("from")), stamp(at("to")));
        let gaps = number("omitted") != 0 || seen.h.status["enabled"] != true;
        let gaps = gaps.then(|| {
            let words = "Bazı değişiklikler kaydedilmemiş. Yalnızca kayıtlı olan farklar görünür.";
            told("warn", c.gold, words, None, c)
        });
        let rows = r["rows"].as_array().into_iter().flatten();
        let rows: Vec<_> = rows.map(|row| changed(row, offset, seen)).collect();
        let list = match rows.is_empty() {
            true => nothing("check", "Bu iki kayıt arasında fark yok.", None, c),
            false => {
                let known = total.saturating_sub(number("unknown"));
                part("Değişen dosyalar", Some(count(known as usize, c)), rows, c)
            }
        };
        let go = |to: u64| seen.act(compare(r, to, ""));
        let pages = (total > RANGE).then(|| {
            let before = (offset > 0)
                .then(|| go(offset.saturating_sub(RANGE)))
                .flatten();
            let after = (offset + RANGE < total)
                .then(|| go(offset + RANGE))
                .flatten();
            pager(offset..offset + RANGE, total, before, after, c)
        });
        let checks = self.range_checks(at("from"), at("to"), c);
        Page::new(column![gaps, list, pages, checks]).part(title, msg(Action::Open))
    }
}

/// What the last step has to say: where files were put, or what is in the way.
fn told_last<'a>(seen: Seen<'a>) -> Option<El<'a>> {
    let (s, c) = (&seen.h.status, seen.c);
    let words = |key: &str| s[key].as_str().filter(|words| !words.is_empty());
    let warning = words("warning").map(|words| told("warn", c.gold, words, None, c));
    let output = words("output").map(|words| {
        let copy = Some(Msg::CopyText(words.to_owned()));
        let copy = press_small("Kopyala", Look::Outline, copy);
        told("check", c.success, words, Some(copy), c)
    });
    (warning.is_some() || output.is_some()).then(|| column![output, warning].spacing(8).into())
}
/// Whether states are kept, how long, and how much space they may take.
fn keeping<'a>(app: &App, seen: Seen<'a>) -> El<'a> {
    let (h, c) = (seen.h, seen.c);
    let s = &h.status;
    let on = s["enabled"] == true;
    let turn = seen.act(json!({"action":"recording","enabled":!on}));
    let turn = match turn {
        Some(turn) => switch(on, turn, c),
        None => crate::kit::still(on, c),
    };
    let record = setting(
        "Her yanıttan sonra kaydet",
        "Kayıtlar projenin bulunduğu bilgisayarda kalır. Kapatmak eskileri silmez.",
        turn,
        c,
    );
    let days = s["days"].as_u64().unwrap_or(14);
    let space = s["limit"].as_u64().unwrap_or(1024).max(1);
    let used = s["used"].as_u64().unwrap_or_default();
    let all = space.saturating_mul(1 << 20);
    let bar = crate::details::gauge(used as f64 * 100. / all as f64, c.mint, c.edge);
    let bar = setting(
        "Kullanılan yer",
        format!("{} / {}", size(used), size(all)),
        container(bar).width(180),
        c,
    );
    let limits = match app.current().ssh.is_some() {
        true => vec![
            fact(
                "Saklama süresi",
                crate::lang::say(&format!("{days} gün")),
                c,
            ),
            hint(
                "Süreyi ve yeri o bilgisayardaki Huddlemux’tan değiştirebilirsin.",
                c,
            ),
        ],
        false => limits(days, space, on, seen),
    };
    let rows = [record, bar].into_iter().chain(limits);
    let ask = h.limits.as_ref().map(|request| {
        let words = "Yeni sınırlar bu bilgisayardaki tüm projeler için geçerli olur. Sığmayan eski kayıtlar silinir, sabitlediklerin kalır.";
        let ways = row![
            press_small("Vazgeç", Look::Plain, Some(msg(Action::Open))),
            press_small("Uygula", Look::Danger, seen.act(request.clone()))
        ];
        told("warn", c.gold, words, Some(ways.spacing(6).into()), c)
    });
    column![part("Saklama", None, rows, c), ask]
        .spacing(10)
        .into()
}
fn limits<'a>(days: u64, space: u64, on: bool, seen: Seen<'a>) -> Vec<El<'a>> {
    let c = seen.c;
    // What was picked and waits for a yes is shown as chosen.
    let next = |key: &str, now: u64| {
        let next = seen.h.limits.as_ref().and_then(|l| l[key].as_u64());
        next.unwrap_or(now)
    };
    let (days, space) = (next("days", days), next("limit", space));
    let set = |days: u64, space: u64| {
        let request =
            json!({"action":"configure","enabled":on,"days":days,"limit":space,"confirmed":true});
        msg(Action::Apply(seen.h.key.clone(), request))
    };
    let long = DAYS.map(|(title, n)| (title, n == days, set(n, space)));
    let much = SPACE.map(|(title, n)| (title, n == space, set(days, n)));
    vec![
        setting("Saklama süresi", "", segmented(long, c), c),
        setting("En çok yer", "", segmented(much, c), c),
    ]
}
fn point<'a>(p: &Value, compares: bool, seen: Seen<'a>) -> El<'a> {
    let (h, c) = (seen.h, seen.c);
    let id = p["id"].as_str().unwrap_or_default();
    let pinned = p["pinned"] == true;
    let left = p["omitted"].as_u64().unwrap_or_default();
    let mut note = format!(
        "{} dosya değişti",
        p["changed"].as_u64().unwrap_or_default()
    );
    if left > 0 {
        note = format!("{note} · {left} dosya kaydedilmedi")
    }
    let chosen = h.anchor.as_deref() == Some(id);
    let pick = seen
        .writes
        .then(|| msg(Action::Anchor(h.key.clone(), id.into())));
    let pick = compares.then(|| match (chosen, h.anchor.is_some()) {
        (true, _) => press_small("Seçildi", Look::Primary, pick),
        (false, true) => press_small("Bununla karşılaştır", Look::Outline, pick),
        (false, false) => press_small("Karşılaştır", Look::Plain, pick),
    });
    let open = seen.act(json!({"action":"files","item_id":id}));
    let (sign, tone) = if pinned {
        ("pin", c.gold)
    } else {
        ("clock", c.muted)
    };
    let at = stamp(p["at"].as_i64().unwrap_or_default());
    Item::own(crate::lang::say(&at))
        .sign(sign, tone)
        .note(note, c)
        .maybe(pick)
        .opens(open)
        .view(c)
}

fn compare(r: &Value, offset: u64, name: &str) -> Value {
    json!({"action":"compare","item_id":r["range"][0],"other":r["range"][1],"offset":offset,"name":name})
}
fn changed<'a>(row: &Value, offset: u64, seen: Seen<'a>) -> El<'a> {
    let c = seen.c;
    let name = row[0].as_str().unwrap_or_default();
    let item = Item::code(name);
    let (sign, words, tone) = match row[1].as_str() {
        Some("added") => ("plus", "Yeni", c.success),
        Some("removed") => ("minus", "Silindi", c.red),
        Some("modified") => ("write", "Değişti", c.muted),
        _ => {
            return item
                .sign("warn", c.gold)
                .state("Kaydı eksik", c.gold)
                .view(c);
        }
    };
    let open = seen.act(compare(&seen.h.status["review"], offset, name));
    item.sign(sign, tone)
        .state(words, tone)
        .act(press_small("Farkı gör", Look::Outline, open))
        .view(c)
}
fn between_file<'a>(name: &str, room: f32, seen: Seen<'a>) -> Page<'a> {
    let (h, c) = (seen.h, seen.c);
    let r = &h.status["review"];
    let body = match r["patch"].as_str() {
        Some("") => {
            let words = "Metin aynı. Yalnızca dosyanın izni veya satır sonları değişmiş olabilir.";
            nothing("file", words, None, c)
        }
        Some(patch) if h.files.is_empty() => changes(patch, c),
        Some(_) => crate::diff::cards(&h.files, room, 600, false, c),
        None => {
            let words = "Bu dosya burada gösterilemiyor: metin değil, çok büyük veya kaydı eksik.";
            nothing("file", words, None, c)
        }
    };
    let more = (r["more"] == true).then(|| hint("Fark uzun, yalnızca başı görünüyor.", c));
    let offset = r["offset"].as_u64().unwrap_or_default();
    let back = seen.act(compare(r, offset, ""));
    let back = back.unwrap_or_else(|| msg(Action::Open));
    Page::new(column![body, more]).part(name, back)
}

/// The files of one point, each with a way back, and what can be done with all of them.
fn point_files<'a>(seen: Seen<'a>) -> Page<'a> {
    let (h, c) = (seen.h, seen.c);
    let r = &h.status["review"];
    let id = r["id"].as_str().unwrap_or_default();
    let of = |p: &&Value| p["id"] == id;
    let point = h.status["points"]
        .as_array()
        .and_then(|all| all.iter().find(of));
    let at = point.and_then(|p| p["at"].as_i64());
    let title = at.map_or_else(|| crate::lang::say("Kayıt").into_owned(), stamp);
    let go = |offset: u64, query: &str| {
        seen.act(json!({"action":"files","item_id":id,"offset":offset,"query":query}))
    };
    let mut find = field("Dosya ara", &h.query).on_input(|q| msg(Action::Query(q)));
    if let Some(go) = go(0, &h.query) {
        find = find.on_submit(go)
    }
    let files = r["files"].as_array().map_or(&[][..], Vec::as_slice);
    let total = r["total"].as_u64().unwrap_or_default();
    let rows = files.iter().map(|name| {
        let look = seen.act(json!({"action":"undo","item_id":id,"name":name}));
        Item::code(name.as_str().unwrap_or_default())
            .sign("file", c.muted)
            .act(press_small("Geri al…", Look::Outline, look))
            .view(c)
    });
    let list = match files.is_empty() {
        true => nothing("file", "Bu kayıtta geri alınabilecek dosya yok.", None, c),
        false => part(
            "Bu yanıtın değiştirdiği dosyalar",
            Some(count(total as usize, c)),
            rows,
            c,
        ),
    };
    let pages = (total > FILES).then(|| {
        let before = (h.offset > 0)
            .then(|| go(h.offset.saturating_sub(FILES), &h.applied))
            .flatten();
        let after = (h.offset + FILES < total)
            .then(|| go(h.offset + FILES, &h.applied))
            .flatten();
        pager(h.offset..h.offset + FILES, total, before, after, c)
    });
    let pinned = point.is_some_and(|p| p["pinned"] == true);
    let pin = seen.act(json!({"action":"pin","item_id":id,"pinned":!pinned}));
    let words = match pinned {
        true => "Sabitlemeyi kaldır",
        false => "Sabitle",
    };
    let pin = press(words, Look::Raised, pin);
    let out = seen.act(json!({"action":"extract","item_id":id}));
    Page::new(column![list, pages])
        .top(crate::kit::searching(find, c))
        .part(title, seen.home())
        .action(pin)
        .action(press("Ayrı klasöre çıkar", Look::Primary, out))
}

/// The lines that go back, before they do.
fn undo<'a>(seen: Seen<'a>) -> Page<'a> {
    let (h, c) = (seen.h, seen.c);
    let r = &h.status["review"];
    let (id, name) = (&r["id"], &r["name"]);
    let conflict = r["confirm"].as_str() == Some("");
    let single = r["block"].is_number();
    let preview = r["preview"].as_str().unwrap_or_default();
    let blocks = split(preview);
    let several = blocks.len() > 1;
    let conflict_words = conflict.then(|| {
        let words = "Dosya bu kayıttan sonra yeniden değişmiş. Geri alınacak bölümü seç.";
        told("warn", c.gold, words, None, c)
    });
    let list = blocks.into_iter().enumerate().map(|(i, lines)| {
        let pick = seen.act(json!({"action":"undo","item_id":id,"name":name,"block":i}));
        let pick = (several && !single)
            .then(|| press_small("Yalnızca bunu geri al…", Look::Outline, pick));
        let title = match several {
            true => format!("Bölüm {}", i + 1),
            false => "Geri alınacak satırlar".into(),
        };
        let head = row![container(crate::kit::heading(title, c)).width(Fill), pick];
        column![head.align_y(Center), changes(&lines, c)]
            .spacing(8)
            .into()
    });
    let list = Column::with_children(list).spacing(14);
    let words = hint("Kırmızı satırlar dosyadan çıkar, yeşiller geri gelir.", c);
    let go =
        json!({"action":"undo","item_id":id,"name":name,"block":r["block"],"confirm":r["confirm"]});
    let go = seen.act(go).filter(|_| !conflict);
    let back = json!({"action":"files","item_id":id,"offset":h.offset,"query":h.applied});
    let title = if single {
        "Bu bölümü geri al"
    } else {
        "Dosyayı geri al"
    };
    Page::new(column![conflict_words, words, list])
        .part(
            name.as_str().unwrap_or_default(),
            seen.act(back).unwrap_or_else(|| seen.home()),
        )
        .action(press(title, Look::Primary, go))
}
/// The parts of a preview without the marks between them.
fn split(preview: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for line in preview.lines() {
        if line.starts_with("@@ #") {
            all.push(String::new());
            continue;
        }
        if all.is_empty() {
            all.push(String::new())
        }
        if let Some(last) = all.last_mut() {
            last.push_str(line);
            last.push('\n')
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_between_the_parts_of_a_preview_are_not_shown() {
        let parts = split("@@ #1 @@\n-a\n+b\n@@ #2 @@\n-c\n");
        assert_eq!(parts, ["-a\n+b\n", "-c\n"]);
        assert_eq!(split("yalnızca bilgi"), ["yalnızca bilgi\n"]);
    }
}
