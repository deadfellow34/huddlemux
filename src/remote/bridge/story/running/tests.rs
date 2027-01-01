use super::*;
use crate::json::{self, Value};

fn tool(id: &str, input: &str, output: &str) -> Tool {
    Tool {
        id: id.into(),
        kind: "Bash".into(),
        input: input.into(),
        output: output.into(),
        ..Default::default()
    }
}
/// The rows that a question brings, how far they go, and whether more is to come.
fn since(kept: &Kept, seen: u64, steps: Steps) -> (Vec<String>, u64, bool) {
    let row = format!("{{{}\"end\":1}}", kept.since(seen, steps).0);
    let v = json::parse(row.as_bytes()).unwrap();
    let row = |e: &Value<'_>| {
        let (n, from) = (
            e["n"].number().unwrap_or(0),
            e["from"].number().unwrap_or(0),
        );
        let (n, from): (u64, u64) = (n, from);
        let from = if from > 0 {
            format!("+{from}")
        } else {
            String::new()
        };
        let step = &e["step"];
        if step.exists() {
            let output = step["output"].text();
            return format!("{n} adım {}|{output}", step["id"].text());
        }
        let plan: Vec<_> = e["plan"].items().iter().map(Value::text).collect();
        if !plan.is_empty() {
            return format!("{n} plan {}", plan.join("|"));
        }
        let kind = ["thought", "remark"].into_iter().find(|k| e[*k].exists());
        let kind = kind.unwrap();
        format!("{n} {kind}{from} {}", e[kind].text())
    };
    let rows = v["entries"].items().iter().map(row).collect();
    (rows, v["told"].number().unwrap(), v["left"].yes())
}
fn full(kept: &Kept, seen: u64) -> (Vec<String>, u64) {
    let (rows, told, left) = since(kept, seen, Steps::Full);
    assert!(!left);
    (rows, told)
}
fn thinks(kept: &mut Kept, summary: &str, cut: usize) {
    let mut p = Progress::new(Default::default());
    (p.summary, p.summary_cut) = (summary.into(), cut);
    kept.refresh(&p)
}

#[test]
fn calls_at_the_same_time_stand_in_the_order_in_which_they_began() {
    let mut kept = Kept::default();
    kept.step(&tool("a", "make", ""));
    kept.step(&tool("b", "ls", ""));
    kept.step(&tool("a", "", "bitti"));
    let (rows, seen) = full(&kept, 0);
    assert_eq!(rows, ["0 adım a|bitti", "1 adım b|"]);
    kept.step(&tool("b", "", "x"));
    assert_eq!(full(&kept, seen).0, ["1 adım b|x"]);
}

