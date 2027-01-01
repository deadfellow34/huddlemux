//! The faces a user can choose from: known good ones that are installed here and have
//! every letter of Turkish.
use super::{REGULAR, has_family};
use iced::{
    Font,
    advanced::graphics::text::{
        cosmic_text::{
            fontdb,
            skrifa::{FontRef, MetadataProvider},
        },
        font_system,
    },
};
use std::sync::OnceLock;

/// Faces for text: bundled crisp Inter first, then best modern Windows/macOS/Linux faces.
const TEXT: &[&str] = &[
    "Inter",
    "Segoe UI Variable Text",
    "Segoe UI",
    "Bahnschrift",
    "Calibri",
    "Roboto",
    "IBM Plex Sans",
    "Helvetica Neue",
    "Avenir Next",
    "Open Sans",
    "Noto Sans",
    "Source Sans 3",
    "Atkinson Hyperlegible",
    "Candara",
    "Verdana",
    "Tahoma",
    "Trebuchet MS",
    "Arial",
    "Georgia",
    "Ubuntu",
    "DejaVu Sans",
];
/// Faces in which all letters are as wide as each other: crispest coding faces first.
const CODE: &[&str] = &[
    "JetBrains Mono",
    "Cascadia Code",
    "Cascadia Mono",
    "Fira Code",
    "Consolas",
    "Menlo",
    "IBM Plex Mono",
    "Source Code Pro",
    "Fira Mono",
    "Monaco",
    "Ubuntu Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Hack",
    "Courier New",
    "Lucida Console",
];
/// What Turkish has besides the letters of every face.
const LETTERS: &str = "çğıöşüÇĞİÖŞÜ";

