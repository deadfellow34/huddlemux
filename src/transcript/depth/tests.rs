use super::*;

fn step(id: &str, status: &str, input: &str, output: &str) -> Tool {
    Tool {
        id: id.into(),
        kind: "Bash".into(),
        status: status.into(),
        input: input.into(),
        output: output.into(),
        duration: Some(40),
        ..Tool::default()
    }
}
fn shown(asides: Vec<Aside>, w: usize) -> Vec<String> {
    asides.iter().flat_map(|a| a.rows(w)).collect()
}

#[test]
fn a_step_shows_the_whole_command_and_what_came_back() {
    let tool = step(
        "a",
        "Tamamlandı",
        "cargo test \\\n\t--locked",
        "bir\n\n  iki\n\n",
    );
    assert_eq!(
        Aside::step(&tool, Some(40)).rows(60),
        [
            "  ✓ Bash  ·  40 ms",
            "    cargo test \\",
            "        --locked",
            "      bir",
            "",
            "        iki",
            ""
        ]
    );
    let failed = Tool {
        exit: Some(101),
        ..step("a", "failed", "false", "")
    };
    let rows = Aside::step(&failed, Some(72_000)).rows(60);
    assert_eq!(rows[0], "  × Bash  ·  1dk 12sn  ·  çıkış 101");
    let refused = Tool {
        reason: "Bu klasör dışarıda.".into(),
        ..step("a", "Reddedildi", "rm x", "")
    };
    let rows = Aside::step(&refused, None).rows(60);
    assert_eq!(rows[0], "  × Bash  ·  reddedildi");
    assert_eq!(rows[2], "    Bu klasör dışarıda.");
}
#[test]
fn a_long_output_keeps_its_end_and_says_what_is_missing() {
    let long: String = (1..=200).map(|n| format!("satır {n}\n")).collect();
    let rows = Aside::step(&step("a", "completed", "ls", &long), None).rows(60);
    assert_eq!(rows[2], "      … önceki 140 satır gösterilmedi");
    assert_eq!(rows[3], "      satır 141");
    assert_eq!(rows.len(), 3 + MOST + 1);
    // The provider had cut it before.
    let cut = format!("… Önceki çıktı kısaltıldı.\n{long}");
    let rows = Aside::step(&step("a", "completed", "ls", &cut), None).rows(60);
    assert_eq!(rows[2], "      … önceki 141 satırdan fazlası gösterilmedi");
    let rows = Aside::step(&step("a", "completed", "ls", &"x\n".repeat(MOST)), None).rows(60);
    assert_eq!(rows[2], "      x");
}
#[test]
fn a_change_shows_its_lines_and_names_only_an_unknown_file() {
    let patch = "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -3,2 +3,2 @@\n ilk\n--- eski\n+\tyeni\n--- a/b\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-x";
    let tool = |input: &str| Tool {
        kind: "Edit".into(),
        patch: patch.into(),
        ..step("a", "completed", input, "")
    };
    assert_eq!(
        Aside::step(&tool("/proje/src/a.rs"), None).rows(60)[1..],
        [
            "    /proje/src/a.rs",
            "      src/a.rs",
            "      @@ -3,2 +3,2 @@",
            "       ilk",
            "      --- eski",
            "      +    yeni",
            "      b",
            "      @@ -1,1 +0,0 @@",
            "      -x",
            ""
        ]
    );
    // One file that the step names already, as Claude Code and as Codex tell it.
    for patch in ["--- a/src/a.rs\n+++ b/src/a.rs\n@@\n+x", "src/a.rs\n@@\n+x"] {
        let rows = changed(patch, "src/a.rs");
        assert_eq!(rows, [(DIM, "@@".to_owned()), (GREEN, "+x".to_owned())]);
    }
    let many = "+x\n".repeat(MOST + 7);
    let rows = changed(&many, "");
    assert_eq!(rows.last().unwrap().1, "… 7 satır daha var");
    assert_eq!(rows.len(), MOST + 1);
    // One that was cut before it came here tells of all its lines, and one without lines too.
    let cut = "diff --git a/src/a.rs b/src/a.rs\nnew file mode 100644\nortak-count 900 3\n@@ -1,3 +1,900 @@\n-a\n+x\ndiff --git a/b.lock b/b.lock\nortak-long 70 1\n";
    let rows = changed(cut, "");
    let texts: Vec<_> = rows.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "src/a.rs",
            "@@ -1,3 +1,900 @@",
            "-a",
            "+x",
            "b.lock",
            "71 satır, burada gösterilmeyecek kadar uzun",
            "… 901 satır daha var"
        ]
    );
    let moved = "diff --git a/a.rs b/b.rs\nrename from a.rs\nrename to b.rs\nortak-count 90 3\n--- a/a.rs\n+++ b/b.rs\n@@ -1,3 +1,90 @@\n+x";
    let texts: Vec<_> = changed(moved, "").into_iter().map(|(_, t)| t).collect();
    let rest = "… 92 satır daha var";
    assert_eq!(texts, ["b.rs", "@@ -1,3 +1,90 @@", "+x", rest]);
    // A file can hold any number.
    let most = usize::MAX;
    let cut = format!("diff --git a/x b/x\nortak-count {most} 1\n");
    let rows = changed(&cut.repeat(2), "");
    assert_eq!(rows.last().unwrap().1, format!("… {most} satır daha var"));
}
#[test]
fn no_sign_of_a_foreign_text_reaches_the_terminal() {
    let evil = "a\u{1b}[2J\u{1b}]52;c;eA==\u{7}b\rc\u{9b}31m\u{202e}d\u{0}\u{8}";
    let tool = Tool {
        reason: evil.into(),
        patch: format!("--- {evil}\n+++ {evil}\n+{evil}"),
        ..step("a", "failed", evil, evil)
    };
    let mut depth = Depth::default();
    depth.think(evil, 0);
    depth.remark(evil);
    depth.step(&Tool {
        id: "b".into(),
        ..step("a", "Çalışıyor", evil, evil)
    });
    let mut rows = depth.live(80);
    depth.finish();
    rows.extend(shown(depth.take(), 80));
    rows.extend(Aside::step(&tool, None).rows(80));
    assert!(rows.len() > 12);
    for row in rows {
        assert!(
            row.chars().all(|c| !c.is_control() && c != '\u{202e}'),
            "{row:?}"
        )
    }
}
#[test]
fn every_row_fits_and_no_letter_gets_lost_at_any_width() {
    let tool = step(
        "a",
        "completed",
        "printf '%s' uzun_bir_komut_satırı_界界界 && echo tamam",
        &"0123456789".repeat(30),
    );
    let letters = |w: usize| {
        let rows = Aside::step(&tool, None).rows(w);
        assert!(rows.iter().all(|row| width(row) < w), "{w} {rows:#?}");
        rows.concat().replace(' ', "")
    };
    let wide = letters(500);
    assert!((12..200).all(|w| letters(w) == wide));
}
#[test]
fn a_thought_that_grows_is_handed_over_once_and_in_its_place() {
    let mut depth = Depth::default();
    depth.think("Önce ", 0);
    depth.think("Önce **oku**.", 0);
    assert!(depth.take().is_empty());
    assert_eq!(depth.live(60), ["  ∴ Önce oku."]);
    depth.step(&step("a", "Çalışıyor", "ls", ""));
    assert_eq!(shown(depth.take(), 60), ["  ∴ Önce oku.", ""]);
    // The next one begins where the last one ended.
    depth.think("Önce **oku**.\n\nSonra yaz.", 0);
    depth.step(&step("a", "Tamamlandı", "", "dosya"));
    depth.step(&step("a", "Tamamlandı", "", "dosya"));
    depth.think("Önce **oku**.\n\nSonra yaz.", 0);
    depth.finish();
    assert_eq!(
        shown(depth.take(), 60),
        [
            "  ∴ Sonra yaz.",
            "",
            "  ✓ Bash  ·  40 ms",
            "    ls",
            "      dosya",
            ""
        ]
    );
}
/// What Claude says in front of a call looks like a thought until all of it is there.
#[test]
fn a_thought_that_was_none_is_taken_back() {
    let (plan, both) = ("Önce oku.\n\n", "Önce oku.\n\nÜç uç daha var.\n\n");
    let mut depth = Depth::default();
    for summary in [plan, both, plan] {
        depth.think(summary, 0)
    }
    depth.step(&step("a", "Çalışıyor", "ls", ""));
    for summary in [both, plan] {
        depth.think(summary, 0)
    }
    depth.step(&step("b", "Çalışıyor", "ls", ""));
    assert_eq!(shown(depth.take(), 60), ["  ∴ Önce oku.", ""]);
    depth.think("Önce oku.\n\nSonra yaz.", 0);
    depth.end();
    assert_eq!(shown(depth.take(), 60), ["  ∴ Sonra yaz.", ""]);
}
#[test]
fn a_long_thought_is_whole_although_its_front_is_cut_off() {
    use crate::progress::{Detail, Progress};
    let mut p = Progress::new(Detail::Full);
    let mut depth = Depth::default();
    let words: Vec<_> = (0..3000).map(|n| format!("söz{n} ")).collect();
    let look = |p: &Progress, depth: &mut Depth| depth.think(&p.summary, p.summary_cut);
    for word in &words {
        p.part_delta("m", 0, word);
        look(&p, &mut depth);
    }
    // The provider repeats it as a whole.
    p.part_delta("m", 1, "Bitti.");
    look(&p, &mut depth);
    depth.end();
    look(&p, &mut depth);
    depth.finish();
    let asides = depth.take();
    assert_eq!(asides.len(), 1);
    let text = shown(asides, 90).join(" ");
    let told: Vec<_> = text.split_whitespace().collect();
    assert_eq!(told[1..told.len() - 1].len(), words.len());
    assert_eq!((told[1], told[3000]), ("söz0", "söz2999"));
    // In one piece its front is gone, and the row says so.
    p.part_delta("n", 0, &words.concat());
    look(&p, &mut depth);
    assert!(depth.thought.starts_with("… "));
    assert!(depth.thought.ends_with("söz2999 "));
}
#[test]
fn remarks_steps_and_the_plan_stand_in_the_order_they_came() {
    let mut depth = Depth::default();
    depth.remark("");
    depth.remark("Önce ");
    depth.remark("bakıyorum.");
    depth.step(&step("a", "in_progress", "ls", ""));
    depth.step(&step("b", "in_progress", "cat x", ""));
    depth.step(&step("b", "completed", "", "x"));
    depth.plan("Sürüyor · Yaz");
    depth.plan("Sürüyor · Yaz");
    assert!(depth.runs("a") && !depth.runs("b"));
    assert!(depth.live(60).join("").ends_with("  ·  ls"));
    // It was stopped, or the provider said no more about it.
    depth.finish();
    // Nobody knows how long a step took that was over when it was first told.
    depth.step(&Tool {
        duration: None,
        ..step("c", "completed", "pwd", "")
    });
    let rows = shown(depth.take(), 60);
    let rows: Vec<_> = rows.iter().filter(|r| !r.is_empty()).collect();
    assert_eq!(
        rows,
        [
            "  › Önce bakıyorum.",
            "  ✓ Bash  ·  40 ms",
            "    cat x",
            "      x",
            "  › Sürüyor · Yaz",
            "  × Bash  ·  sonucu gelmedi",
            "    ls",
            "  ✓ Bash",
            "    pwd"
        ]
    );
}
