use super::*;
use crate::{apart::all::Ask, app::SettingsTab};

fn page(a: &mut App) {
    send(a, Msg::Preferences(SettingsTab::Copies));
}
fn made(p: &Project, words: &str) -> PathBuf {
    let copy = copy::make(&p.dir, words, false, &[], &AtomicBool::new(false));
    copy.unwrap().dir
}

#[test]
fn every_copy_is_listed_with_what_it_holds() {
    let p = Project::new();
    let (bir, iki) = (made(&p, "bir"), made(&p, "iki"));
    std::fs::write(iki.join("a.txt"), "yarım\n").unwrap();
    let mut a = app(&p);
    a.library = library(vec![row(&bir, "Kargo listesi", 5), row(&bir, "Eski", 2)]);
    page(&mut a);
    for words in [
        "2 kopya, toplam",
        "bir dalı",
        "Temiz",
        "Kargo listesi ve 1 sohbet daha",
        "iki dalı",
        "1 dosya commit edilmedi",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    assert!(a.home_of(&iki) == p.dir);
}
#[test]
fn a_copy_goes_from_the_list_after_a_question() {
    let p = Project::new();
    let (bir, iki) = (made(&p, "bir"), made(&p, "iki"));
    std::fs::write(iki.join("a.txt"), "yarım\n").unwrap();
    let mut a = app(&p);
    page(&mut a);
    // Work that no commit has keeps its copy.
    send(&mut a, Ask::Clear(iki.clone()));
    assert!(sees(&a, "commit edilmemiş iş var"));
    send(&mut a, Ask::Answer(true));
    assert!(iki.is_dir());
    send(&mut a, Ask::Clear(bir.clone()));
    assert!(sees(&a, "Bu kopya kaldırılsın mı?") && sees(&a, "bir dalı projede kalır."));
    // Escape says no before it closes the settings.
    let _ = a.update(Msg::Escape);
    assert!(a.settings_open() && !sees(&a, "Bu kopya kaldırılsın mı?") && bir.is_dir());
    send(&mut a, Ask::Clear(bir.clone()));
    send(&mut a, Ask::Answer(true));
    assert!(!bir.exists() && !sees(&a, "bir dalı ·") && sees(&a, "iki dalı"));
    assert!(p.git(&["branch", "--list", "bir"]).contains("bir"));
}
#[test]
fn an_empty_list_says_how_a_copy_is_made() {
    let p = Project::new();
    let mut a = app(&p);
    page(&mut a);
    assert!(sees(&a, "Hiç kopya yok") && sees(&a, "Yeni bir kopyada"));
}
#[test]
fn a_list_that_is_not_complete_says_so() {
    let (p, far) = (Project::new(), Project::new());
    made(&far, "bir");
    let mut a = app(&p);
    // A chat in a folder without Git takes no place away.
    let plain = (0..20).map(|n| p.base.join(format!("duz-{n}")));
    let broken = (0..8).map(|n| p.base.join(format!("bozuk-{n}")));
    let mut rows = Vec::new();
    for dir in plain {
        std::fs::create_dir_all(&dir).unwrap();
        rows.push(row(&dir, "Sohbet", 9));
    }
    for dir in broken {
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        rows.push(row(&dir, "Sohbet", 9));
    }
    rows.push(row(&far.dir, "Eski", 1));
    a.library = library(rows);
    page(&mut a);
    assert!(sees(&a, "Hiç kopya yok"));
    for words in [
        "Git’in okuyamadığı projeler: bozuk-0, bozuk-1, bozuk-2 ve 2 proje daha.",
        "4 klasöre henüz bakılmadı",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    for msg in Window::new().clicked(&a, "Hepsine bak") {
        send(&mut a, msg)
    }
    assert!(sees(&a, "bir dalı") && !sees(&a, "henüz bakılmadı"));
    // Once a project had a copy, it comes before the others.
    send(&mut a, Ask::Read);
    assert!(sees(&a, "bir dalı") && sees(&a, "4 klasöre henüz bakılmadı"));
}