pub struct Offer {
    pub text: Vec<&'static str>,
    pub code: Vec<&'static str>,
}
/// Looked up when the page is opened for the first time.
pub fn offer() -> &'static Offer {
    static OFFER: OnceLock<Offer> = OnceLock::new();
    OFFER.get_or_init(|| match font_system().write() {
        Ok(mut fs) => {
            super::ensure_inter(fs.raw().db_mut());
            Offer {
                text: usable(fs.raw().db(), TEXT),
                code: usable(fs.raw().db(), CODE),
            }
        }
        Err(_) => Offer {
            text: Vec::new(),
            code: Vec::new(),
        },
    })
}
fn usable(db: &fontdb::Database, wanted: &[&'static str]) -> Vec<&'static str> {
    wanted
        .iter()
        .copied()
        .filter(|name| available(db, name))
        .collect()
}
/// fontdb chooses the first exact match, even if a later copy has more glyphs.
fn first_match(db: &fontdb::Database, name: &str, weight: u16) -> Option<fontdb::ID> {
    db.faces()
        .find(|f| {
            f.weight.0 == weight
                && f.style == fontdb::Style::Normal
                && f.stretch == fontdb::Stretch::Normal
                && has_family(f, name)
        })
        .map(|f| f.id)
}
fn available(db: &fontdb::Database, name: &str) -> bool {
    first_match(db, name, REGULAR).is_some_and(|id| writes(db, id))
}
pub(super) fn other_code(db: &fontdb::Database) -> Option<&'static str> {
    CODE.iter().copied().find(|name| available(db, name))
}
/// Ignore broken copies in this process only, keeping the first working system face.
#[cfg(feature = "inter")]
pub(super) fn keep_inter(db: &mut fontdb::Database, weight: u16) -> bool {
    while let Some(id) = first_match(db, "Inter", weight) {
        if writes(db, id) {
            return true;
        }
        db.remove_face(id);
    }
    false
}
/// Basic shaping takes a single face. A missing family can otherwise leave
/// every letter in a label to the first font in the database, even Iced-Icons.
pub(super) fn windows_face(db: &fontdb::Database) -> Font {
    let sans = TEXT
        .iter()
        .copied()
        .filter(|name| !matches!(*name, "Segoe UI" | "Georgia"));
    std::iter::once("Segoe UI")
        .chain(sans)
        .chain(["Liberation Sans"])
        .find(|name| available(db, name))
        .map_or(Font::DEFAULT, Font::with_name)
}
/// The face has every letter of Turkish.
fn writes(db: &fontdb::Database, id: fontdb::ID) -> bool {
    let all = db.with_face_data(id, |data, index| {
        let font = FontRef::from_index(data, index).ok()?;
        let letters = font.charmap();
        Some(LETTERS.chars().all(|c| letters.map(c).is_some()))
    });
    all.flatten().unwrap_or_default()
}
/// The face with this name, for a line that shows how it looks.
pub fn face(name: &str) -> Option<Font> {
    let offer = offer();
    let mut all = offer.text.iter().chain(&offer.code);
    all.find(|one| **one == name).copied().map(Font::with_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Give each simulated family a real character map, independent of the host's fonts.
    fn regular(name: &str) -> fontdb::FaceInfo {
        let bytes = include_bytes!("../../fonts/inter/Inter-Regular.ttf").as_slice();
        fontdb::FaceInfo {
            source: fontdb::Source::Binary(std::sync::Arc::new(bytes)),
            index: 0,
            ..super::super::tests::face(name, REGULAR, fontdb::Style::Normal)
        }
    }

    #[test]
    fn windows_prefers_regular_segoe_then_inter_then_a_text_face() {
        let mut db = fontdb::Database::new();
        db.push_face_info(regular("Iced-Icons"));
        assert_eq!(windows_face(&db), Font::DEFAULT);
        for name in ["Tahoma", "Inter", "Segoe UI"] {
            db.push_face_info(regular(name));
            assert_eq!(windows_face(&db), Font::with_name(name));
        }
    }

    #[test]
    fn windows_skips_unusable_or_incomplete_segoe_installations() {
        let mut db = fontdb::Database::new();
        db.push_face_info(regular("Inter"));
        db.push_face_info(fontdb::FaceInfo {
            weight: fontdb::Weight(700),
            ..regular("Segoe UI")
        });
        db.push_face_info(fontdb::FaceInfo {
            style: fontdb::Style::Italic,
            ..regular("Segoe UI")
        });
        db.push_face_info(fontdb::FaceInfo {
            stretch: fontdb::Stretch::Condensed,
            ..regular("Segoe UI")
        });
        db.push_face_info(super::super::tests::face(
            "Segoe UI",
            REGULAR,
            fontdb::Style::Normal,
        ));
        assert_eq!(windows_face(&db), Font::with_name("Inter"));
        // An equally ranked face later in the database cannot rescue the first match.
        db.push_face_info(regular("Segoe UI"));
        assert_eq!(windows_face(&db), Font::with_name("Inter"));
    }

    #[cfg(feature = "inter")]
    #[test]
    fn windows_replaces_an_unusable_first_inter_match_and_keeps_good_faces() {
        let query = fontdb::Query {
            families: &[fontdb::Family::Name("Inter")],
            ..Default::default()
        };
        for installed in [false, true] {
            let mut db = fontdb::Database::new();
            let broken = db.push_face_info(super::super::tests::face(
                "Inter",
                REGULAR,
                fontdb::Style::Normal,
            ));
            let good = installed.then(|| db.push_face_info(regular("Inter")));
            let bold = db.push_face_info(fontdb::FaceInfo {
                weight: fontdb::Weight(700),
                ..regular("Inter")
            });
            assert_eq!(db.query(&query), Some(broken));
            super::super::ensure_inter(&mut db);
            let selected = db.query(&query).unwrap();
            assert!(writes(&db, selected), "{selected:?}");
            assert_eq!(windows_face(&db), Font::with_name("Inter"));
            if let Some(good) = good {
                assert_eq!(selected, good);
            }
            assert!(db.face(bold).is_some());
            let before = db.len();
            super::super::ensure_inter(&mut db);
            assert_eq!(db.query(&query), Some(selected));
            assert_eq!(db.len(), before);
        }
    }

    #[cfg(feature = "inter")]
    #[test]
    fn windows_without_segoe_draws_basic_labels_with_bundled_inter() {
        use iced::advanced::graphics::text::{
            cosmic_text::{Buffer, FontSystem, Metrics, Shaping},
            to_attributes,
        };
        let mut db = fontdb::Database::new();
        db.push_face_info(regular("Iced-Icons"));
        db.push_face_info(fontdb::FaceInfo {
            weight: fontdb::Weight(700),
            ..regular("Inter")
        });
        super::super::ensure_inter(&mut db);
        let face = windows_face(&db);
        assert_eq!(face, Font::with_name("Inter"));
        assert_eq!(db.faces().filter(|f| has_family(f, "Inter")).count(), 4);
        let mut fs = FontSystem::new_with_locale_and_db("en-US".into(), db);
        let mut buffer = Buffer::new(&mut fs, Metrics::new(14., 18.));
        let label = "Open 95%";
        buffer.set_text(&mut fs, label, &to_attributes(face), Shaping::Basic, None);
        buffer.shape_until_scroll(&mut fs, false);
        let glyphs: Vec<_> = buffer.layout_runs().flat_map(|run| run.glyphs).collect();
        assert_eq!(glyphs.len(), label.len());
        for glyph in glyphs {
            assert_ne!(glyph.glyph_id, 0);
            assert!(has_family(fs.db().face(glyph.font_id).unwrap(), "Inter"));
        }
    }

    #[test]
    fn only_faces_that_are_here_are_offered() {
        let offer = offer();
        let none = fontdb::Database::new();
        assert!(usable(&none, TEXT).is_empty());
        for name in offer.text.iter().chain(&offer.code) {
            assert!(face(name).is_some(), "{name}")
        }
        assert!(face("Yok Böyle Yazı").is_none());
        // The ones that Ortak draws with by itself on this Mac.
        #[cfg(target_os = "macos")]
        assert!(offer.text.contains(&"Helvetica Neue") && offer.code.contains(&"Menlo"));
    }
}
