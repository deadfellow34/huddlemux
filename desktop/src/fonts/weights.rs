//! The face of all text on Linux, and the weights that a face really has.
//!
//! The text library takes a face of the wanted family only when its weight is exact. For any
//! other it goes on to whichever face has that weight: a label in medium was drawn in the face
//! for code, and a title in one with serifs.
use super::{REGULAR, has_family, installed, synthesize, weight_number};
use iced::{
    Font,
    advanced::graphics::text::{cosmic_text::fontdb, font_system},
    font::{Family, Weight},
};
use std::sync::OnceLock;

/// Faces for text that come with Linux. First the ones that the text library takes by itself.
const PLAIN: &[&str] = &[
    "Open Sans",
    "Noto Sans",
    "DejaVu Sans",
    "FreeSans",
    "Adwaita Sans",
    "Cantarell",
    "Ubuntu",
    "Ubuntu Sans",
    "Inter",
    "Liberation Sans",
];
const ALL: [Weight; 9] = [
    Weight::Thin,
    Weight::ExtraLight,
    Weight::Light,
    Weight::Normal,
    Weight::Medium,
    Weight::Semibold,
    Weight::Bold,
    Weight::ExtraBold,
    Weight::Black,
];

/// The face for text on Linux. It is named, because only a family that is known has weights.
pub fn plain() -> Font {
    static FACE: OnceLock<Font> = OnceLock::new();
    *FACE.get_or_init(|| {
        let Ok(mut fs) = font_system().write() else {
            return Font::DEFAULT;
        };
        let db = fs.raw().db_mut();
        let Some(name) = installed(db, PLAIN) else {
            return Font::DEFAULT;
        };
        // One file with every weight is listed as regular only.
        synthesize(db, name);
        Font::with_name(name)
    })
}

/// The weight that is drawn when `wanted` is asked for.
pub fn drawn(wanted: Weight) -> Weight {
    // The one face of macOS is drawn in the nearest weight already.
    if cfg!(target_os = "macos") {
        return wanted;
    }
    static HAVE: OnceLock<Vec<u16>> = OnceLock::new();
    let have = HAVE.get_or_init(|| {
        // Asked first, since it may need the same lock.
        let face = crate::theme::face();
        match (face.family, font_system().write()) {
            (Family::Name(name), Ok(mut fs)) => weights(fs.raw().db(), name),
            _ => Vec::new(),
        }
    });
    let found = nearest(weight_number(wanted), have);
    let same = |w: &Weight| weight_number(*w) == found;
    ALL.into_iter().find(same).unwrap_or(wanted)
}

/// The weights of the family's upright faces that are not condensed.
fn weights(db: &fontdb::Database, family: &str) -> Vec<u16> {
    db.faces()
        .filter(|f| has_family(f, family) && f.style == fontdb::Style::Normal)
        .filter(|f| f.stretch == fontdb::Stretch::Normal)
        .map(|f| f.weight.0)
        .collect()
}

/// Chooses as a web page does: medium becomes regular rather than bold, and semibold becomes bold.
fn nearest(wanted: u16, have: &[u16]) -> u16 {
    if wanted <= REGULAR || have.contains(&wanted) {
        return wanted;
    }
    let lighter = have.iter().copied().filter(|w| *w < wanted).max();
    let bolder = have.iter().copied().filter(|w| *w > wanted).min();
    let found = match wanted {
        ..=500 => lighter.or(bolder),
        _ => bolder.or(lighter),
    };
    found.unwrap_or(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_weight_becomes_the_nearest_of_the_same_family() {
        // Segoe UI, and what most families of Linux have.
        for (have, medium, semibold) in [
            (&[300, 350, 400, 600, 700, 900][..], 400, 600),
            (&[400, 700], 400, 700),
            (&[400, 500, 600, 700], 500, 600),
            (&[400], 400, 400),
            (&[700], 700, 700),
        ] {
            assert_eq!(nearest(400, have), 400);
            assert_eq!(nearest(500, have), medium, "{have:?}");
            assert_eq!(nearest(600, have), semibold, "{have:?}");
        }
        // Nothing is known about the family.
        assert_eq!(nearest(600, &[]), 600);
    }

    #[test]
    fn only_upright_faces_of_the_family_count() {
        let mut db = fontdb::Database::new();
        let mut add = |family: &str, weight, style, stretch| {
            db.push_face_info(fontdb::FaceInfo {
                stretch,
                ..super::super::tests::face(family, weight, style)
            });
        };
        use fontdb::{Stretch, Style};
        add("DejaVu Sans", 400, Style::Normal, Stretch::Normal);
        add("DejaVu Sans", 700, Style::Normal, Stretch::Normal);
        add("DejaVu Sans", 500, Style::Italic, Stretch::Normal);
        add("DejaVu Sans", 600, Style::Normal, Stretch::Condensed);
        add("DejaVu Sans Mono", 500, Style::Normal, Stretch::Normal);
        assert_eq!(weights(&db, "DejaVu Sans"), [400, 700]);
        assert!(weights(&db, "Yok").is_empty());
    }

    /// Text and code are never asked for in the same face, in no weight.
    #[test]
    fn every_weight_of_the_text_is_a_weight() {
        for weight in ALL {
            let font = crate::theme::weight(weight);
            assert_eq!(font.family, crate::theme::face().family);
            assert_eq!(drawn(font.weight), font.weight, "{weight:?}");
        }
    }
}