#[test]
fn a_step_is_told_when_it_is_new_or_has_changed() {
    let mut kept = Kept::default();
    kept.step(&tool("a", "make", ""));
    let (_, seen) = full(&kept, 0);
    assert!(full(&kept, seen).0.is_empty());
    kept.step(&tool("a", "make", ""));
    assert_eq!(full(&kept, 0).1, seen, "the same again is no news");
    kept.step(&tool("a", "", "bir"));
    assert_eq!(full(&kept, seen).0, ["0 adım a|bir"]);
    // What was known of it stays.
    assert!(kept.since(0, Steps::Full).0.contains(r#""input":"make""#));
    assert!(!kept.since(0, Steps::Names).0.contains("make"));
}

#[test]
fn much_at_once_comes_in_parts_in_the_same_order() {
    let mut kept = Kept::default();
    let long = "x".repeat(8000);
    for n in 0..200 {
        kept.step(&tool(&format!("t{n}"), "", &long))
    }
    // The first ones end last.
    for n in 0..100 {
        kept.step(&tool(&format!("t{n}"), "son", ""))
    }
    let (mut order, mut seen, mut parts) = (Vec::new(), 0, 0);
    loop {
        let (rows, told, left) = since(&kept, seen, Steps::Full);
        for row in rows {
            let id = row.split(['|', ' ']).nth(2).unwrap().to_owned();
            if !order.contains(&id) {
                order.push(id)
            }
        }
        assert!(told > seen);
        (seen, parts) = (told, parts + 1);
        if !left {
            break;
        }
    }
    let ids: Vec<_> = (0..200).map(|n| format!("t{n}")).collect();
    assert!(order == ids && parts < 9, "{parts}");
    for n in 0..5000 {
        kept.step(&tool(&format!("u{n}"), "", &long))
    }
    let size = |row: &Row| match &row.part {
        Part::Step(tool) => tool.output.len(),
        _ => 0,
    };
    let size: usize = kept.rows.iter().map(size).sum();
    assert!(size <= KEPT && kept.rows.len() == ROWS);
}

#[test]
fn thoughts_and_remarks_stand_between_the_steps_and_none_is_lost() {
    let mut kept = Kept::default();
    thinks(&mut kept, "Önce bak.", 0);
    kept.step(&tool("a", "ls", ""));
    thinks(&mut kept, "Önce bak.\n\nSonra yaz.", 0);
    // Two remarks between two questions, one of them in pieces.
    for piece in ["", "Uzun ", "not.", "", "Kısa not."] {
        kept.remark(piece)
    }
    kept.step(&tool("b", "make", ""));
    let (rows, seen) = full(&kept, 0);
    assert_eq!(
        rows,
        [
            "0 thought Önce bak.",
            "1 adım a|",
            "2 thought Sonra yaz.",
            "3 remark Uzun not.",
            "4 remark Kısa not.",
            "5 adım b|"
        ]
    );
    // Of what goes on only the new part is told.
    kept.remark(" Ek.");
    thinks(&mut kept, "Önce bak.\n\nSonra yaz. Ş", 0);
    let (rows, seen) = full(&kept, seen);
    assert_eq!(rows, ["4 remark+10  Ek.", "6 thought Ş"]);
    thinks(&mut kept, "yaz. Şimdi", 17);
    assert_eq!(full(&kept, seen).0, ["6 thought+2 imdi"]);
    // More of the answer lies between two thoughts.
    kept.said(40);
    thinks(&mut kept, "yaz. Şimdi. Sonuç", 17);
    let row = kept.since(seen, Steps::Full).0;
    assert!(
        row.contains(r#""n":7,"after":40,"from":0,"thought":". Sonuç""#),
        "{row}"
    );
}

#[test]
fn a_thought_that_is_written_anew_is_told_as_a_whole() {
    let mut kept = Kept::default();
    thinks(&mut kept, "Taslak hal", 0);
    let (_, seen) = full(&kept, 0);
    thinks(&mut kept, "Son hali budur", 0);
    assert_eq!(full(&kept, seen).0, ["0 thought Son hali budur"]);
}

/// What Claude says in front of a call looks like a thought until all of it is there.
#[test]
fn a_thought_that_was_none_is_taken_back() {
    let mut kept = Kept::default();
    let (plan, both) = ("Önce bak.\n\n", "Önce bak.\n\nÜç uç daha var.\n\n");
    for summary in [plan, both, plan] {
        thinks(&mut kept, summary, 0)
    }
    assert_eq!(full(&kept, 0).0, ["0 thought Önce bak.\n\n"]);
    // Behind a step it had a row of its own.
    kept.step(&tool("a", "ls", ""));
    for summary in [both, plan] {
        thinks(&mut kept, summary, 0)
    }
    let rows = ["0 thought Önce bak.\n\n", "1 adım a|", "2 thought "];
    assert_eq!(full(&kept, 0).0, rows);
    thinks(&mut kept, "Önce bak.\n\nSonra yaz.", 0);
    assert_eq!(full(&kept, 0).0.last().unwrap(), "2 thought Sonra yaz.");
}

#[test]
fn the_plan_is_whole_for_a_window_that_shows_the_steps() {
    let mut kept = Kept::default();
    kept.plan(&[]);
    let rows = [
        "Bekliyor · DB_PASSWORD=$X ile bağlan".to_owned(),
        "Bekliyor · Test".into(),
    ];
    kept.plan(&rows);
    let (told, seen) = full(&kept, 0);
    assert_eq!(
        told,
        ["0 plan Bekliyor · DB_PASSWORD=$X ile bağlan|Bekliyor · Test"]
    );
    kept.plan(&rows);
    assert!(full(&kept, seen).0.is_empty());
    kept.plan(&rows[1..]);
    assert_eq!(full(&kept, seen).0, ["0 plan Bekliyor · Test"]);
    kept.plan(&rows);
    assert!(!kept.since(0, Steps::Names).0.contains("PASSWORD"));
}
