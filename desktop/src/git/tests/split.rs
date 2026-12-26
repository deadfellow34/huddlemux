//! Only some blocks of a file go into a commit.
use super::*;

const NAME: &str = "uzun.txt";
fn text(own: [&str; 3]) -> String {
    let gap = "aynı\n".repeat(12);
    own.map(|own| format!("{gap}{own}\n")).concat()
}
/// The page with a file that has changed in three places, and a second one.
fn page(p: &Project) -> App {
    p.write(NAME, &text(["bir", "iki", "üç"]));
    p.commit("uzun");
    p.write(NAME, &text(["BİR", "İKİ", "ÜÇ"]));
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Open(NAME.into()));
    a
}
fn blocks(a: &App) -> usize {
    let own = |call: &Call| matches!(call, Call::TickBlock(_));
    deeds(a).iter().filter(|call| own(call)).count()
}

#[test]
fn a_block_that_is_not_ticked_stays_out_of_the_commit() {
    let p = Project::new();
    let mut a = page(&p);
    assert_eq!(blocks(&a), 3);
    send(&mut a, Call::TickBlock(1));
    assert!(sees(&a, "2/3 blok"));
    say(&mut a, "Baş ve son");
    send(&mut a, Call::Save);
    assert!(!last(&a).1, "{}", last(&a).0);
    let held = text(["BİR", "iki", "ÜÇ"]);
    assert_eq!(p.git(&["show", &format!("HEAD:{NAME}")]), held.trim_end());
    assert_eq!(p.read(NAME), text(["BİR", "İKİ", "ÜÇ"]));
    // What was left out stays out, until somebody ticks it.
    assert_eq!(paths(&a), [NAME]);
    assert!(repo(&a).splits.is_empty() && !repo(&a).takes(NAME));
    // A single block needs no box of its own.
    assert_eq!(blocks(&a), 0);
}

#[test]
fn the_box_of_the_file_and_those_of_its_blocks_agree() {
    let p = Project::new();
    let mut a = page(&p);
    for block in 0..3 {
        send(&mut a, Call::TickBlock(block));
    }
    assert!(!repo(&a).takes(NAME) && repo(&a).splits.is_empty());
    send(&mut a, Call::TickBlock(2));
    assert!(sees(&a, "1/3 blok"));
    // Only some of it would go, so a press takes the rest as well.
    send(&mut a, Call::Tick(NAME.into()));
    assert!(repo(&a).takes(NAME) && repo(&a).splits.is_empty());
    send(&mut a, Call::TickBlock(0));
    send(&mut a, Call::TickAll);
    assert!(repo(&a).splits.is_empty());
    send(&mut a, Call::TickBlock(0));
    send(&mut a, Call::TickBlock(0));
    assert!(repo(&a).splits.is_empty() && repo(&a).takes(NAME));
}

#[test]
fn a_file_that_changes_loses_the_choice_of_its_blocks() {
    let p = Project::new();
    let mut a = page(&p);
    send(&mut a, Call::TickBlock(0));
    p.write(NAME, &text(["BİR", "İKİ", "dört"]));
    // Nobody has looked since.
    say(&mut a, "Parça");
    let head = p.git(&["rev-parse", "HEAD"]);
    send(&mut a, Call::Save);
    assert!(last(&a).1 && last(&a).0.contains("seçtikten sonra değişti"));
    assert_eq!(p.git(&["rev-parse", "HEAD"]), head);
    assert!(repo(&a).splits.is_empty() && !repo(&a).takes(NAME));
    assert!(sees(&a, "Commit’e girecek bloklarını yeniden seç."));
}

#[test]
fn ticked_files_do_not_go_back_while_one_is_ticked_in_part() {
    let p = Project::new();
    let mut a = page(&p);
    a.records = crate::touched::Records::at(&p.base.join("kayıt"));
    send(&mut a, Call::TickBlock(0));
    assert!(a.wish_fails(wishes::THROW).is_some());
    send(&mut a, Call::Throw(None));
    assert!(last(&a).1 && !a.git_asks());
    // The file alone still can, all of it.
    send(&mut a, Call::Throw(Some(NAME.into())));
    assert!(a.git_asks());
}
