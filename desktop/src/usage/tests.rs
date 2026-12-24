use super::{
    card::{
        FADED, Look, Outlook, Shape, about, age, even, header, moment, outlook, pace, renewal,
        row_look, unknown,
    },
    chart::{Day, dated, days, heights, top},
    history::{dollars, model_name, shares},
};
use crate::{
    app::{App, Msg, Page},
    preferences::body_width,
    testing::Window,
    theme::Ink,
};
use huddlemux_core::{
    allowance::{self, Card, Dashboard},
    connection::Profile,
    json::{Value, parse},
    model::Provider,
    time::{self, DAY},
};
use iced::Size;
use serde_json::json;

const NOW: i64 = 1_800_000_000;
const HOUR: i64 = 3600;

fn read(v: serde_json::Value, at: i64, reader: fn(&Value<'_>, i64) -> Vec<Card>) -> Vec<Card> {
    let text = v.to_string();
    reader(&parse(text.as_bytes()).expect("fixture JSON"), at)
}

/// A Codex card measured `ago` seconds before NOW whose weekly window is
/// `used` percent spent and resets `reset` seconds after NOW.
fn codex(ago: i64, used: u32, reset: i64) -> Card {
    let limits = json!({"rateLimits": {"primary": {
        "usedPercent": used, "windowDurationMins": 10080, "resetsAt": NOW + reset
    }}});
    read(limits, NOW - ago, allowance::codex).remove(0)
}

/// A Claude card whose weekly row (`used` percent) was reported three days
/// ago and whose five-hour row arrived a minute ago, merged the way the
/// Usage page merges its sources.
fn claude(used: u32) -> Card {
    let report = json!({"account_id": "fixture", "rate_limits": {"limits": [
        {"kind": "weekly_all", "percent": used, "resets_at": NOW + 4 * DAY}
    ]}});
    let event = json!({"account_id": "fixture", "rateLimitType": "five_hour",
        "utilization": 0.2, "resetsAt": NOW + 4 * HOUR});
    let old = read(report, NOW - 3 * DAY, allowance::claude_report);
    let new = read(event, NOW - 60, allowance::claude_event);
    allowance::combined(Provider::Claude, None, &[&old, &new]).remove(0)
}

fn look(card: &Card, row: usize) -> Look {
    row_look(&card.windows[row], card.at, NOW)
}

/// The age text. No-break spaces keep it on one line in a narrow card,
/// never "3g önce" / "ölçüldü".
fn aged(n: &str) -> String {
    format!("{n}\u{a0}önce\u{a0}ölçüldü")
}

fn fresh() -> Look {
    Look {
        stale: false,
        low: false,
        faded: false,
        suffix: None,
    }
}

#[test]
fn day_old_reading_keeps_its_window_but_shows_age_and_fades() {
    let card = codex(6 * DAY + 60, 13, DAY);
    // Window::stale is unchanged: the reading still describes its window.
    assert!(!card.windows[0].stale(card.at, NOW));
    assert_eq!(card.windows[0].status(card.at, NOW), "%87 kaldı");
    // The header gives the card's age, so the row does not repeat it.
    assert_eq!(header(&card, NOW), format!("Codex’ten, {}", aged("6g")));
    assert_eq!(
        look(&card, 0),
        Look {
            faded: true,
            ..fresh()
        }
    );
}

#[test]
fn age_starts_after_a_full_day() {
    assert_eq!(age(NOW - DAY, NOW), None);
    assert_eq!(age(NOW - DAY - 1, NOW), Some(aged("1g")));
    assert_eq!(age(NOW - 6 * DAY - 60, NOW), Some(aged("6g")));
    // Unknown time (a snapshot without a cache) and a clock running ahead.
    assert_eq!(age(0, NOW), None);
    assert_eq!(age(NOW + 30, NOW), None);
    let empty = allowance::snapshot(Provider::Codex, None);
    assert_eq!(header(&empty, NOW), "Henüz ölçülmedi");
    let card = codex(23 * HOUR, 13, DAY);
    assert_eq!(header(&card, NOW), "Codex’ten, 23sa önce");
    assert_eq!(look(&card, 0), fresh());
}

#[test]
fn carried_window_reports_its_own_age() {
    let card = claude(37);
    assert_eq!(card.at, NOW - 60);
    assert_eq!(card.windows[1].measured, Some(NOW - 3 * DAY));
    assert_eq!(header(&card, NOW), "Claude’un son yanıtından, 1dk önce");
    assert_eq!(look(&card, 0), fresh());
    assert_eq!(
        look(&card, 1),
        Look {
            faded: true,
            suffix: Some(aged("3g")),
            ..fresh()
        }
    );
}

#[test]
fn old_low_reading_stays_a_warning() {
    // Usage only grows within a window, so an old low reading is still low.
    let codex = codex(2 * DAY, 95, DAY);
    let expected = Look {
        low: true,
        faded: true,
        ..fresh()
    };
    assert_eq!(look(&codex, 0), expected);
    let claude = claude(93);
    assert_eq!(
        look(&claude, 1),
        Look {
            suffix: Some(aged("3g")),
            ..expected
        }
    );
}

#[test]
fn stale_rows_report_no_age() {
    let card = codex(6 * DAY, 13, -10);
    assert_eq!(card.windows[0].status(card.at, NOW), "Yeni veri bekleniyor");
    assert_eq!(
        look(&card, 0),
        Look {
            stale: true,
            ..fresh()
        }
    );
    assert_eq!(header(&card, NOW), format!("Codex’ten, {}", aged("6g")));
}

#[test]
fn decoded_cards_keep_one_age_per_reading() {
    // Card::encode writes measured = at for every row; over SSH and from
    // the dashboard cache the age must still appear only once.
    let report = Dashboard {
        at: NOW,
        cards: vec![codex(6 * DAY, 13, DAY), claude(37)],
        ..Default::default()
    };
    let cards = Dashboard::decode(report.encode().as_bytes()).unwrap().cards;
    assert_eq!(cards[0].windows[0].measured, Some(cards[0].at));
    assert_eq!(
        look(&cards[0], 0),
        Look {
            faded: true,
            ..fresh()
        }
    );
    assert_eq!(look(&cards[1], 0), fresh());
    assert_eq!(
        look(&cards[1], 1).suffix.as_deref(),
        Some(aged("3g").as_str())
    );
}

#[test]
fn faded_rows_mute_the_status_and_dim_the_gauge() {
    let c = Ink::palette(1, true);
    let dim = |color: iced::Color| color.scale_alpha(FADED);
    let tones = |look: &Look| look.tones(Provider::Codex, c);
    let own = c.chart(Provider::Codex);
    assert_eq!(tones(&fresh()), (c.fg, own));
    assert_ne!(fresh().tones(Provider::Claude, c).1, own);
    let old = Look {
        faded: true,
        ..fresh()
    };
    assert_eq!(tones(&old), (c.muted, dim(own)));
    let low = Look {
        low: true,
        ..fresh()
    };
    assert_eq!(tones(&low), (c.red, c.red));
    let old_low = Look { faded: true, ..low };
    assert_eq!(tones(&old_low), (c.red, dim(c.red)));
    let stale = Look {
        stale: true,
        ..fresh()
    };
    assert_eq!(tones(&stale).0, c.muted);
}

#[test]
fn a_reset_is_told_on_the_clock_of_the_computer() {
    let on = |zone: fn(i64) -> i64, after| {
        let _clock = time::pin(zone);
        moment(NOW + after, NOW)
    };
    // NOW is 15 January 2027, 11:00 in Turkey.
    let turkey = |after| on(|_| time::ISTANBUL, after);
    assert_eq!(turkey(2 * HOUR), "bugün 13:00");
    assert_eq!(turkey(13 * HOUR), "yarın 00:00");
    assert_eq!(turkey(4 * DAY), "19 Ocak 11:00");
    assert_eq!(
        turkey(-20 * DAY),
        "26 Aralık 2026 11:00",
        "another year is named"
    );
    // The same moment falls on another day elsewhere, and no zone is named.
    assert_eq!(on(|_| HOUR, 13 * HOUR), "bugün 22:00");
    assert_eq!(on(|_| 5 * HOUR + 1800, 13 * HOUR), "yarın 02:30");
    assert_eq!(on(|_| -5 * HOUR, 13 * HOUR), "bugün 16:00");
    // It is still yesterday there.
    assert_eq!(on(|_| -12 * HOUR, 13 * HOUR), "yarın 09:00");
}

#[test]
fn a_time_until_a_reset_has_no_empty_parts() {
    let when = |after| {
        let words = renewal(NOW + after, NOW);
        words.split(" sonra yenilenir, ").next().unwrap().to_owned()
    };
    assert_eq!(when(3 * HOUR), "3sa");
    assert_eq!(when(3 * HOUR + 59), "3sa");
    assert_eq!(when(2 * HOUR + 600), "2sa 10dk");
    assert_eq!(when(2 * DAY), "2g");
    assert_eq!(when(2 * DAY + 4 * HOUR), "2g 4sa");
    assert_eq!((when(59), when(0)), ("1dk".into(), "1dk".into()));
}

#[test]
fn an_even_use_is_told_as_a_part_of_the_window() {
    let left = |reset| even(&codex(60, 13, reset).windows[0], NOW);
    assert_eq!(left(7 * DAY), Some(100.));
    assert_eq!(left(7 * DAY / 4), Some(25.));
    // Its time is over, or it cannot be that far away.
    assert_eq!(left(-1), None);
    assert_eq!(left(8 * DAY), None);
    let mut unknown = codex(60, 13, DAY).windows[0].clone();
    unknown.reset = None;
    assert_eq!(even(&unknown, NOW), None);
    unknown.reset = Some(NOW + DAY);
    unknown.minutes = 0;
    assert_eq!(even(&unknown, NOW), None);
    // An old reading has no line, because its number is not the one of now.
    let line = |ago| {
        let card = codex(ago, 13, 7 * DAY / 4);
        pace(&card.windows[0], card.at, NOW)
    };
    assert_eq!((line(60), line(2 * DAY)), (Some(25.), None));
}

#[test]
fn it_tells_when_a_quota_ends_before_it_starts_anew() {
    let ends = |used, reset| {
        let card = codex(0, used, reset);
        outlook(&card.windows[0], card.at, NOW)
    };
    // Half in three days: the other half lasts three more, of four.
    assert_eq!(ends(50, 4 * DAY), Some(Outlook::Ends(3 * DAY)));
    // Slower than that it lasts until the window starts anew.
    assert_eq!(ends(42, 4 * DAY), Some(Outlook::Enough));
    // One hour of a week is too early to tell. Nothing used lasts for ever.
    assert_eq!(ends(20, 7 * DAY - HOUR), None);
    assert_eq!(ends(0, 4 * DAY), Some(Outlook::Enough));
    // Nothing is left, or the window is over.
    assert_eq!(ends(100, 4 * DAY), None);
    assert_eq!(ends(50, -HOUR), None);
    // An older reading counts from the time it was taken.
    let card = codex(DAY, 60, 3 * DAY);
    // Three days for 60, so 40 last two days, of which one is over.
    let then = outlook(&card.windows[0], card.at, NOW);
    assert_eq!(then, Some(Outlook::Ends(DAY)));
}

#[test]
fn a_guess_is_not_told_to_the_minute() {
    let words = [20, 58 * 60, 95 * 60, 38_000, 3 * DAY + 20 * HOUR + 900].map(about);
    assert_eq!(words, ["5dk", "1sa", "1sa 30dk", "11sa", "3g 20sa"]);
}

#[test]
fn the_quotas_take_the_room_of_the_dialog() {
    let shape = |width, height| {
        let shape = Shape::of(body_width(Size::new(width, height)) - 60.);
        (shape.beside, shape.across)
    };
    assert_eq!(shape(1920., 1080.), (true, 3));
    assert_eq!(shape(1366., 768.), (true, 2));
    // A Full HD screen at 150 %, and the smallest dialog that has a list beside it.
    assert_eq!(shape(1280., 720.), (true, 2));
    assert_eq!(shape(1100., 700.), (true, 2));
    // Too narrow for a lane of names: they stand above the gauges.
    assert_eq!(shape(760., 520.), (false, 2));
    assert_eq!(shape(480., 416.), (false, 1));
    // Two gauges in a line are never narrower than what stands below them.
    for room in 100..1500 {
        let room = room as f32;
        let shape = Shape::of(room);
        let told = if shape.beside { room - 214. } else { room };
        let gauges = shape.across as f32;
        assert!((1..=3).contains(&shape.across));
        assert!(
            shape.across == 1 || (told + 28.) / gauges - 28. >= 230.,
            "{room}"
        );
    }
}

#[test]
fn every_day_has_its_place_in_the_chart() {
    let day = |back| time::since(NOW, back);
    let daily = [
        (day(1), Provider::Claude, 5),
        (day(1), Provider::Codex, 7),
        (day(2), Provider::Claude, 0),
        (day(3), Provider::Codex, 9),
        (day(9), Provider::Codex, 1),
    ];
    let week = days(&daily, NOW, 7);
    let dates: Vec<_> = week.iter().map(|day| day.at).collect();
    assert_eq!(dates, [7, 6, 5, 4, 3, 2, 1].map(day));
    // Always in the same order, whatever the report has first.
    let today = &week[6];
    assert_eq!(
        today.parts,
        [(Provider::Codex, 7), (Provider::Claude, 5)],
        "today"
    );
    assert_eq!(today.total(), 12);
    assert_eq!((week[4].total(), week[5].total()), (9, 0));
    assert!(week[5].parts.is_empty());
    let huge = Day {
        at: 0,
        parts: vec![(Provider::Codex, u64::MAX), (Provider::Claude, 1)],
    };
    assert_eq!(huge.total(), u64::MAX);
}

#[test]
fn the_days_of_a_computer_in_another_zone_find_their_place() {
    let far = |zone: fn(i64) -> i64| {
        let _clock = time::pin(zone);
        [3, 2, 1].map(|back| (time::since(NOW, back), Provider::Codex, u64::from(back)))
    };
    // Berlin, New York and Tokyo as seen from Turkey, and Turkey itself.
    let hosts: [fn(i64) -> i64; 4] = [|_| HOUR, |_| -5 * HOUR, |_| 9 * HOUR, |_| time::ISTANBUL];
    for host in hosts {
        let daily = far(host);
        let _clock = time::pin(|_| time::ISTANBUL);
        let totals: Vec<_> = days(&daily, NOW, 3).iter().map(Day::total).collect();
        assert_eq!(totals, [3, 2, 1], "{daily:?}");
    }
}

#[test]
fn a_week_with_a_change_of_the_clock_has_seven_days() {
    // Berlin on 30 March 2027; 28 March has 23 hours.
    let _clock = time::pin(|at| if at < 1_806_195_600 { HOUR } else { 2 * HOUR });
    let now = time::parse("2027-03-30T12:00:00+02:00").unwrap();
    let daily = [1, 2, 3, 4].map(|back| {
        let at = time::since(now, back);
        (at, Provider::Claude, u64::from(back))
    });
    let week = days(&daily, now, 7);
    let totals: Vec<_> = week.iter().map(Day::total).collect();
    assert_eq!(totals, [0, 0, 0, 4, 3, 2, 1]);
    let dates: Vec<_> = week.iter().map(|day| super::day_month(day.at)).collect();
    assert_eq!(dates[4..], ["28 Mar", "29 Mar", "30 Mar"]);
}

#[test]
fn a_date_stands_under_its_own_day() {
    let week: Vec<_> = dated(7).iter().map(|part| part.named).collect();
    assert_eq!(week, (0..7).map(Some).collect::<Vec<_>>());
    assert!(dated(0).is_empty());
    for count in 8..=31 {
        let parts = dated(count);
        // The dates share the width of the columns.
        assert_eq!(parts.iter().map(|part| part.days).sum::<usize>(), count);
        assert!(parts.iter().all(|part| part.days > 0));
        let mut before = 0;
        for part in &parts {
            match part.named {
                Some(day) if part.last => assert_eq!(day, count - 1),
                Some(day) => assert_eq!(day - before, before + part.days - 1 - day),
                None => assert_eq!(before, 0, "only the first days are left out"),
            }
            before += part.days;
        }
        // Every fifth day, back from today.
        let named: Vec<_> = parts.iter().filter_map(|part| part.named).collect();
        assert!(named.windows(2).all(|two| two[1] - two[0] == 5));
        assert_eq!(parts.iter().filter(|part| part.last).count(), 1);
    }
}

#[test]
fn an_account_without_a_quota_says_why() {
    let mut card = allowance::snapshot(Provider::Codex, None);
    let never = "Henüz ölçülmedi. Kota kendiliğinden sorulur, mesaj gönderilmez.";
    assert_eq!(unknown(&card, true, NOW), never);
    card.at = NOW - 180;
    assert_eq!(
        unknown(&card, true, NOW),
        "Kota bildirmedi, 3dk önce soruldu."
    );
    card.note = "Canlı kota alınamadı.".into();
    assert_eq!(unknown(&card, true, NOW), "Canlı kota alınamadı.");
    assert_eq!(unknown(&card, false, NOW), "Bu program kotasını bildirmez.");
}

#[test]
fn the_top_line_is_a_round_number_with_a_whole_half() {
    let peaks = [
        0, 1, 3, 9, 11, 13, 101, 130, 9_100_000, 10_200_000, 24_000_000,
    ];
    let tops = [
        2, 2, 4, 10, 12, 20, 120, 150, 10_000_000, 12_000_000, 25_000_000,
    ];
    assert_eq!(peaks.map(top), tops);
    for peak in (0..5000).chain([u64::MAX / 9, u64::MAX - 1]) {
        let top = top(peak);
        assert!(top >= peak, "{peak} under {top}");
        if peak < 5000 {
            assert!(top.is_multiple_of(2), "{peak} under {top}");
            assert!(top <= peak.max(1) * 2, "{peak} under {top}");
        }
    }
    assert_eq!(top(u64::MAX), u64::MAX);
}

#[test]
fn a_column_is_as_high_as_its_day() {
    let day = |codex, claude| Day {
        at: 0,
        parts: vec![(Provider::Codex, codex), (Provider::Claude, claude)],
    };
    // 120 pixels stand for 100. The gap between the parts belongs to them.
    assert_eq!(heights(&day(50, 25), 100), [60., 28.]);
    // Even the smallest part can be seen.
    assert_eq!(heights(&day(1, 1), 1_000_000), [2., 1.]);
    let empty = Day {
        at: 0,
        parts: vec![],
    };
    assert!(heights(&empty, 100).is_empty());
}

#[test]
fn a_model_is_told_apart_from_its_assistant() {
    assert_eq!(
        model_name("Codex · gpt-6 · fast"),
        (Some(Provider::Codex), "gpt-6 · fast")
    );
    assert_eq!(
        model_name("Google Antigravity · gemini-4"),
        (Some(Provider::Acp(Profile::Antigravity)), "gemini-4")
    );
    // A program this version does not know keeps its whole name.
    assert_eq!(model_name("Yeni · model"), (None, "Yeni · model"));
}

#[test]
fn an_assistant_is_counted_over_all_its_models() {
    let model = |name: &str, total| (name.to_owned(), [0, 0, 0, 0, total]);
    let report = Dashboard {
        models: vec![
            model("Claude · opus", 4),
            model("Codex · a", 3),
            model("Codex · b", 5),
            model("OpenCode · c", 0),
            model("Yeni · model", 90),
        ],
        ..Default::default()
    };
    assert_eq!(
        shares(&report),
        [(Provider::Codex, 8), (Provider::Claude, 4)]
    );
}

#[test]
fn a_cost_is_written_with_two_places() {
    let words = [38.416, 1234.5, 0.05, 0.004].map(dollars);
    assert_eq!(words, ["38,42 $", "1.234,50 $", "0,05 $", "0,01 $’dan az"]);
}

/// The page as it is with a month of work.
fn page() -> App {
    let mut a = App::new().0;
    let _ = a.update(Msg::Page(Page::Usage));
    a.usage.report = super::sample_report(time::now(), 7);
    a.usage.loading = false;
    a
}
#[test]
fn a_program_that_is_not_here_has_no_card() {
    let mut a = page();
    let dir = a.current().chat.cwd.clone();
    let shown = |a: &App| -> Vec<Provider> { a.quota_cards().iter().map(|c| c.provider).collect() };
    let [agy, opencode] = [Profile::Antigravity, Profile::OpenCode].map(Provider::Acp);
    let empty = |provider| allowance::snapshot(provider, None);
    a.usage.report.cards = vec![empty(agy), empty(opencode)];
    // Nothing was looked for yet, so nothing is known to be missing.
    assert_eq!(shown(&a), [agy, opencode]);
    // The second one is not among the programs that were found.
    a.diagnostics = crate::probes::Probes::sample(&dir, time::now());
    assert_eq!(shown(&a), [agy]);
    let mut w = Window::new();
    let words = "Kota bilgisi Codex, Claude Code veya Antigravity kurulunca burada görünür.";
    assert!(!w.texts(&a).iter().any(|text| text == words));
    a.usage.report.cards.remove(0);
    assert!(shown(&a).is_empty());
    assert!(w.texts(&a).iter().any(|text| text == words));
    // The programs of this computer say nothing about another one.
    let mut far = page();
    far.far("Ofis", "/srv/proje".into());
    let dir = far.current().chat.cwd.clone();
    far.diagnostics = crate::probes::Probes::sample(&dir, time::now());
    far.usage.report.cards = a.usage.report.cards.clone();
    assert_eq!(shown(&far), [opencode]);
    // What it told while it was here is still worth a card.
    a.usage.report.cards[0].windows = codex(60, 13, DAY).windows;
    assert_eq!(shown(&a), [opencode]);
}
#[test]
fn the_page_explains_its_signs() {
    let mut a = page();
    a.asked = Default::default();
    let agy = Provider::Acp(Profile::Antigravity);
    a.usage.report.cards.retain(|card| card.provider != agy);
    a.usage.report.cards.push(allowance::snapshot(agy, None));
    let mut w = Window::new();
    let texts = w.texts(&a);
    let count = |texts: &[String], part: &str| texts.iter().filter(|t| t.contains(part)).count();
    assert_eq!(count(&texts, "Dik çizgi"), 1);
    // The number of an assistant over ACP stands beside its name only.
    assert_eq!(count(&texts, "ACP"), 0);
    // One without a reading has a line of its own, with the way to one.
    let line = texts.iter().position(|t| t.starts_with("Henüz ölçülmedi."));
    assert_eq!(texts[line.unwrap() - 1], "Antigravity");
    assert_eq!(texts[line.unwrap() + 1], "Bağlantıyı aç");
    // Without a gauge there is no line to explain.
    a.usage.report.cards.retain(|card| card.windows.is_empty());
    assert_eq!(count(&w.texts(&a), "Dik çizgi"), 0);
}
#[test]
fn nothing_is_said_before_it_was_counted() {
    let mut a = App::new().0;
    let _ = a.update(Msg::Page(Page::Usage));
    let mut w = Window::new();
    let texts = w.texts(&a);
    let has = |texts: &[String], part: &str| texts.iter().any(|text| text.contains(part));
    assert!(has(&texts, "Güncelleniyor…"));
    assert!(!has(&texts, "kayıt yok") && !has(&texts, "Kota bilgisi"));
    a.usage.loading = false;
    a.asked = Default::default();
    a.usage.report.at = time::now();
    let texts = w.texts(&a);
    assert!(has(&texts, "az önce güncellendi"));
    assert!(has(&texts, "kayıt yok") && has(&texts, "Kota bilgisi"));
}
#[test]
fn a_model_can_be_looked_at_alone() {
    let mut a = page();
    a.usage
        .report
        .models
        .push(("Codex · bilinmiyor".to_owned(), [0, 0, 0, 0, 12]));
    let mut w = Window::new();
    w.texts(&a);
    w.wheel(&mut a, -4000.);
    let msgs = w.clicked(&a, "GPT-6 Luna");
    let [Msg::UsageModel(name)] = &msgs[..] else {
        panic!("{} messages", msgs.len())
    };
    assert_eq!(name, "gpt-6-luna");
    assert!(w.clicked(&a, "bilinmiyor").is_empty());
    let _ = a.update(Msg::UsageModel(name.clone()));
    assert!(a.usage.loading, "it is counted anew");
    assert!(a.alone(name).is_none(), "it is alone already");
    a.usage.loading = false;
    // Its name is above the numbers now, and takes the limit away again.
    w.wheel(&mut a, 4000.);
    w.wheel(&mut a, -300.);
    let msgs = w.clicked(&a, "GPT-6 Luna");
    assert!(matches!(&msgs[..], [Msg::UsageModel(name)] if name.is_empty()));
}

#[test]
fn an_assistant_without_a_number_is_not_passed_over() {
    let (mut a, _) = App::new();
    a.page = Page::Usage;
    a.usage.owner = a.usage_owner();
    a.usage.report = Dashboard {
        at: time::now(),
        cards: vec![codex(60, 10, DAY), claude(20)],
        split: [Some(900), None, None, None],
        models: vec![("Claude · claude-opus-5-6".into(), [500, 400, 0, 0, 900])],
        ..Default::default()
    };
    let says = |a: &App, words: &str| {
        let texts = Window::new().texts(a);
        texts.iter().any(|text| text.contains(words))
    };
    // All projects are counted at first.
    assert!(a.all && says(&a, "Bu dönemde Codex kaydı yok."));
    a.all = false;
    assert!(says(&a, "Bu projede Codex kaydı yok."));
    assert!(says(&a, "Tüm projeleri göster"));
    // Whoever picks one model knows why the others are missing.
    a.usage.model = "claude-opus-5-6".into();
    assert!(!says(&a, "Codex kaydı yok"));
}

#[test]
fn remote_chat_shows_fetched_quotas_when_turn_reports_none() {
    let (mut a, _) = App::new();
    a.far("Mac", "/Users/dev/proje".into());
    let agy = Provider::Acp(Profile::Antigravity);
    a.tab().chat.connection = huddlemux_core::connection::Connection::resolve(agy, None).unwrap();
    a.tab().state.model = "gemini-4-neon".into();
    a.tab().limits_known = true;
    a.tab().limits.clear();
    let now = time::now();
    a.usage.owner = a.usage_owner();
    a.usage.report = Dashboard {
        at: now,
        cards: super::sample_cards(now),
        ..Default::default()
    };
    let shown = a.rights();
    assert!(
        shown.iter().any(|r| r.used.is_some()),
        "SSH Antigravity chat should display host quotas from usage report: {shown:?}"
    );
    assert!(a.usage.report.cards.iter().any(|c| c.provider == agy));
    // Once the SSH connection drops, stale remote quotas are hidden.
    a.tab().ssh.as_mut().unwrap().lost = true;
    assert!(a.rights().iter().all(|r| r.used.is_none()));
}
