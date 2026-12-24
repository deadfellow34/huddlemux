//! The page with all differences, and the rows that several files share.
use super::*;

#[test]
fn the_page_lists_the_changes_and_shows_them_all_where_they_fit() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    p.write("yeni ışık.txt", "satır\n");
    let mut a = p.app();
    open(&mut a);
    assert_eq!(paths(&a), ["a.txt", "yeni ışık.txt"]);
    assert_eq!(repo(&a).side, Side::All);
    assert!(sees(&a, "iki buçuk") && sees(&a, "Önce bir mesaj yaz"));
    assert!(sees(&a, "Tüm farklar") && sees(&a, "satır"));
    // From there on the keys go through the files.
    send(&mut a, Call::Next(true));
    assert_eq!(repo(&a).side, Side::File("a.txt".into()));
    assert!(sees(&a, "iki buçuk") && !sees(&a, "satır"));
    send(&mut a, Call::Next(true));
    assert_eq!(repo(&a).side, Side::File("yeni ışık.txt".into()));
    assert!(sees(&a, "satır"));
    // The sum over the list leads back.
    click(&mut a, "2 dosya seçili");
    assert_eq!(repo(&a).side, Side::All);
    assert!(sees(&a, "iki buçuk") && sees(&a, "satır"));

    // A narrow page shows the list alone, then the file over it.
    let mut a = p.app();
    let _ = a.update(Msg::Size(Size::new(600., 600.)));
    open(&mut a);
    assert_eq!(repo(&a).side, Side::Nothing);
    send(&mut a, Call::Open("a.txt".into()));
    assert!(sees(&a, "iki buçuk") && !sees(&a, "Önce bir mesaj yaz"));
    let _ = a.update(Msg::Escape);
    assert!(a.page == Page::Git && sees(&a, "Önce bir mesaj yaz"));
    let _ = a.update(Msg::Escape);
    assert!(a.page == Page::Chat);
}

#[test]
fn files_that_nobody_reads_share_a_row_below_what_was_written() {
    let p = Project::new();
    p.write("z.rs", "let x = 1;\n");
    p.write("logo.png", "\0ilk");
    p.commit("iki");
    p.write("z.rs", "let x = 2;\n");
    p.write("logo.png", "\0yeni");
    p.write("yeni.rs", "let y;\n");
    for n in 0..12 {
        p.write(&format!("belge/{n:02}.pdf"), "%PDF-1.4\n")
    }
    for n in 0..220 {
        p.write(&format!("paket/{n:03}.js"), "x\n")
    }
    let mut a = p.app();
    open(&mut a);
    // What was changed stands at the top and is open, whatever it is called.
    assert_eq!(paths(&a)[..3], ["z.rs", "yeni.rs", "logo.png"]);
    assert_eq!(repo(&a).side, Side::All);
    // The lines stand in the same order, and a picture has none.
    let Some(Ok(sheet)) = &repo(&a).sheet else {
        panic!("no lines")
    };
    let read: Vec<_> = sheet.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(read, ["z.rs", "yeni.rs"]);
    for words in ["let x = 2;", "let y;", "12 PDF", "paket", "220 yeni dosya"] {
        assert!(sees(&a, words), "{words}")
    }
    assert!(!sees(&a, "00.pdf") && !sees(&a, "000.js"));
    assert_eq!(repo(&a).order.rows.len(), 5);
    // The name of a file over its lines leads to it alone, like its row.
    let lead = |call: &&Call| matches!(call, Call::Open(path) if path == "yeni.rs");
    assert_eq!(deeds(&a).iter().filter(lead).count(), 2);
    // A row opens and closes, and all of its files leave the commit together.
    click(&mut a, "12 PDF");
    assert!(sees(&a, "00.pdf") && repo(&a).order.rows.len() == 17);
    click(&mut a, "12 PDF");
    assert!(!sees(&a, "00.pdf"));
    send(&mut a, Call::TickFold("paket".into()));
    send(&mut a, Call::TickFold(String::new()));
    assert_eq!(repo(&a).chosen().count(), 3);
    assert!(sees(&a, "235 dosyadan 3 tanesi seçili"));
    send(&mut a, Call::Tick("belge/03.pdf".into()));
    let fold = |a: &App| repo(a).part_of(&repo(a).order.folds[0]);
    assert_eq!(fold(&a), repo::Part::Some);
    send(&mut a, Call::TickFold(String::new()));
    assert_eq!(fold(&a), repo::Part::All);
    // The keys leave out what is hidden, and a finding opens the row that hides it.
    send(&mut a, Call::Open("logo.png".into()));
    assert!(sees(&a, "İkili dosya. İçeriği burada gösterilemiyor."));
    send(&mut a, Call::Next(true));
    assert_eq!(repo(&a).side, Side::File("logo.png".into()));
    send(&mut a, Call::Open("belge/03.pdf".into()));
    assert!(sees(&a, "03.pdf") && sees(&a, "İkili dosya. İçeriği burada gösterilemiyor."));
    assert_eq!(repo(&a).order.rows.len(), 17);
}

#[test]
fn a_project_with_nothing_to_read_says_so() {
    let p = Project::new();
    for n in 0..5 {
        p.write(&format!("{n}.pdf"), "%PDF-1.4\n")
    }
    let mut a = p.app();
    open(&mut a);
    assert_eq!(repo(&a).side, Side::All);
    assert!(sees(&a, "Okunacak bir fark yok.") && sees(&a, "5 PDF"));
    // They go away, and the page shows the last commit.
    p.commit("belgeler");
    send(&mut a, Call::Look);
    assert!(matches!(repo(&a).side, Side::Commit(_)));
}
