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

/// Faces for text, the ones that come with Windows first.
const TEXT: &[&str] = &[
    "Segoe UI Variable Text",
    "Segoe UI",
    "Bahnschrift",
    "Calibri",
    "Candara",
    "Verdana",
    "Tahoma",
    "Trebuchet MS",
    "Arial",
    "Georgia",
    "Helvetica Neue",
    "Avenir Next",
    "Inter",
    "Roboto",
    "Open Sans",
    "Noto Sans",
    "IBM Plex Sans",
    "Source Sans 3",
    "Atkinson Hyperlegible",
    "Ubuntu",
    "DejaVu Sans",
];
/// Faces in which all letters are as wide as each other.
const CODE: &[&str] = &[
    "Consolas",
    "Cascadia Mono",
    "Cascadia Code",
    "Courier New",
    "Lucida Console",
    "Menlo",
    "Monaco",
    "JetBrains Mono",
    "Fira Code",
    "Fira Mono",
    "Source Code Pro",
    "IBM Plex Mono",
    "Ubuntu Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Hack",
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
        Ok(mut fs) => Offer {
            text: usable(fs.raw().db(), TEXT),
            code: usable(fs.raw().db(), CODE),
        },
        Err(_) => Offer {
            text: Vec::new(),
            code: Vec::new(),
        },
    })
}
fn usable(db: &fontdb::Database, wanted: &[&'static str]) -> Vec<&'static str> {
    let good = |name: &&&'static str| {
        let mut faces = db.faces().filter(|f| has_family(f, name));
        let plain =
            |f: &&fontdb::FaceInfo| f.weight.0 == REGULAR && f.style == fontdb::Style::Normal;
        faces.find(plain).is_some_and(|face| writes(db, face.id))
    };
    wanted.iter().filter(good).copied().collect()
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
