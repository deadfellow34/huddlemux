use super::*;
use crate::{
    palette::{Level, Move},
    preferences::Set,
    testing::Window,
};

/// Rows of the page in view, and the words that stand in none of them.
#[derive(Default)]
struct Look {
    rows: Vec<(String, Rectangle, bool)>,
    view: Option<(Rectangle, Vector)>,
    texts: Vec<(Rectangle, String)>,
}
impl Operation for Look {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        each(self)
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        view: Rectangle,
        _: Rectangle,
        moved: Vector,
        _: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new(PREFERENCES)) {
            (self.view, self.texts) = (Some((view, moved)), Vec::new())
        }
    }
    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(spot) = state.downcast_ref::<Spot>() {
            self.rows.push((spot.title.clone(), bounds, spot.lit))
        }
    }
    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        self.texts.push((bounds, text.into()))
    }
}
fn look(w: &mut Window, a: &App) -> Look {
    let mut look = Look::default();
    w.operate(a, &mut look);
    look
}
fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    a
}
fn page(a: &mut App, tab: SettingsTab) -> Look {
    let _ = a.update(Msg::Preferences(tab));
    look(&mut Window::new(), a)
}
/// Types this into the palette and gives the rows of the settings that it finds.
fn found(a: &mut App, typed: &str) -> Vec<(usize, String)> {
    let _ = a.update(Move::Open(Level::All, typed.into()).into());
    let items = a.palette.items.iter().enumerate();
    let rows = items.filter(|(_, item)| item.id.starts_with("setting:"));
    rows.map(|(i, item)| (i, item.title.clone())).collect()
}

#[test]
fn every_row_of_the_settings_is_found_and_shown() {
    let mut a = app();
    let rows = a.setting_rows();
    let mut titles: Vec<_> = rows.iter().map(|row| row.title.clone()).collect();
    for leaf in PAGES.iter().filter(|leaf| leaf.tab.is_some()) {
        let own = page(&mut a, leaf.tab.unwrap());
        for (title, ..) in own.rows {
            assert!(titles.contains(&title), "{title} on {}", leaf.title)
        }
    }
    assert!(titles.len() > 20, "{titles:?}");
    for row in &rows {
        let _ = a.update(Msg::SettingsDone);
        let typed = crate::seek::plain(&row.title);
        let hits = found(&mut a, &typed);
        let hit = hits.iter().find(|(_, title)| *title == row.title);
        let (at, _) = hit.unwrap_or_else(|| panic!("{typed}: {hits:?}"));
        let mut w = Window::new();
        w.texts(&a);
        let task = a.update(Move::Run(*at).into());
        w.carry(&a, task);
        assert_eq!(Some(a.preferences), row.page.tab);
        let look = look(&mut w, &a);
        let lit: Vec<_> = look.rows.iter().filter(|(.., lit)| *lit).collect();
        let [(title, at, _)] = lit[..] else {
            panic!("{}: {} rows are lit", row.title, lit.len())
        };
        assert_eq!(*title, row.title);
        let (view, moved) = look.view.unwrap();
        let top = at.y - moved.y;
        assert!(top >= view.y && top < view.y + view.height, "{title}");
    }
    let count = titles.len();
    titles.sort_unstable();
    titles.dedup();
    assert_eq!(titles.len(), count, "two rows have one name");
}
#[test]
fn nothing_but_headings_stands_outside_the_rows() {
    let mut a = app();
    let rest = |a: &mut App, tab| {
        let look = page(a, tab);
        let rows: Vec<_> = look.rows.iter().map(|(_, bounds, _)| *bounds).collect();
        let outside = |at: &Rectangle| !rows.iter().any(|row| row.contains(at.center()));
        let texts = look.texts.into_iter();
        let rest = texts.filter(|(at, _)| outside(at)).map(|(_, text)| text);
        rest.collect::<Vec<_>>()
    };
    let general = [
        "Açılış",
        "Arka plan",
        "Bildirimler",
        "Harcama sınırı",
        "Bilgisayar",
        "Depolama ve geçmiş",
        "Proje",
    ];
    assert_eq!(rest(&mut a, SettingsTab::General), general);
    let looks = [
        "Görsel stil",
        "Koyu temanın renkleri",
        "Yazı tipi",
        "Boyut",
        "Sohbetin çevresi",
        "Hareket",
    ];
    a.system_dark = true;
    assert_eq!(rest(&mut a, SettingsTab::Look), looks);
    let chat = [
        "Yeni sohbetler",
        "Bu bilgisayarda ve SSH ile açtığın yeni sohbetlerde geçerlidir. Açık sohbetler değişmez.",
        "Mesaj yazma",
        "Yanıtın arkasındaki iş",
        "Bu seçenekler yalnızca görünümü değiştirir, modelin çabası aynı kalır.",
        "Tarayıcı",
        "Claude, Chrome’da oturum açtığın sitelere senin hesabınla girer. Tam yetkide çoğu işlemi sormadan yapar. Sonraki mesajda geçerli olur, sohbette /chrome ile de açıp kapatırsın.",
        "Yeni sohbetlerde bağlam boyutu",
        "Bir sohbetin boyutunu /context ile değiştirirsin, orada başka bir sayı da yazabilirsin. Büyük boyutta her mesaj daha çok kota harcar.",
        "Antigravity bağlam boyutunu kendisi belirler. Huddlemux bunu değiştiremez.",
        "Alt ajanlar",
        "Eş zamanlı alt ajan sınırı",
        "1–255 arası bir sayı gir. Sağlayıcının varsayılanı için alanı boşalt. Sohbette ayrı bir sınır seçersen o değer geçerli olur.",
        "İzin politikası",
    ];
    assert_eq!(rest(&mut a, SettingsTab::Chat), chat);
}
#[test]
fn a_setting_is_found_by_what_it_does_and_a_command_comes_first() {
    let mut a = app();
    let has = |hits: &[(usize, String)], title: &str| hits.iter().any(|(_, hit)| hit == title);
    // “Mesaj saatleri, gün ayraçları ve yanıt süresi.”
    assert!(has(&found(&mut a, "ayraclari"), "Saatleri göster"));
    assert!(has(&found(&mut a, "gorunum saat"), "Saatleri göster"));
    assert!(
        found(&mut a, "sa").is_empty(),
        "two letters fit too many of them"
    );
    let _ = found(&mut a, "tema");
    assert_eq!(a.palette.items[a.palette.at].title, "Tema değiştir…");
    // It is not on the page either.
    let sound = "Bildirim sesi";
    assert!(has(&found(&mut a, sound), sound));
    let _ = a.update(Set::Alerts(crate::alert::Level::Off).into());
    assert!(!has(&found(&mut a, sound), sound));
}
#[test]
fn the_mark_goes_by_itself() {
    let at = |ms| part(Duration::from_millis(ms));
    assert_eq!((at(0), at(1800), at(2300), at(9000)), (1., 1., 0., 0.));
    assert!(at(1900) > at(2100));
}
