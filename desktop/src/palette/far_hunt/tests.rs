use super::*;
use crate::testing::Window;

fn app(feature: bool) -> App {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    a.page = crate::app::Page::Chat;
    a.far_others();
    if feature {
        for link in a.ssh.links.values_mut() {
            link.features.push(search::FEATURE.into())
        }
    }
    a
}
fn open(a: &mut App, typed: &str) {
    let _ = a.palette_event(Move::Open(Level::Chats, typed.into()));
}
fn hit(n: u64, session: &str, text: &str) -> Value {
    json!({"n":n,"project":"kargo","dir":"/home/deniz/projeler/kargo-takip","provider":"claude",
        "session":session,"title":format!("Sohbet {n}"),"last":100 - n as i64,"at":90 - n as i64,
        "user":true,"text":text})
}
/// The next answer of the computer to the search that is open.
fn told(a: &mut App, v: Value) -> bool {
    let job = a.palette.far.as_ref().unwrap().job.clone();
    let round = job.read("k".into(), &v);
    let _ = a.palette_event(Move::FarHunted(Trail(job), round));
    a.palette.hunting()
}
fn titles(a: &App) -> Vec<&str> {
    let hits = a.palette.items.iter().filter(|i| i.head == HEAD);
    hits.map(|i| i.title.as_str()).collect()
}

#[test]
fn what_the_other_computer_finds_is_shown_as_it_comes_newest_first() {
    let mut a = app(true);
    open(&mut a, "liman");
    assert!(a.palette.hunting());
    let more = json!({"hits":[hit(4, "k2", "LİMAN nerede?")],"done":5,"failed":0,"more":true});
    assert!(told(&mut a, more));
    assert_eq!(titles(&a), ["Sohbet 4"]);
    let last = json!({"hits":[hit(2, "yeni", "Eski limanı çiz")],"done":9,"failed":0,"more":false});
    assert!(!told(&mut a, last));
    assert_eq!(titles(&a), ["Sohbet 2", "Sohbet 4"]);
    let first = &a.palette.items[0];
    assert_eq!(first.note, "kargo-takip");
    let quote = first.quote.as_ref().unwrap();
    assert_eq!(quote.text, "Sen: Eski limanı çiz");
    assert_eq!(&quote.text[quote.at.clone()], "liman");
    let texts = Window::new().texts(&a);
    assert!(texts.iter().any(|t| t.contains("Ofis 9/9")), "{texts:?}");
}
#[test]
fn an_answer_that_makes_no_sense_is_counted_and_not_shown() {
    let mut a = app(true);
    open(&mut a, "liman");
    let mut foreign = hit(1, "../../x", "liman");
    let without = hit(2, "k2", "başka bir şey");
    let unknown = json!({"n":3,"provider":"yok"});
    foreign["project"] = json!("kargo");
    let v = json!({"hits":[foreign, without, unknown],"done":3,"failed":1,"more":false});
    told(&mut a, v);
    assert_eq!(titles(&a), [""; 0]);
    let row = a
        .palette
        .items
        .iter()
        .find(|i| i.id == "retry-hunt")
        .unwrap();
    assert!(row.note.starts_with("4 "), "{}", row.note);
    let job = &a.palette.far.as_ref().unwrap().job;
    assert!(job.read("k".into(), &json!({"hits":7})).is_err());
    assert!(Job::begin(&json!({"hunt":"a b","total":3})).is_err());
}
#[test]
fn other_words_end_the_search_before_and_its_answers_are_dropped() {
    let mut a = app(true);
    open(&mut a, "liman");
    let old = a.palette.far.as_ref().unwrap().job.clone();
    let _ = a.palette_event(Move::Typed("limanda".into()));
    assert!(old.over.load(Ordering::Relaxed) && a.palette.hunting());
    let v = json!({"hits":[hit(1, "k1", "limanda")],"done":1,"failed":0,"more":true});
    let round = old.read("k".into(), &v);
    let _ = a.palette_event(Move::FarHunted(Trail(old), round));
    assert_eq!(titles(&a), [""; 0]);
    let job = a.palette.far.as_ref().unwrap().job.clone();
    a.close_popup();
    assert!(job.over.load(Ordering::Relaxed));
    // One letter fits to nearly every chat.
    open(&mut a, "l");
    assert!(a.palette.far.is_none());
}
#[test]
fn a_broken_line_leaves_what_was_found_and_a_way_to_go_on() {
    let mut a = app(true);
    open(&mut a, "liman");
    told(
        &mut a,
        json!({"hits":[hit(1, "k1", "liman")],"done":1,"failed":0,"more":true}),
    );
    let job = a.palette.far.as_ref().unwrap().job.clone();
    let _ = a.palette_event(Move::FarHunted(Trail(job), Err("weg".into())));
    assert!(!a.palette.hunting());
    assert_eq!(titles(&a), ["Sohbet 1",]);
    assert!(a.palette.items.iter().any(|i| i.id == "retry-hunt"));
    let _ = a.palette_event(Move::RetryHunt);
    assert!(a.palette.hunting());
}
#[test]
fn an_older_huddlemux_says_that_it_needs_an_update() {
    let mut a = app(false);
    open(&mut a, "liman");
    assert!(a.palette.far.is_none());
    let row = a
        .palette
        .items
        .iter()
        .find(|i| i.id == "ssh-behind")
        .unwrap();
    assert!(matches!(
        row.go,
        Go::Not("Uzak bilgisayardaki Huddlemux’u güncelle")
    ));
    let mut a = app(true);
    open(&mut a, "liman");
    assert!(!a.palette.items.iter().any(|i| i.id.starts_with("ssh-")));
}
